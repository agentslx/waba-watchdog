#!/usr/bin/env bash
# Signs Meta webhook fixtures with an App Secret (X-Hub-Signature-256 =
# HMAC-SHA256 over the exact file bytes) and POSTs them to a webhook URL.
#
# Usage: META_APP_SECRET=... backend/scripts/replay-webhooks.sh <callback-url> [fixture.json ...]
#   <callback-url>  e.g. http://localhost:8081/webhooks/meta/<connection_id>
#                   or   https://<name>.trycloudflare.com/webhooks/meta/<connection_id>
#   fixtures        default: all of backend/features/ingest/tests/fixtures/meta_webhooks/*.json
# Env: REPEAT=2 sends each fixture twice (duplicates must also get 200).
#      BAD_SIGNATURE=1 signs with a wrong secret (expect 401).
# Needs: perl (core Digest::SHA), curl.
set -euo pipefail

url="${1:?usage: replay-webhooks.sh <callback-url> [fixture.json ...]}"
shift
secret="${META_APP_SECRET:?META_APP_SECRET is not set}"
[ "${BAD_SIGNATURE:-0}" = 1 ] && secret="wrong-$secret"
repeat="${REPEAT:-1}"

if [ "$#" -eq 0 ]; then
  set -- "$(dirname "$0")"/../features/ingest/tests/fixtures/meta_webhooks/*.json
fi

status=0
for file in "$@"; do
  # The secret goes in through the environment, never on a command line
  # (visible in `ps`).
  sig=$(REPLAY_SECRET="$secret" perl -MDigest::SHA=hmac_sha256_hex -0777 -ne \
    'print hmac_sha256_hex($_, $ENV{REPLAY_SECRET})' < "$file")
  for _ in $(seq "$repeat"); do
    code=$(curl -sS -o /dev/null -w '%{http_code}' -X POST "$url" \
      -H 'content-type: application/json' \
      -H "x-hub-signature-256: sha256=$sig" \
      --data-binary @"$file")
    printf '%s  %s\n' "$code" "$(basename "$file")"
    [ "$code" = 200 ] || status=1
  done
done
exit "$status"
