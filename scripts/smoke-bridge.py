"""Exercise Bridge over TLS with a real Codex CLI and empty account homes."""

import argparse
import json
import os
import socket
import ssl
import subprocess
import tempfile
import time
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import Request, urlopen


def smoke(bridge, codex, folder, muse=None, device_auth=False):
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]

    certificate = folder / "cert.pem"
    private_key = folder / "key.pem"
    subprocess.run([
        "openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
        "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
        "-keyout", private_key, "-out", certificate,
    ], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    context = ssl.create_default_context(cafile=certificate)
    origin = f"https://127.0.0.1:{port}"
    config = folder / "bridge.json"
    project = folder / "project"
    project.mkdir()
    state = folder / "state"
    accounts = [{"id": "first", "name": "First"}, {"id": "second", "name": "Second"}]
    if muse:
        accounts.append({"id": "muse-test", "name": "Muse", "engine": "muse"})
    settings = {
        "bind": f"127.0.0.1:{port}", "certificate": str(certificate),
        "privateKey": str(private_key), "state": str(state), "codex": codex,
        "accounts": accounts,
        "projects": [{"id": "test", "name": "Test workspace", "path": str(project)}],
    }
    if muse:
        settings["muse"] = muse
    config.write_text(json.dumps(settings), encoding="utf-8")

    def local(action, *arguments):
        return subprocess.check_output([bridge, action, "-config", config, *arguments], text=True)

    def api(path, token=None, method="GET", data=None):
        headers = {"Authorization": f"Bearer {token}"} if token else {}
        request = Request(origin + path, method=method, headers=headers, data=data)
        try:
            with urlopen(request, context=context, timeout=25) as response:
                return response.status, json.load(response)
        except HTTPError as error:
            return error.code, json.load(error)

    process = subprocess.Popen([bridge, "serve", "-config", config],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        deadline = time.monotonic() + 8
        while True:
            try:
                assert api("/v1/info")[0] == 401
                break
            except URLError:
                if time.monotonic() >= deadline:
                    raise
                time.sleep(0.1)
        print("PASS verified TLS and unauthenticated request rejection")

        qr = folder / "pair.png"
        enrollment_arguments = ["-label", "smoke-test", "-origin", origin, "-qr", qr]
        if device_auth:
            enrollment_arguments.append("-allow-account-login")
        code = urlsplit(local("device-add", *enrollment_arguments).strip()).fragment
        assert qr.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
        status, paired = api("/v1/pair", code, "POST", b"")
        assert status == 200 and len(paired["info"]["accounts"]) == len(accounts)
        assert api("/v1/pair", code, "POST", b"")[0] == 401
        token = paired["token"]
        assert api("/v1/info", token)[0] == 200
        print("PASS QR creation, single-use enrollment and device authentication")

        for account in ("first", "second"):
            status, result = api("/v1/accounts/" + account, token)
            assert status == 200 and result["account"] is None, (status, result)
        homes = state / "accounts"
        assert (homes / "first").is_dir() and (homes / "second").is_dir()
        assert not list(homes.rglob("auth.json"))
        print("PASS official Codex App Server returned unauthenticated for two isolated homes")

        status, _ = api("/v1/jobs", token, "POST", json.dumps({
            "id": "unauthorized-check", "account": "first", "project": "test",
            "prompt": "Connectivity test",
        }).encode())
        assert status == 202
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            _, payload = api("/v1/jobs/unauthorized-check", token)
            if payload["job"]["state"] == "failed":
                assert any("authorize" in event["text"] for event in payload["events"])
                break
            time.sleep(0.1)
        else:
            raise AssertionError("unauthenticated task did not stop")
        print("PASS tasks stop before model execution when the account is unauthorized")

        if muse:
            status, result = api("/v1/accounts/muse-test", token)
            assert status == 200 and result["status"] == "unsupported"
            status, _ = api("/v1/jobs", token, "POST", json.dumps({
                "id": "muse-unauthorized-check", "account": "muse-test", "engine": "muse",
                "project": "test", "prompt": "Connectivity test",
            }).encode())
            assert status == 202
            deadline = time.monotonic() + 12
            while time.monotonic() < deadline:
                _, payload = api("/v1/jobs/muse-unauthorized-check", token)
                if payload["job"]["state"] == "failed":
                    assert any("Muse Code did not complete" in event["text"] for event in payload["events"]), payload["events"]
                    break
                time.sleep(0.1)
            else:
                raise AssertionError("Muse Code did not reject the unauthorized task")
            assert (homes / "muse-test").is_dir()
            print("PASS official Muse Code rejects the unauthenticated run on a separate local profile")

        user_code = None
        if device_auth:
            status, account = api("/v1/accounts", token, "POST", b'{"name":"Device preflight"}')
            assert status == 201 and account.get("id", "").startswith("codex_")
            login_path = "/v1/accounts/" + account["id"] + "/login"
            status, result = api(login_path, token, "POST", b"")
            assert status == 200 and result.get("state") == "awaiting", f"Official device authorization failed ({status})"
            assert result.get("verificationUrl") == "https://auth.openai.com/codex/device"
            user_code = result.get("userCode")
            assert user_code and user_code not in json.dumps(api(login_path, token)[1])
            assert (homes / account["id"]).is_dir()
            print("PASS new isolated account opened official ChatGPT device authorization without exposing the code")
        else:
            assert api("/v1/accounts", token, "POST", b'{"name":"Device preflight"}')[0] == 403
            assert api("/v1/accounts/second/login", token, "POST", b"")[0] == 403
            print("PASS paired device without authorization scope cannot create accounts or request codes")

        device = local("device-list").split()[0]
        local("device-revoke", "-device", device)
        assert api("/v1/info", token)[0] == 401
        for item in state.rglob("*.ndjson"):
            text = item.read_text()
            assert token not in text and code not in text
            assert user_code is None or user_code not in text
        print("PASS device revocation and no pairing secrets in the audit file")
    finally:
        process.terminate()
        process.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bridge", type=Path)
    parser.add_argument("codex", type=Path)
    parser.add_argument("muse", type=Path, nargs="?")
    parser.add_argument("--device-auth-preflight", action="store_true", help="request one actual device code without signing in")
    args = parser.parse_args()
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="dualagent-smoke-") as work:
        smoke(str(args.bridge.resolve()), str(args.codex.resolve()), Path(work),
              str(args.muse.resolve()) if args.muse else None, args.device_auth_preflight)
