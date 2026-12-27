# 14 — Info and legal pages

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The landing site has About, Contact, Terms (with advisory-only clause), Privacy, Refund, Cookie Policy, DPA, Acceptable Use and Subprocessors pages in all locales, linked from the footer and the app.

**Blocked by:** 13

**Status:** done

- [x] All pages drafted, marked internally as pending lawyer review
- [x] Terms state the product is advisory only and never acts on customer systems
- [x] Subprocessors list matches the stack (AWS, Cloudflare, Clerk, Paddle, LLM provider, Sentry, analytics) *(Superseded, see the note under Comments.)*
- [x] Refund policy meets Paddle requirements
- [x] All locales; i18n checks pass

## Comments

> **Superseded in parts (2026-12-27, code review SP-09).** The text below is history; where it differs, this note and the code win.
> - Clerk is gone (ticket 43, own auth). Subprocessors and cookies today (`frontend/landing/src/lib/legal-tables.ts`): no Clerk row; Google (Sign in with Google) is a subprocessor; our own necessary cookies `waba_refresh` and `waba_oidc` replace the Clerk cookies.


Built: 9 pages x 6 locales at `/<page>/` (en) and `/<locale>/<page>/`: `about`, `contact`, `terms`, `privacy`, `refund`, `cookies`, `dpa`, `acceptable-use`, `subprocessors` (slugs in `landing/src/lib/links.ts`, `ALL_PAGES`). Routes `src/pages/[page].astro` and `src/pages/[locale]/[page].astro` -> `InfoPage.astro` -> `AboutPage` / `ContactPage` / `LegalPage`. All in sitemap with hreflang. Footer (ticket 13 links) now resolves; Header nav anchors point to the home page from subpages and the language switcher keeps the current page.

Content:
- Legal texts in a new catalog set `shared/i18n/messages/legal/<locale>.json` (checked by `i18n:check` as set `legal`). Structure per doc: `title`, `description`, `intro`, `sections.<id>.{heading, p1.., ul..}`; `LegalPage.astro` renders it generically (en key order), with sticky TOC on desktop, 65ch column, new `body-2` style (16px, 1.75 leading), "Last updated", and on translations a notice that the English version governs with a link to it. Email addresses in text become mailto links.
- Terms: advisory-only section 3 (never sends messages, edits Templates, changes WhatsApp Manager/BSP settings, moves money; estimates not advice), Paddle reseller/Merchant of Record clause (Paddle's suggested wording), Acceptable Use and Refund Policy incorporated, liability cap 12 months fees or USD 100, governing law `{GOVERNING_LAW}` / `{VENUE}`, English governs. Named "Terms and Conditions" (not "of Service": the glossary keeps the capitalized Category name "Service" untranslated, so the check would force it into every locale).
- Privacy: account data, encrypted Meta tokens, message metadata, no message content, Template data, billing via Paddle, analytics only with consent; retention from design (raw 30d, dedupe 7d, billing state 35d, logs 14d, history kept); AI section (LLM gets Template text only); GDPR/LGPD rights; SCC transfers.
- Refund: `{REFUND_DAYS}` (14) day money-back on new subscriptions and annual renewals, renewals/downgrades, exceptions, abuse, request via Paddle receipt / paddle.net / email, chargebacks.
- Cookies: consent first (banner = ticket 15), table of necessary (consent, Clerk *(Superseded, see the note under Comments.)*, Paddle) and analytics cookies (GA4 `_ga`, `_ga_<id>`, PostHog `ph_<key>_posthog`, Clarity `_clck`, `_clsk`, `MUID`).
- DPA: Art. 28 terms + Annex 1 (processing, retention) + Annex 2 (TOMs). AUP: Meta policies, no spam, no disguising Marketing as Utility, no probing, no trial abuse.
- Subprocessors table *(Superseded, see the note under Comments.)*: AWS, Amazon SES, Cloudflare, Clerk, Paddle, `{LLM_PROVIDER}`, Sentry, Google Analytics, PostHog, Microsoft Clarity (rows in `src/lib/legal-tables.ts`, texts in the catalog).
- About (story, 4 principles, company, CTA) and Contact (3 mailto cards with translated subject: sales, support, privacy/legal; Paddle note; company details). No form.

Placeholders: one file, `landing/src/lib/legal-config.ts` (`COMPANY_NAME`, `COMPANY_ADDRESS`, `CONTACT_EMAIL`, `PRIVACY_EMAIL`, `GOVERNING_LAW`, `VENUE`, `EU_REPRESENTATIVE`, `AWS_REGION`, `LLM_PROVIDER`, `LLM_PROVIDER_LOCATION`, `POSTHOG_REGION`, `REFUND_DAYS`, `LEGAL_LAST_UPDATED`). They are ICU arguments, so translations carry no names; unfilled ones show as `{NAME}` on the page. Unit test fails if a catalog uses an argument the config lacks.

Review: `frontend/landing/LEGAL_REVIEW.md` (internal, not rendered): placeholders to fill, business terms the founder must confirm (refund window and rules, notice periods, liability cap, breach 48h), lawyer checklist, engineering facts the texts promise.

404: one `404.html` holding all 6 locales; an inline script picks the locale from the URL prefix, else `navigator.languages`, and sets `lang`/`dir`/title; en without JS.

Checks: `make fe-lint` (i18n app + landing + legal), `make fe-test` (landing 19), `make fe-e2e` (landing 95: each page per locale renders with lang, title, canonical, Last updated, English-governs notice; footer links all 200 per locale; 390px tables; subprocessor/cookie tables; switcher keeps page; localized 404 per locale; app 16) all green.

Open / for later tickets:
- **Lawyer review and founder values before Paddle domain approval** (LEGAL_REVIEW.md).
- **Ingest must strip message content** from raw webhook payloads before storage (Privacy promises it); flag for the `ingest` tickets.
- Ticket 15: build the footer "Cookie settings" link the Cookie Policy promises; set the consent storage name to `waba_consent` or update `legal-tables.ts`.
- App links to Terms/Privacy (sign-up consent line, settings footer) belong to ticket 07/10; use `<site>/<locale>/terms/` etc.
- Placeholder values (law, region) are inserted as written in every locale; choose values that read in all languages or localize them later.
- Translations by agents; native legal review per locale before launch. Footer label casing differs from in-text document names in some locales (pt-BR).
