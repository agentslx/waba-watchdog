# 40 — Admin and Workspace Alert thresholds, Playbook editor

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The operator edits default Alert thresholds and Playbook content in all languages; users override thresholds per Workspace.

**Blocked by:** 23, 12

**Status:** done

- [x] Global defaults in admin; per-Workspace overrides in app
- [x] Playbook editor with per-locale content and preview
- [x] Alerts use the effective threshold
- [x] Seam-1 tests

## Comments

**Done (agent).** All in the `alerts` Lambda (product-only, ADR-0008), like Rate Cards in `spend` and Lint rules in `templates`.

### Alert Thresholds
- Registry `alerts::domain::entities::threshold::REGISTRY`: typed entries (`bool`, `int` with min/max/unit, `choice` with options). Effective value = Workspace override > admin default > code default (`resolve`, Seam 2 `tests/thresholds.rs`, written first). A stored value that no longer fits (removed entry/option, narrowed range) is ignored.
- The spec gives Reclassification no number ("immediate"), so the two real entries today are delivery rules of the existing Alert type:
  - `reclassification_min_severity` (`info` | `warning` | `critical`, default `info`): below it the Alert is shown in the app but not sent to Channels.
  - `reclassification_notify_first_seen` (bool, default false): the ticket-23 flood guard, now switchable.
- Read once when an Alert opens (`raise_alert` -> `threshold::delivers`); existing Alerts never change. `Alert::notifies()` was removed; `channel::route` no longer filters (ticket 25: keep it that way, the threshold check runs before routing).
- Tickets 27 / 32 / 33 add their entries (e.g. `frequency_cap_failures` int 20, `frequency_cap_window_minutes` 15, `frequency_cap_cooldown_minutes` 60, `budget_warn_percent` 80) + catalog strings in app and admin. API, storage and both UIs are generic.
- Routes: app `GET /alerts/settings`, `PUT /alerts/settings/thresholds/{key}` (owner only, 403 `forbidden`); admin `GET /alerts/admin/thresholds`, `PUT /alerts/admin/thresholds/{key}` (`{value|null, reason}`, audited `alerts.threshold.set|cleared`, target `threshold.<key>`).

### Playbook editor
- Operator texts per variant (4 Reclassification variants), locale (6) and field (`what`, `why`, each step); plain text with `{template}` `{from}` `{to}` `{waba}` `{deadline}`, <= 1000 chars. Unset field or locale = built-in Fluent text (fallback always there).
- Versioned: each save is a new immutable row `alert_playbook_version` (number = optimistic lock, 409 `playbook_conflict`), audited `alerts.playbook.saved` in the same transaction (after = texts, before = version only, to stay under the item size limit). `{}` = back to built-in (a new version).
- An Alert stores `playbook_version` at creation; app, list and emails render with that version (immutable rows, cached per instance).
- Routes `/alerts/admin/playbooks`, `/alerts/admin/playbooks/{variant}` (GET/PUT), `.../preview` (POST, sample Alert, nothing saved).

### Wiring
- Deployment: alerts tables + `audit_entry`, route `/alerts/admin/` behind Access; admin Pages env `VITE_ALERTS_API_URL`; edge local route; CSP admin `ALERTS_API_URL`.
- Frontend: admin `/alert-settings` (thresholds + Playbook editor with locale tabs, preview, history; en + vi); app Settings card "Alert Thresholds" (6 locales).
- Glossary: new term **Alert Threshold** (`CONTEXT.md`).

### Open
- Workspace overrides are not in the admin audit log (user setting); the row keeps who/when.
- Playbook steps and deep links are fixed per variant; only texts are editable.
- Translations (vi admin, 5 app locales) need a native review.
