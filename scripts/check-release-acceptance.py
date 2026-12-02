"""Require evidence for the fourteen requested stable-release checks."""

import json
from pathlib import Path


items = json.loads(Path("docs/acceptance.json").read_text(encoding="utf-8"))
failures = set(range(1, 15))
seen = set()
for item in items:
    number = item["id"]
    if number in seen:
        raise SystemExit(f"Duplicate acceptance check {number}")
    seen.add(number)
    if item["status"] == "passed" and item["evidence"].strip():
        failures.discard(number)
if failures:
    raise SystemExit(f"Stable release acceptance pending: {sorted(failures)}")
