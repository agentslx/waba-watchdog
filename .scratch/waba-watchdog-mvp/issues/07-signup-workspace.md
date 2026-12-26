# 07 — Sign-up with verified email creates a Workspace

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A new user signs up in the app with an email code verified before the account exists (or Google when enabled), and on first login gets a Workspace with themselves as owner Member. They can set timezone, Workspace Currency and UI language.

**Blocked by:** 02, 06

**Status:** done

- [x] `auth` module: TokenVerifier trait, Clerk impl (JWKS), test impl
- [x] Clerk configured: email verification required before account creation; Google login available via config toggle (human steps: `docs/runbooks/clerk-setup.md`)
- [x] Disposable-email domain blocklist rejects sign-up with a clear translated message
- [x] `workspace` Lambda: first authenticated call creates Workspace + owner Member idempotently; GET/PATCH settings (timezone default UTC, currency, language)
- [x] Shared user entity in shared entities
- [x] App: sign-up, sign-in, onboarding settings step, all 6 locales
- [x] Seam-1 tests for first-login provisioning (twice → one Workspace) and settings

## Comments

**Done (agent).** Built: `infra-auth` (`backend/shared/modules/auth`), `shared_entities::User`, feature `workspace` (port 8082), app sign-in / sign-up / onboarding / Workspace settings, runbook `docs/runbooks/clerk-setup.md`.

### Auth extractor (backend)

- Port: `TokenVerifier::verify(&str) -> Result<User, AuthError>`. Impls (features): `clerk` (`ClerkVerifier`: RS256 only, key by `kid` from `<CLERK_ISSUER>/.well-known/jwks.json`, cached 1 h, refetch on unknown `kid` at most every 30 s, stale keys kept if refetch fails; checks signature, `exp`/`nbf` with 5 s skew, `iss`, `azp` in `CLERK_AUTHORIZED_PARTIES`, rejects `sts=pending`), `dev` (`DevTokenVerifier`), `testing` (`FakeTokenVerifier::new().with(token, user)`).
- Usage: state holds `verifier: SharedVerifier` + `impl FromRef<AppState> for SharedVerifier`; handlers take `AuthUser(user)` or `AdminUser(user)`. Missing/invalid bearer -> 401 `{"code":"unauthorized"}` (+ `WWW-Authenticate: Bearer`), JWKS unreachable -> 503 `auth_unavailable`, non-admin on `AdminUser` -> 403 `forbidden`. Snippet in `backend/CLAUDE.md` "Auth".
- `User { id: UserId, email (trimmed, lowercased), email_verified, roles }`; `is_admin()` = role `admin`. Claims come from the custom session token (`email`, `email_verified`, `role` from `public_metadata.role`); without the customization every call is 401.
- `infra_auth::from_env()` picks the impl from `AUTH_MODE`.

### Workspace API contract (`workspace` Lambda)

All bodies JSON; errors `{"code": "<code>"}`.

| Route | Auth | Body | OK | Errors |
|---|---|---|---|---|
| `GET /workspace` | user | - | 200 Account | 401, 403 `disposable_email` / `email_not_verified` |
| `PATCH /workspace` | owner | `{timezone?, currency?, onboarding_completed?}` | 200 Account | 400 `invalid_body` (unknown field, wrong type), 422 `invalid_timezone` / `invalid_currency`, 403 `forbidden` |
| `PATCH /workspace/me` | user | `{language}` | 200 Account | 400, 422 `invalid_language` |
| `POST /workspace/email-check` | public | `{email}` | 200 `{"allowed":true}` | 403 `disposable_email`, 422 `invalid_email` |

Account = `{"user":{"id","email","language":null|"<locale>","is_admin"},"member":{"role":"owner"},"workspace":{"id":"ws_…","timezone","currency","onboarding_completed","created_at"}}`.

