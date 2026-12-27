# 04 — Observations normalized from webhooks and published on the event bus

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Accepted webhook payloads are turned into Observations (message status, template category update, phone quality update, template quality update) with natural keys, deduplicated, and published to other domains through the event bus.

**Blocked by:** 03

**Status:** done

- [x] `event-bus` module: in-memory impl (local/tests) and SNS impl with filter attributes, plus a contract suite
- [x] Message status Observation deduped by (wamid, status) with conditional put; out-of-order and duplicate statuses each stored once
- [x] template_category_update parsed into impending (correct_category) vs applied (previous_category may be missing) variants
- [x] All Meta ids kept as strings (template ids beyond 53-bit safe)
- [x] Unknown fields/entry types logged and ignored, not failing the webhook
- [x] Seam-1 tests: signed payload in → published Observations out, duplicates produce no second publish

## Comments

> **Superseded in parts (2026-12-27, code review SP-10).** The text below is history; where it differs, this note and the code win.
> - Failure path is now publish-then-mark (ADR-0003, `docs/design.md` section 5): dedupe markers are written only after the publish succeeded, so a crash means a re-publish, never a lost fact. Consumers dedupe by event id. Code: `backend/features/ingest/src/domain/usecases/record_observations.rs`, `receive_webhook.rs`.


**Done (agent).** New crate `infra-event-bus` (`shared/modules/event-bus`, features `memory` default, `sns`; `aws-sdk-sns 1.96.0`). `infra-runtime` gets `App::on_events`. `ingest` now normalizes stored payloads into Observations and publishes them. Tests: event-bus contract 5 cases x 2 impls + SNS error case, memory extras 3, runtime Lambda dispatch 5, ingest normalize 15, ingest Seam 1 observations 12 (old 19 still green).

Event types (all `version` 1, `shared_entities::observation::{event_types, VERSION}`):
- `observation.message_status` -> payload `MessageStatus` (waba_id, phone_number_id, wamid, status sent|delivered|read|failed, timestamp, recipient_id, pricing {pricing_model, category, type, subtype, billable?}, errors [{code, title, message, details}]; `is_frequency_cap_failure()` = failed + 131049).
- `observation.template_category_update` -> `TemplateCategoryUpdate` {template {waba_id, template_id, name, language}, observed_at, reclassification: `{"state":"impending", current_category, correct_category, applies_at?}` | `{"state":"applied", previous_category?, new_category}`}.
- `observation.phone_quality_update` -> `PhoneQualityUpdate` (display_phone_number, event raw string, current_limit, old_limit, max_daily_conversations_per_business as text).
- `observation.template_quality_update` -> `TemplateQualityUpdate` (template, previous_quality_score?, new_quality_score).

Decisions later tickets must know:
- **Schemas live in `shared-entities`** (`shared/entities/src/observation.rs`, now depends on `serde` only). Other domains depend on that, never on `ingest`. Category/quality/pricing values are Meta raw strings (consumers normalize, e.g. `authentication-international`).
- **Envelope** (`infra_event_bus::Envelope`, JSON = SNS body): `{id, type, version, occurred_at (Unix s), workspace_id?, connection_id?, payload}`. SNS message attributes: `event_type` (String), `event_version` (Number), `workspace_id`, `connection_id` (String, only when set). Max 256 KiB (both impls reject bigger with `Error::TooLarge`).
- **Envelope id** for Observations = hex sha256(`workspace_id|natural_key`): stable for the same fact, so consumers can dedupe SNS redeliveries by id.
- **Dedupe**: table `observation_dedupe` (row `ingest::data::datasources::db_datasource::ObservationDedupeRow`), key (workspace_id, natural key), put_if_absent, TTL 7d. Natural keys from `Observation::natural_key()`: `message_status|wamid|status`; template category `...|impending|current|correct` / `...|applied|previous|new`; phone and template quality include entry `time`. Scope is the Workspace, so the same WABA via two connections publishes once per Workspace.
- **Failure path**: if a publish fails, its natural key and the payload dedupe key are released and the webhook returns 500, so Meta's retry re-processes the body; already published facts stay deduped. A Lambda crash between the conditional put and the publish still loses that one fact (Safety Poll covers templates; spend reconciles daily). *(Superseded, see the note under Comments.)*
- **Lenient parsing**: non-JSON body, other `object`, unknown change fields (`account_update`, ...), unknown statuses (`playing`, ...), statuses without id/timestamp and unreadable values are logged (`webhook part ignored`) and skipped; the webhook still returns 200. Meta ids are read from strings or exact JSON integers (u64/i64), never floats. Inbound `messages`/`contacts` are ignored silently.
- **How a domain subscribes**: implement `infra_event_bus::EventHandler`, register with `infra_runtime::App::new(..).on_events(handler)`. On Lambda the runtime then dispatches SNS events to the handler and any other payload to the router (same Lambda serves HTTP). Without a handler the HTTP path is unchanged (`lambda_http::run`). Locally there is no cross-process bus: in-process wiring is `MemoryBus::subscribe(Filter::event_types([..]), handler)`. Usage in `backend/CLAUDE.md` "Event bus and Observations".
- **Config**: `EVENT_BUS_TOPIC_ARN` set -> SNS, else memory bus. Pulumi (ticket 16) must create the topic, set the env on `ingest`, grant `sns:Publish`, and create per-domain subscriptions with a filter policy on `event_type` + a DLQ.
- New fixture: `messages_status_read_without_delivered_free_tier.json` (read without delivered, `free_customer_service`/`free_tier`, no `billable`).

Open:
- SNS impl tested only against a wiremock endpoint (Query protocol), not real SNS / LocalStack.
- `infra-runtime` uses `lambda_http::Adapter` and `lambda_http::request::LambdaRequest` (public but `doc(hidden)`) to keep the HTTP conversion identical; re-check on `lambda_http` upgrades (test `http_events_still_reach_the_router` covers it).
- Schedule events (EventBridge Scheduler) not added; same pattern: `on_schedule` + one more arm in `infra_runtime::lambda::dispatch`.
- No consumer exists yet; locally published events just stay in the in-memory bus of the `ingest` process.
