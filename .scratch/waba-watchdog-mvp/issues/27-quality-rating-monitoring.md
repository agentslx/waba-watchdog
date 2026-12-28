# 27 — Quality Rating monitoring

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Phone Number Quality Rating is polled hourly and updated in real time from webhooks; any downgrade raises an Alert that auto-resolves when the rating recovers.

**Blocked by:** 23, 21

**Status:** done

- [x] Hourly poll + phone_number_quality_update Observations, deduped, watermark-aware
- [x] Downgrade Alert with Playbook; auto-resolve on recovery
- [x] Quality shown per Phone Number
- [x] Seam-1 tests

## Comments

**Done (agent).**

- Ownership (`docs/design.md` section 5, deviation from the old plan "spend owns Quality Rating"): `ingest` owns the current rating per Phone Number on `waba_phone_number` (`quality_known`, `quality_revision`, `quality_checked_at`, `quality_changed_at`). It holds the token and is the only one that can re-read Meta on a webhook.
- Poll: schedule `poll-quality` (hourly, `cron(0 * * * ? *)`); the 04:00 UTC run is the daily Safety Poll, other runs are routine and skip covered push-mode WABAs (Coverage Watermark kind `phone_quality`, same rule as ticket 24).
- Webhook: `phone_number_quality_update` -> `observation.phone_quality_update` (natural key, once). Meta's payload has no rating, so `ingest` subscribes to its own Observation and re-reads that WABA's Phone Numbers at once (`refresh_after_push`).
- Rules (Seam 2 `ingest/tests/phone_quality.rs`): RED < YELLOW < GREEN, `UNKNOWN` stored but never ranked; first assessment below GREEN = `first_seen` downgrade (shown, not emailed). Signal `phone_quality.changed` (`shared_entities::phone_quality`, id per revision), published before a version-checked save (first writer wins between poll and push refresh).
- `alerts` (Seam 2 `tests/quality_alert.rs`, Seam 1 `tests/quality_api.rs`): type `quality_downgrade`, one active per Phone Number; same rating joins, further drop supersedes (keeps start rating), recovery to the start rating (GREEN if unknown) resolves with new reason `recovered`; partial recovery keeps it open. Severity RED critical, YELLOW warning. Playbook `quality-yellow` / `quality-red` (6 locales), deep link `/settings/#phone-<id>`.
- Fits ticket 40: Playbook variants `quality_yellow` / `quality_red` are editable in the admin Playbook editor (extra placeholder `{phone}`); Alert Thresholds `quality_min_rating` (`yellow` default = every drop is sent, `red` = only drops to RED) and `quality_notify_first_seen` (default off), strings in app (6 locales) and admin (en, vi).
- Flag `quality_monitoring` (basic, default on) gates poll, refresh and Alerts.
- App: phone list shows "Checked" / "Rating since"; Alerts list/detail show quality Alerts.

Not done / later:
- Messaging limit tier changes (webhook `DOWNGRADE`/`UPGRADE`, `current_limit`) are kept in the Observation only; no Alert.
- Live checks: real `phone_number_quality_update` payloads (fields, `event` values); whether `quality_rating` on `/{waba}/phone_numbers` is updated at the same time as the webhook (if it lags, the refresh finds nothing and the next poll catches it).
- Local dev: the in-memory bus does not route the push refresh (AWS only via SNS).
