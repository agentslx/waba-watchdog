# 06 — Frontend workspace and app shell with 6 locales

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A pnpm frontend workspace with shared packages and a Next.js app shell (static export) that renders in all 6 launch locales, with translation and literal-string checks enforced in CI.

**Blocked by:** 01

**Status:** done

- [x] pnpm workspace: frontend/shared (ui kit + design tokens, i18n catalogs, config for eslint/tsconfig/tailwind), frontend/app
- [x] Install and use the ui-ux-pro-max skill for the design system
- [x] Next.js static export with next-intl and locale path segment; locales en, es-419, pt-BR, id, zh-CN, vi; language switcher
- [x] Layout uses CSS logical properties (RTL-ready); a dev-only RTL toggle shows no broken layout
- [x] CI: missing/extra i18n keys check across locales; ESLint rule blocks literal UI strings
- [x] Glossary of never-translated terms (e.g. WABA, Utility, Marketing) in the i18n package; frontend CLAUDE.md states the "all locales, professional tone" rule
- [x] Playwright smoke test per locale

## Comments

Built: pnpm workspace `frontend/` (pnpm 12, Node >= 22.18). Packages: `@waba/config` (`shared/config`: ESLint flat config factory, tsconfig base + nextjs, Tailwind v4 preset CSS, `check-logical-css` bin), `@waba/ui` (`shared/ui`: tokens, self-hosted IBM Plex Sans, UI kit Button/Card/Badge/PageHeader/StatCard/EmptyState), `@waba/i18n` (`shared/i18n`: `messages/app/<locale>.json`, `APP_LOCALES`/`LOCALE_INFO`/`matchLocale`, `NEVER_TRANSLATED` glossary, format helpers, `checkCatalogs` + `scripts/check-catalogs.ts`), `@waba/app` (`app`: Next.js 16 App Router, `output: 'export'`, `trailingSlash`, next-intl 4, `[locale]` segment, `localePrefix: 'always'`, no middleware). Shared packages are consumed as TS source (`transpilePackages`), no build step. `admin`/`landing` are already listed in `pnpm-workspace.yaml`.

Design system (ui-ux-pro-max, installed globally with `uipro init --ai claude --global`): style Data-Dense Dashboard (flat, no glassmorphism even though the generator suggested it, it hurts dense data UIs), trust-blue primary `#2563eb`, navy nav rail `#0f172a`, slate neutrals, semantic success/warning/danger/info + subtle fills, all AA. Type IBM Plex Sans ("Financial Trust" pairing, has Vietnamese subset), CJK via system fonts. 4px spacing grid, `w-sidebar` 240px, `h-header` 56px, `max-w-content` 1280px, radius sm/md/lg, `shadow-card`. Tokens: `frontend/shared/ui/src/tokens.css` (semantic names only, used as Tailwind classes like `bg-surface`, `text-muted-foreground`).

Routes: `/` picks locale from `navigator.languages` (`matchLocale`), `/<locale>/` dashboard, `/<locale>/alerts/`, `/templates/`, `/settings/`. Language switcher keeps the current page. Dev-only "RTL preview" checkbox in header (`NODE_ENV=development`); Playwright also flips `dir=rtl` on the static build and checks the nav moves to the right with no overlap and no horizontal scroll.

Checks: `make fe-lint` = `i18n:check` (missing/extra/empty keys, ICU argument mismatch, dropped glossary terms vs en) + ESLint (`i18next/no-literal-string` on JSX text and user-facing attributes; `no-restricted-syntax` on physical Tailwind classes) + `check-logical-css` + `tsc`. `make fe-test` = Vitest (16 tests: format helpers, matchLocale, catalog check). `make fe-e2e` = build + Playwright chromium (16 tests: every page in every locale, nav, switcher, root redirect, RTL, 375px). CI job `frontend` runs these.

How to add a page / key / locale: see `frontend/CLAUDE.md`. Short: page = `app/src/app/[locale]/<name>/page.tsx` with `setRequestLocale` + `getTranslations` + translated `generateMetadata`, nav item in `app-shell.tsx`, add to `PAGES` in `e2e/smoke.spec.ts`. Key = add to `en.json` and the 5 other catalogs, then `make fe-lint`. Translation keys are type-checked against `en.json` (`src/global.d.ts`).

Notes for later tickets:
- Time zone is `UTC` in `app/src/i18n/request.ts` until Workspace settings exist; currency on the dashboard is a USD placeholder.
- `frontend/app/AGENTS.md` is written by `next dev`; committed so the tree stays clean.
- Admin catalogs (en, vi): add `messages/admin/` and a `SETS.admin` entry in `scripts/check-catalogs.ts`.
- Translations were written by the agent, not a native reviewer; have native speakers review before launch.
