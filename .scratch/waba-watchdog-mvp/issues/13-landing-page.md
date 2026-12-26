# 13 — Landing page (Astro, single page)

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A public single-page landing site in 6 locales with sections: problem, proof, how it works, features, pricing (from the shared Plan catalog) with ROI calculator, FAQ and call to action. Copy is written for end users.

**Blocked by:** 06

**Status:** done

- [x] frontend/landing with Astro using shared packages; install and use the landing-page-design skill
- [x] Original end-user copy (not copied from internal docs), translated professionally in all locales
- [x] ROI calculator: monthly volume × country Utility/Marketing price gap
- [x] Pricing section with monthly/annual toggle; regional price note
- [x] Mobile-first; Lighthouse performance/SEO targets met; sitemap and meta tags per locale
- [x] Playwright smoke per locale

## Comments

Built: `frontend/landing` (`@waba/landing`), Astro 7 static output, built-in i18n routing with `prefixDefaultLocale: false` (`en` at `/`, others at `/<locale>/`), Tailwind v4 via `@tailwindcss/vite` with the shared preset and tokens. Only two React islands (`client:visible`): `PricingTable.tsx` (monthly/annual toggle) and `RoiCalculator.tsx`. Everything else is zero-JS `.astro`. Sections in order: hero (Alert mock with real numbers), problem, proof (multiples for Brazil, North America, India plus the worked Brazil example; footnote cites Meta's USD rate card effective 2026-10-01), how it works (advisory-only box), features (7), tagline reveal, ROI calculator + sample rate table (14 Markets, marked as estimates), pricing (Free/Starter/Pro highlighted/Agency, Scale/Enterprise "Contact sales", regional note "up to 50% less", Paddle tax note), FAQ (8 Q&A + FAQPage JSON-LD), final CTA, footer.

Shared, additive:
- New `frontend/shared/plans` (`@waba/plans`): `PLANS` (prices, Entitlement limits, feature ids, `highlighted`), `planPrice`, `annualSavingsUsd`, `agencyPrice` (10 included, $9 then $6 from the 51st, annual = 10 months), `REGIONAL_BANDS`, `MAX_REGIONAL_DISCOUNT`, `TRIAL_DAYS`. Labels are not in the package; each consumer translates `FeatureId`s (landing: `pricing.feature<Id>`). Ticket 10 (app pricing) should import it, not copy prices.
- `@waba/i18n`: `messages/landing/<locale>.json` (6 locales) and a `landing` set in `check-catalogs.ts` (missing/extra keys, ICU args, glossary checked); `formatCurrency` takes optional precision options; light subpath exports `@waba/i18n/format` and `@waba/i18n/locales` so islands do not pull every catalog.
- Root scripts: `build`/`e2e` cover app + landing, `dev:landing`; `make fe-dev-landing`. CI job unchanged (it runs the same make targets). Root `engines.node` bumped to `>=22.23` (Astro 7 needs it).

Rates: `landing/src/lib/rates.ts` is a sample from Meta's "USD list rates" file on developers.facebook.com/docs/whatsapp/pricing (effective 2026-10-01). Meta already lists a card for 2027-01-01 (India/Indonesia lower, Colombia Utility higher): update the file then. Hero/proof numbers come from the same data via `moneyAtRisk`, so copy and calculator cannot drift.

Skills: landing-page-design installed to `~/.claude/skills/landing-page-design` (cloned from github.com/elayadesign/ai-design-skills; the page's `npx skills add` is the generic installer). Applied: one primary CTA, section order, named text styles (`heading-1`, `body-6`, ... in `global.css`), Phosphor icons inlined at build time, base curve `ease-settle`, IntersectionObserver scroll reveals and the word-by-word tagline reveal (Intl.Segmenter, so CJK splits), flat backgrounds, gradient only on hero text, 680px hero measure, skip link, favicon, OG image, FAQ schema. Deliberate deviations: IBM Plex Sans kept (shared design system, Vietnamese subset) instead of Geist/Manrope; unlit tagline words at 40% instead of 25 to 35% to keep 3:1 contrast; Indonesian keeps its reduplication hyphens (diam-diam, masing-masing). ui-ux-pro-max: design-system run confirmed the Hero + Features + CTA pattern and trust blue; its glassmorphism suggestion rejected again (flat, as in ticket 06); Astro stack guidance (static `.astro`, islands only for interaction) followed.

Lint: ESLint also parses `.astro` (astro-eslint-parser) with the same `i18next/no-literal-string` and physical-class rules (verified with a probe file).

Checks: `make fe-lint` (i18n app + landing, ESLint, logical CSS, `astro check` + tsc), `make fe-test` (plans 13, landing 13, i18n 17), `make fe-e2e` (landing 26: per locale render/meta/hreflang, pricing toggle $49 -> $40.83 billed $490, ROI Brazil 50,000 -> $2,785 / $33,420 and invalid-input alert, 390px no horizontal scroll; plus language switcher and sitemap; app 16) all green. Lighthouse 13 on the local static build: `/` mobile and desktop 100/100/100/100 (performance/accessibility/best practices/SEO); `/vi/` 100 across; `/zh-CN/` mobile performance 99, rest 100.

Open / for later tickets:
- Domains: `PUBLIC_SITE_URL` (default `https://waba-watchdog.pages.dev`) and `PUBLIC_APP_URL` (default `https://waba-watchdog-app.pages.dev`) are placeholders until ticket 18. CTAs go to `<app>/<locale>/sign-up/` and `/sign-in/`; ticket 07 should use those routes (or update `src/lib/links.ts`).
- Footer and "Contact sales" link to `/<locale>/{about,contact,terms,privacy,refund,cookies,dpa,acceptable-use,subprocessors}/`, which 404 until ticket 14. Ticket 14: also add the pages to `PAGES` in `src/pages/sitemap.xml.ts`.
- 404 page is en only (static hosts serve one 404). No analytics/consent yet (ticket 15).
- OG image is language neutral (`node scripts/og-image.mjs` regenerates `public/og.png`).
- Translations written by the agent; native review before launch. zh-CN localizes Plan names (免费版/入门版/专业版/代理商版/规模版/企业版); other locales keep the English Plan names except Free. Ticket 10 should reuse the same names.
- Regional pricing: only the headline discount is shown; exact band prices and the "no monthly price under $15" rule belong to ticket 34.
