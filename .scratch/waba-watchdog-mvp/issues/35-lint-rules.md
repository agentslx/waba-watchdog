# 35 — Lint rules engine

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A user pastes or picks a Template draft with variable samples and gets a Lint: each finding highlights the phrase, explains why it sounds like Marketing and suggests a Utility-safe rewrite. Works in the 6 launch languages; counts against the monthly Lint Entitlement; the operator edits rules in admin.

**Blocked by:** 19

**Status:** ready-for-agent

- [ ] Rule engine (phrase lists, discount/CTA patterns, emoji/URL heuristics, variable sample checks) with rules in DB per language
- [ ] Lint UI with highlighted findings (all locales)
- [ ] Lint Entitlement counting and remaining count shown
- [ ] Admin rule editor
- [ ] Seam-2 tests for rules (test-first)
