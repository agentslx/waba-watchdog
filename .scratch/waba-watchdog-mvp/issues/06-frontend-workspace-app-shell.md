# 06 — Frontend workspace and app shell with 6 locales

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A pnpm frontend workspace with shared packages and a Next.js app shell (static export) that renders in all 6 launch locales, with translation and literal-string checks enforced in CI.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] pnpm workspace: frontend/shared (ui kit + design tokens, i18n catalogs, config for eslint/tsconfig/tailwind), frontend/app
- [ ] Install and use the ui-ux-pro-max skill for the design system
- [ ] Next.js static export with next-intl and locale path segment; locales en, es-419, pt-BR, id, zh-CN, vi; language switcher
- [ ] Layout uses CSS logical properties (RTL-ready); a dev-only RTL toggle shows no broken layout
- [ ] CI: missing/extra i18n keys check across locales; ESLint rule blocks literal UI strings
- [ ] Glossary of never-translated terms (e.g. WABA, Utility, Marketing) in the i18n package; frontend CLAUDE.md states the "all locales, professional tone" rule
- [ ] Playwright smoke test per locale
