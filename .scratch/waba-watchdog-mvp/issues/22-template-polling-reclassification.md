# 22 — Template polling and Reclassification detection

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Templates are polled daily (every 6h in the last 5 days of the month). The product stores Template state, a snapshot at every change and Category history, detects Impending (correct_category differs) and Applied Reclassifications, and shows a flagged-templates view.

**Blocked by:** 20

**Status:** done

- [x] Scheduler rule → templates Lambda loops WABAs (deviation: the `ingest` Lambda runs the schedule, see Comments)
- [x] Template category state Observation keyed (template_id, category, correct_category); first writer wins
- [x] Detection of Impending vs Applied, including Applied without previous Category (diff with stored state)
- [x] Publishes Reclassification signals
- [x] Flagged-templates view and Template detail with history + snapshots (all locales)
- [x] Seam-2 tests for detection logic; Seam-1 tests for the poll

## Comments

- Ownership (`docs/design.md` section 5): `ingest` holds the tokens, so it runs `poll-templates` (daily 03:00 UTC) and `poll-templates-month-end` (every 6h, last 5 days of month), loops WABAs via the `all_wabas` index and publishes `observation.template_state`. `templates` owns Template state, revisions + snapshots, category Observations, detection, and publishes `reclassification.detected` (`shared_entities::reclassification`) for ticket 23. `templates` polling directly would need all `ingest` table grants + cipher keys. `ingest` no longer stores Templates (`waba_template` removed).
- Each poll records connection health per WABA (ticket 21 `HealthRecorder`): success = last poll, Meta error = issue.
- Flag `template_monitoring` (basic, default on) gates poll, handler and API (403 `feature_disabled`).
- API: `GET /templates/catalog?flagged=&cursor=`, `GET /templates/catalog/{template_id}`. App: `/templates` (flagged + all), `/templates/view?id=`; Lint "Start from a Template".
- Notes: A->B->A inside the 7-day dedupe window shows the second A only after the marker expires. History of a removed WABA is kept. Live-check that Meta returns `correct_category` / `previous_category` on `message_templates`. No fan-out per WABA yet (one Lambda run loops all; timeout 300 s). Old `connected_waba` rows need a rewrite to enter the `all_wabas` index (none in prod).
