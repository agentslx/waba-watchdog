# 35 — Lint rules engine

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A user pastes or picks a Template draft with variable samples and gets a Lint: each finding highlights the phrase, explains why it sounds like Marketing and suggests a Utility-safe rewrite. Works in the 6 launch languages; counts against the monthly Lint Entitlement; the operator edits rules in admin.

**Blocked by:** 19

**Status:** done

- [x] Rule engine (phrase lists, discount/CTA patterns, emoji/URL heuristics, variable sample checks) with rules in DB per language
- [x] Lint UI with highlighted findings (all locales)
- [x] Lint Entitlement counting and remaining count shown
- [x] Admin rule editor
- [x] Seam-2 tests for rules (test-first)

## Comments

### Backend: new `templates` feature (Lambda, local port 8087; 8086 went to `spend`)
- Lint lives in `templates` (design.md section 3); Template state, Reclassification and Appeal Pack join later (22, 37).
- Engine: `domain/usecases/run_lint.rs`, pure. Rule kinds `phrase` (case-insensitive, whole words except Chinese), `pattern` (regex-lite, ASCII case folding), `emoji` (more than `threshold` flags each cluster), `url` (links with a term: shorteners, `utm_`, campaign paths), `variable_sample` (`{{n}}`/`{{name}}` without a sample). Samples are linted too (part `sample`). A finding inside a stronger/equal one at the same place is dropped. Verdict: any high = `likely_marketing`, else any = `needs_review`, else `looks_utility`.
- Rule shape (`LintRule`): `id, language, kind, signal, severity, enabled, terms[], threshold, rewrite, note, updated_at, updated_by`. `signal` (promotion, discount, call_to_action, urgency, emoji, url, variable_sample) = why; the app explains it in the UI language. `rewrite` is in the Template's language.
- Finding shape (open for ticket 36): `source` (`rules`; LLM adds its own), `rule_id`, `signal`, `severity`, `location {part, index?, variable?, start, end}` (code point offsets), `text`, `rewrite`, `note`.
- Defaults: `domain/entities/default_rules.rs`, 10 rules with the same ids in en, es-419, pt-BR, id, zh-CN, vi. Seeded on first read of a language (marker row `lint_rule_seed`), so deleted rules stay deleted. Later changes to the defaults reach only unseeded languages.
- Tables: `lint_rule` (language / id), `lint_rule_seed`, `lint_usage` (Workspace / month, atomic add, TTL ~13 months), `templates_entitlements` (copy of `entitlements.changed`). Caller's Workspace from `workspace::directory` (Members by user).
- Routes: `GET /templates/lint` (languages + usage), `POST /templates/lint` (`{language, draft{header?, body, footer?, buttons?}, samples}`), admin `GET /templates/admin/lint-rules?language=`, `PUT|DELETE /templates/admin/lint-rules/{language}/{id}` (audited `lint_rule.set|delete`). Errors: `lint_language_unsupported`, `lint_draft_invalid` (Meta lengths), `lint_not_in_plan` (403), `lint_limit_reached` (429, body has `usage`), `workspace_not_found`, `lint_rule_*`.
- Tests: Seam 2 `tests/lint_rules.rs` (22, written red first), `tests/lint_quota.rs` (reserve, concurrency); Seam 1 `tests/lint_api.rs`, `tests/lint_admin.rs`.

### Monthly Lint Entitlement (decision to check)
- The Plan catalog meters only AI Lints (`llm_lints_per_month`, Free = 0); rule-based Lint is the feature `lint` on every Plan. So `quota::lint_limit` gives: no Entitlements copy (= Free) or feature `lint` -> unlimited; no `lint` feature -> not in Plan (403). Every Lint is still counted per month, atomically (add, then take back when over a fixed limit; concurrent Lints never pass it), and the usage is shown. A fixed monthly cap is a one-line change in `lint_limit`; ticket 36 should count AI reviews against `llm_lints_per_month` with the same `reserve_lint`.
- Lint usage is not reported to billing (`GET /billing` `usage.llm_lints` stays for AI Lints, ticket 36).

### Frontend
- App `/templates/lint` (link card on Templates): language, header, body, footer, buttons, one sample field per detected variable; results with verdict, text with `<mark>` highlights per part, finding list (severity, signal label + why, rewrite). Usage line; refused cases with upgrade link. All 6 locales. Vitest `lint-workbench.test.tsx`, Playwright `e2e/lint.spec.ts` per locale + smoke page.
- "Pick an existing Template" is not built: no Template data yet (ticket 22). The page says so.
- Admin `/lint-rules`: language select, rule table, editor drawer (`?open=<id>|new`), delete with confirm, reason. en + vi. Vitest `lint-rules.test.tsx`, Playwright in `e2e/ops.spec.ts`.

### Deployment
- `deployment/src/domains.ts`: domain `templates` (subscribes `entitlements.changed`, tables above + read on workspace tables + audit), routes `/templates` and `/templates/admin/` (Access). Edge `wrangler.jsonc` local routes. Pages env `VITE_TEMPLATES_API_URL`; CSP API vars `TEMPLATES_API_URL` (app + admin). `make dev-templates`.

### Human steps
- Native review of the default rule phrases and rewrites (es-419, pt-BR, id, zh-CN, vi) and of the new UI strings.
- Product decision: should rule-based Lint get a fixed monthly cap per Plan? Today unlimited on every Plan.
- Deploy creates the new Lambda; check the smoke `GET /templates/lint` -> 401.
