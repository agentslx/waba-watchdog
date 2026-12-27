# 45 — Never store message content from webhooks

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The Privacy Policy promises we never store message content. Raw webhook payloads (30-day store) and Observations must keep only metadata: ids, statuses, timestamps, pricing, errors, categories, quality. Inbound message bodies, media, captions, contacts, locations, interactive replies and profile names are removed before anything is written or published.

**Blocked by:** 04

**Status:** done

- [x] Allow-list sanitizer applied in `ingest` after signature check and before raw store, dedupe hash input stays the original raw body
- [x] Sanitized raw payload keeps structure needed for debugging/replay of statuses and template/quality events
- [x] Fixtures with inbound text/media/contacts prove content is gone from stored state and published events
- [x] Note in Privacy/Comments: what metadata is kept

## Comments

**Done (agent).** New pure use case `ingest::domain::usecases::sanitize_webhook::sanitize(&str) -> String`, called in `receive_webhook` after the signature + UTF-8 check. The sha256 dedupe key is still taken on the original body (Meta retries dedupe). The stored `webhook_payload.body` and everything `normalize` publishes come from the sanitized body. Tests: Seam 2 `tests/sanitize.rs` 7, Seam 1 `tests/webhook_privacy.rs` 4; `webhook_receive` now compares the stored body as JSON (it is re-serialized, keys sorted, no longer byte-identical).

Kept (allow-list; anything not listed is dropped, incl. unknown keys at any level):
- Root: `object`. Entry: `id`, `time`. Change: `field`; `value` only for the fields below (unknown fields like `account_update` keep only `field`).
- `messages` value: `messaging_product`; `metadata.{display_phone_number, phone_number_id}`; `statuses[].{id, status, timestamp, recipient_id, recipient_type, conversation.{id, expiration_timestamp, origin.type}, pricing.{billable, pricing_model, category, type, subtype}, errors[]}`; `messages[].{id, from, timestamp, type}`; `contacts[].wa_id`; `errors[]`.
- `errors[]` (status and value level): `code, title, message, href, error_data.details`.
- `template_category_update`: `message_template_{id,name,language}, previous_category, new_category, correct_category, category_update_timestamp`.
- `message_template_quality_update`: `message_template_{id,name,language}, previous_quality_score, new_quality_score`.
- `message_template_status_update`: `event, message_template_{id,name,language,category}, reason, disable_info.disable_date, other_info.{title,description}, rejection_info.{reason,recommendation}`.
- `phone_number_quality_update`: `display_phone_number, event, current_limit, old_limit, max_daily_conversations_per_business`.
- `business_capability_update`: `max_daily_conversations_per_business, max_daily_conversation_per_phone, max_phone_numbers_per_business, max_phone_numbers_per_waba`.

Dropped on purpose: message bodies, media (id, url, sha256, mime, caption), location, shared contacts, interactive/button payloads, reactions, `context`, `referral`, `contacts[].profile.name`, `statuses[].biz_opaque_callback_data`. Allowed leaf keys keep scalars only (an object or array under a leaf key is dropped). A body that is not a JSON object is stored as `null`.

Decisions later tickets must know:
- A ticket that needs a new webhook field (e.g. `account_update`, `account_alerts`, `user_preferences` in tickets 24/27/41) must add it to the allow-list in `sanitize_webhook.rs` first, else its value never reaches storage or `normalize`. Add a Seam-2 case in `tests/sanitize.rs`.
- New fixtures: `messages_inbound_{text,image,location,contacts,interactive_reply}.json`; every content value carries a `SECRET` marker.

Open:
- Raw payloads stored before this change (dev only, 30-day TTL) still hold content; they expire on their own.
- `wa_id`/`from`/`recipient_id` (customer phone numbers) are kept as metadata; the Privacy Policy promises no content, not no phone numbers. Legal review may want them hashed.
- `other_info.description` and error `message`/`details` are Meta-written text, kept for debugging.

**Follow-up (hardening wave C, phone number privacy).** Product owner decided the open phone number point: `messages[].from` and `contacts[]` (only `wa_id` was left) are dropped; `statuses[].recipient_id` becomes `recipient_country` (ISO 3166 alpha-2 via `phonenumber`, only when the number is valid for one region) + `recipient_hash` (`"<key version>:<32 hex>"`, HMAC-SHA256 keyed by secret `phone_hash_key`, input = Workspace id + number). Code: `ingest::domain::entities::recipient`, `Keep::Recipient` in `sanitize_webhook.rs`. `MessageStatus` changed accordingly, `observation::VERSION` = 2. Runbook: `docs/runbooks/phone-hash-key.md`. Still open: `wamid` often embeds the recipient number in base64 (flagged in `frontend/landing/LEGAL_REVIEW.md`).
