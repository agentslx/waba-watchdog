# 37 — Appeal Pack

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** For any Reclassification the user opens an Appeal Pack (timeline, Template snapshots, triggering Observations, delivery stats, LLM-drafted appeal text), prints it to PDF or downloads CSV/JSON, follows a WhatsApp Manager filing guide, and sees a 60-day countdown.

**Blocked by:** 22, 36

**Status:** done

- [x] Backend assembles the pack from stored history
- [x] Printable view + CSV/JSON export
- [x] LLM appeal text (English) via 36
- [x] Filing guide and countdown (all locales)
- [x] Seam-1 tests for assembly (+ Seam-2 for deadline and assembly rules)

## Comments

- Backend (`templates`): `domain/usecases/appeal_pack.rs` (pure assembly, Seam 2 `tests/appeal_pack.rs`), `appeal_draft.rs` (load from storage + AI text job), routes `presentation/appeal_handler.rs`, Seam 1 `tests/appeal_pack_api.rs` (wiremock model).
- API: `GET /templates/catalog/{id}/appeal-pack?revision=` (default: newest Applied Reclassification), `POST .../appeal-pack/draft {revision}`, `GET .../appeal-pack/draft?revision=`. Errors 403 `feature_disabled` (flag `appeal_pack`), 403 `appeal_pack_not_in_plan` (Plan Feature `appeal_pack`, Pro and up; no Entitlements copy = Free), 404 `template_not_found` / `reclassification_not_found`.
- Pack: Template, Reclassification (revision, from, to, detected at, deadline = +60 days, days left rounded up, expired), snapshot before (revision before) and after, `content_unchanged`, Category history, timeline (all revisions), category state Observations, Utility evidence = rule Lint of the content before (not counted; `no_content` / `language_unsupported`), English fill-in appeal text with `[...]` blanks, AI state, the AI draft.
- AI appeal text: flag `appeal_pack_ai_text` (LLM, default off; off = `disabled`, the pack works with the fill-in text). Same model/config as AI Lint (Rig port `LlmReviewer`, the prompt now carries its own JSON Schema), async job `appeal_pack.draft_requested` (`shared_entities::appeal_pack`, consumed by `templates`), strict JSON `{"appeal_text"}` (max 4000 chars). Counted against `llm_lints_per_month` (the Plan's one LLM budget, shared counter with AI Lint, reported to billing as `lint.ai_usage` with event ids `appeal_draft.<id>.counted|refunded`); failed = given back; 120 s deadline on read. One draft per Reclassification (table `appeal_draft`, TTL 90 days), a new one replaces a finished one.
- App: `/templates/appeal?id=&revision=` (`components/appeal-pack.tsx`, client `lib/appeal-api.ts`), links from flagged Templates and Template detail. Print CSS (`globals.css`: shell and `[data-print-hide]` hidden), CSV/JSON download built in the browser (CSV cells guarded against formulas), filing guide, countdown. All 6 locales.
- Deviation: delivery stats are not in the pack yet: no per-Template message stats are stored (they come with Template analytics, ticket 38, after opt-in consent).
- Deep link for alerts (ticket 23): `/templates/appeal?id=<template id>&revision=<revision>` (`revision` of `reclassification.detected`).
- Human steps: native review of the new strings (es-419, pt-BR, id, zh-CN, vi); check the WhatsApp Manager steps (button "Request review") against the live UI.
