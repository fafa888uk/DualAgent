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
