"""Write a deterministic list of dependency names, versions and declared licenses."""

import json
import subprocess
from pathlib import Path


def run(*command):
    return subprocess.check_output(command, text=True)


npm = json.loads(Path("package-lock.json").read_text(encoding="utf-8"))["packages"]
cargo = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1",
                       "--manifest-path", "src-tauri/Cargo.toml"))["packages"]
entries = []
for path, package in npm.items():
    if path:
        entries.append(("npm", path.rsplit("node_modules/", 1)[-1],
                        package["version"], package.get("license", "See package metadata")))
for package in cargo:
    if package.get("source"):
        entries.append(("Cargo", package["name"], package["version"],
                        package.get("license") or package.get("license_file") or "See source"))
for line in Path("bridge/go.mod").read_text(encoding="utf-8").splitlines():
    if line.startswith("require github.com/skip2/go-qrcode "):
        entries.append(("Go", "github.com/skip2/go-qrcode", line.split()[2], "MIT"))

lines = ["# DualAgent dependency licenses", "", "| Ecosystem | Package | Version | Declared license |",
         "| --- | --- | --- | --- |"]
for row in sorted(entries):
    lines.append("| " + " | ".join(value.replace("|", r"\|") for value in row) + " |")
Path("DEPENDENCIES.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
