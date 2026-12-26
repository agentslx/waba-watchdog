# 33 — Frequency-Cap Failure spike Alert

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** When Frequency-Cap Failures (error 131049) reach the threshold (default ≥20 per WABA in 15 min), an Alert fires with a 1-hour cooldown and a Playbook explaining the marketing cap.

**Blocked by:** 29, 23

**Status:** ready-for-agent

- [ ] Counting failed statuses with 131049 per WABA per window
- [ ] Threshold + cooldown; Playbook
- [ ] Seam-1 tests
