# Legal review (internal, not rendered)

> **STATUS: DRAFT, PENDING LAWYER REVIEW.** Every legal page on the landing site
> (Terms, Privacy, Refund, Cookies, DPA, Acceptable Use, Subprocessors) was drafted
> by an AI agent from the product design, not by a lawyer. Do not rely on it, and do
> not apply for Paddle domain approval, before a qualified lawyer has reviewed the
> points below and the founder has filled the placeholders.

Where things live:
- English source (governing version): `frontend/shared/i18n/messages/legal/en.json`; About/Contact and page chrome: `messages/landing/en.json` (`about`, `contact`, `legalPage`).
- Translations: same folders, `es-419`, `pt-BR`, `id`, `zh-CN`, `vi`. Each translated page says the English version governs and links to it.
- Placeholders and "Last updated": `frontend/landing/src/lib/legal-config.ts` (fill once, used by all locales).
- Subprocessor and cookie rows (names, links): `frontend/landing/src/lib/legal-tables.ts`.

## 1. Founder fills (legal-config.ts)

- [ ] `COMPANY_NAME`: legal seller name (Paddle requires the business or legal name in the Terms).
- [ ] `COMPANY_ADDRESS`
- [ ] `CONTACT_EMAIL`, `PRIVACY_EMAIL` (domain inbox, not a personal address).
- [ ] `GOVERNING_LAW`, `VENUE` (values are inserted into every locale as written; zh-CN/vi read best with a place name, e.g. "Singapore").
- [ ] `EU_REPRESENTATIVE` (GDPR Art. 27) or remove the sentence if not needed.
- [ ] `AWS_REGION`, `POSTHOG_REGION`, `LLM_PROVIDER`, `LLM_PROVIDER_LOCATION` (from the deployment, ticket 16/18 and ADR-0007).
- [ ] `REFUND_DAYS`: **confirm 14** (Paddle expects at least 14 days).
- [ ] Bump `LEGAL_LAST_UPDATED` on every text change.

## 2. Founder confirms (business terms, then lawyer checks wording)

- [ ] Refund Policy: full refund within 14 days of a new subscription or an annual renewal; no refund for started monthly renewals; downgrades not refunded outside the window; refunds move the Workspace to Free and keep data; "confirm within 2 business days"; 5 to 10 business days for the money to arrive.
- [ ] Terms 5: 30 days notice for price changes; trial needs no payment method.
- [ ] Terms 10: pro rata refund if a material paid feature is removed.
- [ ] Terms 12: liability cap = fees paid in the last 12 months, or USD 100.
- [ ] Terms 13/15: 30-day informal resolution before proceedings.
- [ ] Privacy 5: Workspace data deleted within 30 days after deletion; Sentry retention up to 90 days (check the Sentry plan).
- [ ] DPA 5: 30 days notice for new subprocessors; DPA 7: breach notice within 48 hours; DPA 9: one audit per year, 30 days notice.
- [ ] Contact page: response promise ("we read every message and reply by email").

## 3. Lawyer must review

