# 03 — Webhook POST per Meta App Connection with signature check and payload dedupe

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A developer can seed a Meta App Connection locally, point a real Meta app (via cloudflared tunnel) or the fixture replay script at its webhook URL, and see signed payloads accepted, stored once, and bad signatures rejected. This is the early webhook validation milestone.

**Blocked by:** 02

**Status:** ready-for-agent

- [ ] `secrets` module (SSM impl + local/env impl) and `cipher` module (AES-256-GCM envelope, AAD = workspace id + connection id, key_version)
- [ ] Dev seed command creates a Meta App Connection with encrypted app secret/token and a hashed verify token
- [ ] Webhook URL is per connection; GET verify uses that connection's verify token
- [ ] POST verifies `X-Hub-Signature-256` over the raw body with the connection's App Secret before parsing; mismatch → 401, nothing stored
- [ ] Whole-payload dedupe by sha256(body) with conditional put; duplicates return 200 and are not reprocessed
- [ ] Raw payload stored with 30-day TTL; dedupe keys 7-day TTL
- [ ] Fixture replay script signs real-shaped Meta payloads and sends them to local or tunnel URL
- [ ] Runbook: tunnel setup + Meta dashboard "Test" button walkthrough
