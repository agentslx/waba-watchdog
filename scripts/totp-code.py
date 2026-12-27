#!/usr/bin/env python3
"""Prints the current TOTP code (RFC 6238, SHA-1, 6 digits, 30 s) for a base32 key.

Local testing only, e.g. the manual key shown on the two-step setup page:
    scripts/totp-code.py "JPSK G2YF OLEH ..."  [step offset]
"""
import base64
import hashlib
import hmac
import struct
import sys
import time

key = sys.argv[1].replace(" ", "").upper()
key = base64.b32decode(key + "=" * (-len(key) % 8))
step = int(time.time()) // 30 + (int(sys.argv[2]) if len(sys.argv) > 2 else 0)
digest = hmac.new(key, struct.pack(">Q", step), hashlib.sha1).digest()
offset = digest[-1] & 15
print("%06d" % ((struct.unpack(">I", digest[offset : offset + 4])[0] & 0x7FFFFFFF) % 1_000_000))
