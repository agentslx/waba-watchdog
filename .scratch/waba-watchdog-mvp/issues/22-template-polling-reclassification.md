# 22 — Template polling and Reclassification detection

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Templates are polled daily (every 6h in the last 5 days of the month). The product stores Template state, a snapshot at every change and Category history, detects Impending (correct_category differs) and Applied Reclassifications, and shows a flagged-templates view.

**Blocked by:** 20

**Status:** ready-for-agent

- [ ] Scheduler rule → templates Lambda loops WABAs
- [ ] Template category state Observation keyed (template_id, category, correct_category); first writer wins
- [ ] Detection of Impending vs Applied, including Applied without previous Category (diff with stored state)
- [ ] Publishes Reclassification signals
- [ ] Flagged-templates view and Template detail with history + snapshots (all locales)
- [ ] Seam-2 tests for detection logic; Seam-1 tests for the poll
