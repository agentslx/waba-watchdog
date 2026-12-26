# 44 — Google login (OIDC)

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users can sign in with Google. A Google account with a verified email links to the existing user with that email (as a new Login Identity) or creates one. More OIDC providers can be added by config later. Part of the template.

**Blocked by:** 43

**Status:** done

- [x] OIDC authorization code flow with PKCE, state and nonce checks (well-tested crate, e.g. `openidconnect`)
- [x] Only verified Google emails accepted; linking rules documented; disposable-email blocklist applied
- [x] Provider list in config (client id/secret in SSM); "Continue with Google" button in app and admin
- [x] Redirect URL allow-list; errors shown translated
- [x] Runbook section: creating Google OAuth credentials
- [x] Seam-1 tests with a fake OIDC provider (valid, bad state, bad nonce, unverified email, linking)

## Comments

**Done (agent), not deployed.** Runbook: `docs/runbooks/auth.md` "Google sign-in (OIDC)". Rules: `backend/CLAUDE.md` / `frontend/CLAUDE.md` "Auth".

**Backend** (`features/auth`): `openidconnect` 4.1 (no bundled HTTP client; our reqwest, rustls, redirects off, 10 s timeout). `data/oidc.rs`: discovery + JWKS cached 1 h per provider (dropped on a signature failure, so a rotated Google key is picked up), PKCE S256, `state` + `nonce` from the crate's CSPRNG, scopes `openid email`, `prompt=select_account`. ID token checked by the crate: signature (JWKS), `iss`, `aud` (our client id, no untrusted extra audiences), `exp` against the injected clock, `nonce`; plus `iat` <= now + 5 min and `at_hash` when present.
- `GET /auth/oidc/{provider}/start?return_to=` -> 302 to Google + cookie `waba_oidc=<state>` (HttpOnly, Secure, SameSite=Lax, `Path=/auth/oidc`, 10 min). `return_to` must be an absolute URL on an `AUTH_ALLOWED_ORIGINS` origin (exact scheme/host/port, then `/`, `?`, `#` or end; no `//`, `\`, whitespace/control chars) else 400 `invalid_return_url` (no redirect). 404 `unknown_provider`. 30 starts / 10 min per IP (then back with `rate_limited`).
- `GET /auth/oidc/{provider}/callback` -> pending login taken (single use, `oidc_pending_login`, key SHA-256 of `state`, TTL 10 min: nonce, PKCE verifier, return URL); cookie must equal `state` (login CSRF); `error=access_denied` -> `oidc_cancelled`; code exchanged with the verifier; `email_verified` must be `true` (missing = no) -> else `oidc_unverified_email`; disposable blocklist -> `disposable_email`; anything else -> `oidc_failed` (warn/error log without tokens). Success: same session as the email code (refresh cookie `waba_refresh`), 302 to `return_to`; the app restores the session via `/auth/refresh` (no token in a URL). Errors: 302 to `return_to?auth_error=<code>` (unknown state: first allowed origin `/`). Both GET routes skip the CSRF header check (top-level navigations).
- Linking (`domain/usecases/oidc_login.rs`): (provider, sub) Login Identity -> that user; else the user with the `email` Login Identity of the verified address -> link (put-if-absent); else new user with two Login Identities (provider/sub + email/address), so a later email code finds the same user. Races retried (3 rounds). The user's stored email never changes on a Google sign-in.
- Config: `AUTH_OIDC_PROVIDERS` (`google`), `AUTH_OIDC_<P>_CLIENT_ID`, `AUTH_OIDC_<P>_ISSUER` (google default `https://accounts.google.com`), secret `oidc_<name>_client_secret`, `AUTH_PUBLIC_URL` (redirect URI `<AUTH_PUBLIC_URL>/auth/oidc/<name>/callback`; required on Lambda with providers). `UserRepository::create` now takes several identities; new `link`.

**Frontend:** `@waba/auth`: `oidcStartUrl`, `readOidcError` / `withoutOidcError`, `parseOidcProviders`, `GoogleSignInLink` + `OrDivider` (react), MSW `GET */auth/oidc/google/start` with `googleOutcome`. App sign-in/sign-up and admin sign-in show "Continue with Google" when `NEXT_PUBLIC_AUTH_PROVIDERS` / `VITE_AUTH_PROVIDERS` has `google` (email mode), errors as `errors.oidc_cancelled | oidc_unverified_email | oidc_failed | disposable_email | rate_limited`, then the param is removed from the URL. Strings in 6 app locales + admin en/vi.

**Deployment/edge:** existing `/auth/` edge route covers the GETs (test: 302 + Location + both Set-Cookie pass, no redirect follow). Pulumi: `googleClientId` (config) + `oidcGoogleClientSecret` (secret, optional SSM `oidc_google_client_secret`) -> `AUTH_OIDC_PROVIDERS=google`, `AUTH_OIDC_GOOGLE_CLIENT_ID`, `AUTH_PUBLIC_URL=<apiUrl>`, and app/admin build env `*_AUTH_PROVIDERS=google`; deploy refuses a client id without secret or `apiUrl`. `make fe-e2e` builds with the button on.

Tests: `features/auth/tests/google_login.rs` (18, fake provider = wiremock discovery/JWKS/token + RS256 test key `tests/fixtures/fake_oidc_rsa_key.der`): valid sign-in (PKCE/state/nonce/cookie attrs), wrong/missing state, other browser (login CSRF), replay + 10 min expiry, wrong nonce, wrong aud, wrong iss, expired, bad signature, unverified/missing `email_verified`, disposable, cancelled, linking to email user (+ later email change, + email code after Google), discovery/JWKS fetched once, open-redirect list, error URL keeps query/fragment, unknown provider, provider down. Frontend Vitest (app 6 locales, admin en/vi, helpers) + Playwright (app 6 locales + onboarding for a new Google user, admin en/vi) over MSW. Deploy + edge mocks updated.

Human steps: per stack a Google Cloud project, consent screen (External, scopes openid/email, publish for prod), Web client with redirect URI `<apiUrl>/auth/oidc/google/callback`; `pulumi config set googleClientId ...` and `--secret oidcGoogleClientSecret ...`; `make deploy`.

Open:
- Legal: cookie table (`landing/src/lib/legal-tables.ts`) does not list `waba_oidc` yet, and the privacy policy should name Google as a sign-in provider (we receive email + Google user id). Needs texts in 6 legal locales + lawyer review. -> Done in "docs(legal): Google sign-in and auth cookies" (6 locales, `waba_oidc` row, Google subprocessor row, Privacy 2 paragraph); lawyer review still open in `frontend/landing/LEGAL_REVIEW.md`.
- Same-site note of 43 applies: before a custom domain the refresh cookie needs `authCookieSameSite: None`.
- Linking trusts Google's `email_verified` (true for Gmail and Google Workspace). Other providers added later must be checked for the same guarantee before enabling email linking for them.
