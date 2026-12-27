# 20 — Connect a WABA in Polling mode

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** In the onboarding wizard a user (BSP or direct) is guided to create a read-only system user token, adds a Meta App Connection, and sees their WABAs, Phone Numbers and Templates discovered automatically.

**Blocked by:** 19

**Status:** done

- [x] Wizard picks Data Mode from simple questions (BSP or not) and shows step-by-step guidance in all locales
- [x] `meta-graph` module: Graph API client with rate-limit handling; fake Meta server in tests
- [x] Token validated against the WABA before saving; encrypted storage; only last 4 chars ever returned
- [x] A WABA already connected to another Workspace is rejected
- [x] Discovery of WABAs, Phone Numbers, Templates; WABA currency read for default Workspace Currency
- [x] Rotate and remove connection
- [x] Seam-1 tests with fake Meta server

## Comments

Done on branch `worktree-agent-afcdf82e7b4f218ac`.

- Owner of Meta App Connections is `ingest` (product, all Data Modes), not `workspace` as `docs/design.md` said before: `workspace` goes to the saas-template (ADR-0008). `design.md` updated.
- API (`ingest`, owner only, edge prefix `/connections`): `GET /connections`, `POST /connections` `{system_user_token, waba_id?}` (201 `{connection, read_only}`), `PUT /connections/{id}/token`, `DELETE /connections/{id}` (204). Errors: 422 `token_invalid` | `token_missing_scope` | `waba_id_required` | `waba_not_accessible` | `too_many_wabas`; 409 `waba_already_connected` | `waba_already_in_workspace`; 404 `connection_not_found`; 503 `meta_rate_limited` (+ Retry-After); 502 `meta_unavailable`; 403 `workspace_required` | `forbidden`.
- WABA discovery: `debug_token` granular scope target ids; when Meta lists none the user enters the WABA ID. A token covering a WABA held by another Workspace is rejected as a whole (all or nothing).
- Workspace Currency: `ingest` publishes `workspace.currency_suggested`; `workspace` applies it only while the currency is still the initial default (new source `suggested`). The wizard also preselects it.
- Guidance is text steps + a link to Business settings; no screenshots yet (needs real Meta UI captures, human step).
- Tables: `waba_claim`, `connected_waba`, `waba_phone_number`, `waba_template` (ingest). Polling schedules are later tickets (22, 27, 31).
