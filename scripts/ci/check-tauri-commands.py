#!/usr/bin/env python3
"""Guard: every #[tauri::command] defined in src-tauri/src must be registered
in the generate_handler! list in lib.rs. Fails (exit 1) on any mismatch."""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "src-tauri" / "src"

defined = {}
for rs in sorted(SRC.rglob("*.rs")):
    text = rs.read_text(encoding="utf-8")
    # A command attribute may be followed by other attributes (e.g. #[allow(..)])
    # before the fn signature, so scan a window after each attribute.
    for m in re.finditer(r"#\[tauri::command\]", text):
        window = text[m.end(): m.end() + 600]
        fn = re.search(r"(?:pub\s+)?(?:async\s+)?fn\s+([a-zA-Z0-9_]+)", window)
        if fn:
            defined[fn.group(1)] = str(rs.relative_to(ROOT))

lib = (SRC / "lib.rs").read_text(encoding="utf-8")
handler = re.search(r"generate_handler!\[(.*?)\]", lib, re.S)
if not handler:
    print("ERROR: generate_handler! not found in lib.rs")
    sys.exit(1)
registered = set(re.findall(r"([a-zA-Z0-9_]+)\s*,", handler.group(1)))

missing = sorted(set(defined) - registered)
extra = sorted(registered - set(defined))
print(f"tauri commands: defined={len(defined)} registered={len(registered)}")
if missing:
    print("MISSING registrations:")
    for name in missing:
        print(f"  {name} (defined in {defined[name]})")
if extra:
    print("Registered but not defined:", ", ".join(extra))
if missing or extra:
    sys.exit(1)
print("OK: all tauri commands are registered")

# --- ACL chain gate (added after the v0.2.0 save_browser_settings incident) ---
# A registered command is still unusable at runtime unless it is also:
#   1. declared in src-tauri/build.rs APP_COMMANDS (AppManifest), which makes
#      tauri-build generate its allow-<command> permission, and
#   2. granted in src-tauri/capabilities/manager.json (local manager webview
#      only; remote account webviews must never receive these permissions).
# Any gap fails the gate, so a release cannot ship with ACL-blocked commands.
import json

failures = []

build_rs = (ROOT / "src-tauri" / "build.rs").read_text(encoding="utf-8")
manifest = re.search(r"const APP_COMMANDS: &\[&str\] = &\[(.*?)\];", build_rs, re.S)
if not manifest:
    print("ERROR: APP_COMMANDS not found in src-tauri/build.rs")
    sys.exit(1)
declared = set(re.findall(r'"([a-zA-Z0-9_]+)"', manifest.group(1)))
acl_missing = sorted(registered - declared)
acl_extra = sorted(declared - registered)
print(f"app manifest: declared={len(declared)}")
if acl_missing:
    failures.append("Commands registered but NOT declared in build.rs APP_COMMANDS: "
                    + ", ".join(acl_missing))
if acl_extra:
    failures.append("Commands declared in build.rs APP_COMMANDS but not registered: "
                    + ", ".join(acl_extra))

cap_path = ROOT / "src-tauri" / "capabilities" / "manager.json"
cap = json.loads(cap_path.read_text(encoding="utf-8"))
if cap.get("local") is not True:
    failures.append("manager.json capability must stay local:true (manager webview only)")
granted = {p[len("allow-"):].replace("-", "_") for p in cap.get("permissions", [])
           if p.startswith("allow-")}
cap_missing = sorted(registered - granted)
cap_extra = sorted(granted - registered)
print(f"manager capability: granted={len(granted)}")
if cap_missing:
    failures.append("Commands registered but NOT granted in capabilities/manager.json: "
                    + ", ".join(cap_missing))
if cap_extra:
    failures.append("Permissions granted in capabilities/manager.json but not registered: "
                    + ", ".join(cap_extra))

# No other capability file may grant app commands (least privilege).
for other in sorted((ROOT / "src-tauri" / "capabilities").glob("*.json")):
    if other == cap_path:
        continue
    data = json.loads(other.read_text(encoding="utf-8"))
    leaked = [p for p in data.get("permissions", []) if p.startswith("allow-")]
    if leaked:
        failures.append(f"{other.name} grants app commands outside the manager capability: "
                        + ", ".join(leaked))

if failures:
    print("ACL CHAIN BROKEN:")
    for f in failures:
        print("  " + f)
    sys.exit(1)
print("OK: ACL chain complete (definition -> registration -> AppManifest -> capability)")
