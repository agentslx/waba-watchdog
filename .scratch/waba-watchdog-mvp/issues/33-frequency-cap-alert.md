# 33 — Frequency-Cap Failure spike Alert

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** When Frequency-Cap Failures (error 131049) reach the threshold (default ≥20 per WABA in 15 min), an Alert fires with a 1-hour cooldown and a Playbook explaining the marketing cap.

**Blocked by:** 29, 23

**Status:** done

- [x] Counting failed statuses with 131049 per WABA per window
- [x] Threshold + cooldown; Playbook
- [x] Seam-1 tests


## Comments

**Done (agent).**

- Counting (`spend`, new module `frequency_cap`): each failed status with error 131049 is counted once per (Workspace, WABA) and fixed 15-minute UTC bucket in `frequency_cap_window_count` (atomic add); `frequency_cap_failure` stores the per-message marker (7 d) so a redelivered status is counted once. The count is published as `frequency_cap.counted` v1 (`shared_entities::frequency_cap`). Other error codes, other statuses and other WABAs do not count.
- Alert (`alerts`): type `frequency_cap`, one active Alert per WABA and window (`frequency_cap:<waba>:<window_start>`). It opens when the window count reaches `frequency_cap_failures` (default 20), with a per-WABA cooldown marker `alert_frequency_cap_cooldown` (`frequency_cap_cooldown_minutes`, default 60). Spike Alerts do not auto-resolve: open -> acknowledged -> resolved by hand. Playbook variant `frequency_cap` explains the per-user Marketing cap and has three steps (pause Marketing sends, wait for the cap window to reset, check opt-in). Texts in Fluent, 6 locales.
- Thresholds (ticket 40): registered `frequency_cap_failures` (20), `frequency_cap_window_minutes` (15, fixed range 15..15 because buckets are fixed 15-minute windows), `frequency_cap_cooldown_minutes` (60). Catalog strings added in the app (6 locales) and admin (en, vi). Admin Playbook strings for the new variant and steps added (en, vi).
- Deployment: `spend` publishes; new tables `frequency_cap_failure`, `frequency_cap_window_count`; `alerts` subscribes `frequency_cap.counted` and gets table `alert_frequency_cap_cooldown`.
- Action Webhook: new type arm (`suggest` pause on `waba` with reason `frequency_cap_spike`, scope WABA, facts count/window). The Action Webhook guide text does not yet show this type.
- Frontend: `AlertType`/`ALERT_TYPES` include `frequency_cap` (type filter and Channel routing); labels in all 6 locales. No new screen; the generic Alerts list/detail renders it.
- Tests: `spend/tests/frequency_cap.rs` (counting, errors, redelivery, windows, WABA isolation, publish retry), `alerts/tests/frequency_cap_api.rs` (targeted flow, real 131049 -> spend -> alerts chain, cooldown, new spike after cooldown, per-WABA isolation, admin/workspace thresholds, flag off, fake clock), threshold registry/settings tests updated.
- Open: the Action Webhook customer guide page does not yet document the frequency-cap payload; the `frequency_cap_window_minutes` setting cannot change the fixed 15-minute counter buckets.