- [ ] **Advisory-only clause** (Terms 3) and the matching liability exclusion (Terms 12, second paragraph): enforceable as written, strong enough for Action Webhook use.
- [ ] **Paddle clauses** (Terms 5, Refund Policy, Privacy billing data) against Paddle's current seller requirements and Buyer Terms; the reseller sentence follows Paddle's suggested wording.
- [ ] Limitation of liability, disclaimer, indemnity: enforceability for B2B customers in the launch markets (Latin America, Brazil, Indonesia, China, Vietnam, EU).
- [ ] Governing law and venue choice; whether arbitration is preferable.
- [ ] Consumer rules: the product is B2B only (Terms 1); check whether EU/UK consumer withdrawal rights or Brazil's CDC still apply to some buyers through Paddle.
- [ ] Privacy Policy: legal bases, controller/processor split, international transfers (SCCs), GDPR, UK GDPR, LGPD, Indonesia UU PDP, Vietnam Decree 13/2023, China PIPL (zh-CN users) notices; children age (16).
- [ ] DPA: Art. 28 GDPR completeness, SCC module choice and fallback law (Ireland), UK Addendum, Annex 1 and 2 accuracy.
- [ ] Cookie Policy: consent wording against ePrivacy/GDPR and Google Consent Mode v2 (ticket 15 builds the banner and the footer "Cookie settings" link that the policy promises).
- [ ] **Cookie Policy section 2 and the cookie table changed after ticket 15** (all 6 locales): choice stored in localStorage `waba_consent` (not a cookie, 12 months), analytics only after consent with ad storage always denied, consent asked separately on the site and in the app (different subdomains), footer "Cookie settings" reopens the preferences, withdrawal deletes our-domain analytics cookies/storage but not Microsoft third-party cookies; new row for Clarity's CLID/ANONCHK/MR/SM. Lifetimes from vendor docs (GA4 `_ga`/`_ga_*` 2 years, PostHog cookie 365 days). **Uncertain:** Microsoft's current Clarity cookie page no longer lists expiries; `_clck` 1 year, `_clsk` 1 day, MUID 1 year and "up to 1 year" for CLID/ANONCHK/MR/SM are from earlier versions of that page, re-check.
- [ ] **Google sign-in added after ticket 44** (all 6 locales): Privacy 2 new paragraph (optional "Continue with Google"; we receive email address, Google's email-verified flag and the Google account ID; no password or other Google data), Subprocessors row "Google LLC (Sign in with Google)", Cookie table row `waba_oidc` (strictly necessary, HttpOnly, 10 minutes, sign-in state and login-CSRF protection; `waba_refresh` session cookie already listed). **Check:** whether Google as identity provider is a subprocessor or an independent controller (the text lists it on the Subprocessors page and says Google follows its own privacy policy); whether account linking by verified email needs its own mention.
- [ ] **Recipient phone numbers no longer stored (hardening wave C)** (all 6 locales): Privacy 2 "Message metadata" now says we do not store recipients' numbers, derive the country before storage and replace the number with a pseudonymous code made with a secret key (used to count per recipient within a Workspace), and remove sender numbers and profile names of incoming messages. DPA Annex 1 categories: "country + pseudonymous recipient code, full numbers not stored" instead of "numbers kept 30 days in raw payloads"; Annex 2 minimization adds the replacement. **Check:** the keyed code is pseudonymous, not anonymous, data under GDPR (we hold the key), so it is still personal data and stays in Annex 1; whether "cannot be turned back into the number without that key" is acceptable wording. **Resolved (wamid):** Meta's message ids (`wamid`) often embed the recipient's number in base64; `ingest` now replaces them with a keyed pseudonym (same key, per Workspace) before storage and publish, so "we do not store recipients' numbers" holds for them too and the texts need no change.
- [ ] Acceptable Use: references to Meta's WhatsApp Business Terms, Business Messaging Policy and Commerce Policy are current.
- [ ] Translations: a native legal reviewer per locale (es-419, pt-BR, id, zh-CN, vi). Agents flagged: Merchant of Record term, controller/processor terms, "handles returns" (vi adds "refunds"), Meta policy names in es-419.

## 4. Engineering facts the texts promise (keep true)

- [ ] **No message content stored**: Privacy 2 says message content in Meta webhooks is removed before storage. Raw payloads (kept 30 days) must be stripped of message text/media in `ingest`, or the text must change.
- [ ] **No end-user phone numbers stored** (Privacy 2 "Message metadata", DPA Annex 1 and 2): `ingest` drops sender numbers (`messages[].from`, `contacts[].wa_id`) and profile names, and replaces `statuses[].recipient_id` by the country and a keyed pseudonymous code (HMAC-SHA256 per Workspace, secret key in SSM; `docs/runbooks/phone-hash-key.md`), and Meta's message ids (`wamid`, `statuses[].id` / `messages[].id`) by a keyed pseudonym under the same key, before the raw payload is stored or any Observation published.
- [ ] Retention: raw payloads 30d, dedupe keys 7d, per-`wamid` billing state 35d, logs 14d (docs/design.md section 5).
- [ ] Meta tokens AES-256-GCM, never returned to the browser, last 4 characters only.
- [ ] LLM provider: only Template text and Category data sent, under no-training terms.
- [ ] Analytics load only after consent (ticket 15); cookie names in `legal-tables.ts` match what the banner and SDKs set (consent choice: localStorage `waba_consent`, `CONSENT_STORAGE_KEY` in `shared/analytics`).
- [ ] Google sign-in: only `openid email` scopes, so we receive only email, `email_verified` and `sub` (Privacy 2); `waba_oidc` lives 10 minutes (`features/auth`).
- [ ] Subprocessor list matches the stack; update it and notify customers 30 days before adding one.