- Every authenticated route provisions first (one transaction `put_if_absent` of `user_profile` + `workspace` + `member`; the profile is the per-user lock, so concurrent first calls give one Workspace). Unverified email -> no Workspace.
- Timezone: IANA name (chrono-tz; links like `Asia/Saigon` accepted). Currency: ISO 4217 (iso_currency), uppercased, no X-codes except XAF/XCD/XOF/XPF. Language: exactly one of `en es-419 pt-BR id zh-CN vi`. One bad field rejects the whole PATCH.
- Workspace Currency default `USD` with `currency_source=default`; sending `currency` sets `user`. Ticket that connects the first WABA: replace the currency with the WABA's Meta currency only while `currency_source=default` (the app sends `currency` only when the user changed it).
- Tables (data layer only): `user_profile` (user id), `workspace` (workspace id), `member` (workspace id / user id, index `members_by_user`). Member role is a string enum (`owner`); add roles as `MemberRole` variants.
- Disposable list: `backend/features/workspace/assets/disposable_email_domains.txt` from github.com/disposable-email-domains/disposable-email-domains (commit 5eb01f8b), parent domains match too. Refresh by replacing the file.
- Env: `AUTH_MODE`, `CLERK_ISSUER`, `CLERK_AUTHORIZED_PARTIES`, `APP_ENV`, `DYNAMODB_TABLE` (AWS) or `DYNAMODB_ENDPOINT` (Local) else in-memory (refused with `APP_ENV=prod`), `CORS_ALLOWED_ORIGINS` (default `http://localhost:3000`). CORS is handled in the Lambda (tower-http) for now; the edge ticket may move it to the Worker.

### Dev auth mode

- Backend: `make dev-workspace` = `AUTH_MODE=dev`. Token `dev.<base64url(JSON {sub,email,email_verified,role?})>`, unsigned. `from_env` refuses it when `APP_ENV` is `prod`/`production` or `AWS_EXECUTION_ENV` is set (real Lambda).
- App: `NEXT_PUBLIC_AUTH_MODE=dev` (Makefile sets it for `fe-dev`, `fe-build`, `fe-e2e` when `NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY` is empty). Sign-in/up show a "Development sign-in" banner and ask only for an email (+ admin checkbox); identity in `localStorage["waba.devAuth"]`. The build throws with `NEXT_PUBLIC_APP_ENV=production`. No key and no dev flag -> "sign-in not configured" notice.

### App

- `@clerk/react` (client-side; `@clerk/nextjs` auth helpers need middleware, which static export lacks). Prebuilt `<SignIn>` / `<SignUp>` with `routing="hash"`, Clerk localizations (es-419 uses Clerk's `esMX`), appearance from our CSS tokens. Google shows up when enabled in the dashboard.
- Sign-up first calls `POST /workspace/email-check`, so a disposable address is refused (translated `errors.disposable_email`) before it reaches Clerk; the backend checks again on provisioning (blocked screen).
- Routes: `[locale]/(app)/*` behind `WorkspaceGate` (signed out -> `/sign-in`, provisions via `GET /workspace`, onboarding pending -> `/onboarding`, saved language != URL -> switch locale). `[locale]/(auth)/sign-in|sign-up|onboarding`. Language switcher saves the language for signed-in users. Settings page has the same form.
- UI kit additions (`@waba/ui`): `Field`, `Input`, `Select`, `Callout`, `Spinner`, `describedBy`.
- Tests: Vitest (app: config, options, sign-up gating per locale, onboarding form; MSW `msw/node`), Playwright (`e2e/auth.spec.ts`: sign-up + onboarding per locale, blocked disposable, redirects, settings; smoke suite now signs in first). API fake: `frontend/app/test/mock-api.ts`, fixtures `e2e/fixtures.ts`.

### Open / human steps

- Clerk dashboard setup (runbook): verification code at sign-up, session token claims, Google, `role=admin`, keys/env vars, origins. Not tried against a real Clerk instance (no keys here); Clerk-mode build compiles, real sign-up flow untested.
- Workspace time zone is not yet fed into next-intl (`request.ts` still `UTC`) and the dashboard still shows a USD placeholder; wire them when real figures arrive.
- Browsers list some zones under legacy names (Chrome: `Asia/Saigon`); backend accepts both.
- Translations by the agent; native review before launch.
