# 26 — Action Webhook (advisory)

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users add an Action Webhook Channel; Alerts POST an HMAC-signed payload with a suggested action (e.g. pause) and scope to their automation, clearly labelled advisory only. Ready-made n8n and Make recipes are documented.

**Blocked by:** 25

**Status:** done

- [x] Signing secret generated per Channel; signature header documented
- [x] Payload schema versioned; includes suggested_action and scope (WABA, Template)
- [x] UI and docs state advisory only
- [x] n8n and Make recipe guides (all locales)
- [x] Seam-1 test verifies signature

## Comments

- Done (agent). Channel kind `action_webhook` in `alerts` (flag `action_webhook`, basic, default on, on top of `alert_channels`). Any public HTTPS URL, sealed and shown masked.
- Signing: per-Channel secret `whsec_` + 64 hex (CSPRNG), sealed, shown once (create answer, `POST /alerts/channels/{id}/signing-secret` rotates, old secret stops at once). Headers `X-Watchdog-Timestamp` (Unix s, re-signed per attempt), `X-Watchdog-Signature: v1=<hex HMAC-SHA256(secret, "<ts>.<raw body>")>`, `X-Watchdog-Event` (`alert.opened` | `test`), `X-Watchdog-Delivery` (stable id for dedupe). Receivers: 5 min replay window.
- Payload `schema_version: 1`: `advisory: true` + `notice`, `suggested_action {action: pause|review|none, target: template, reason}`, `scope {waba_id, template_id, template_name, template_language}`, `alert`, `facts`, `playbook` (rendered in the Channel language). Applied to Marketing = pause, Impending to Marketing = review, else none; resolved = none.
- SSRF: https only, no user info, port 443 or >= 1024, no local names, IP literals must be public; `infra_http::public_client` resolver refuses names resolving to private / loopback / link-local / metadata / CGNAT / reserved addresses at connect time; no proxy, no redirects; body <= 64 KiB, answer read <= 4 KiB, 10 s timeout. Retries: the existing outbox.
- Docs: app page `/alerts/channels/action-webhook` (all 6 locales): headers, payload fields, verification + Node.js example, n8n and Make recipes.
- Deviations: rotation has no grace period (old secret invalid at once); the n8n recipe rebuilds the raw body with `JSON.stringify($json.body)` (our body is compact JSON in fixed key order); flag off skips Deliveries to existing Action Webhooks.
- After ticket 27: `quality_downgrade` -> `suggested_action {review, target: phone_number, reason: quality_dropped_to_red|quality_dropped_to_yellow}` (resolved: none; recovery sends nothing); `scope` adds `phone_number_id`, `display_phone_number` (non-applying fields null); `facts` per `alert.type` (quality: `from_quality`, `to_quality`, `detected_at`, `first_seen`). Joined v1 without a bump (v1 not yet published). Guide updated in 6 locales with a quality example.
