#!/usr/bin/env bash
# Prints the last local sign-in code (any UI language) with its email.
# Local auth logs codes instead of sending email (no SES_FROM_ADDRESS).
#   scripts/login-code.sh [email]
set -euo pipefail
LOG="$(cd "$(dirname "$0")/.." && pwd)/.dev-logs/auth.log"
grep 'DEV ONLY email' "$LOG" | { if [ -n "${1:-}" ]; then grep -F "\"$1\""; else cat; fi; } | tail -1 |
  python3 -c 'import sys,json,re
raw=sys.stdin.read().strip()
if not raw: sys.exit("no sign-in code in the log yet: request one first")
d=json.loads(raw); m=re.search(r"\d{6}", d.get("subject",""))
to=re.search(r"\"([^\"]+)\"", d.get("to","")); print((m.group(0) if m else "?"), "for", (to.group(1) if to else "?"), "at", d["timestamp"][11:19], "UTC")'
