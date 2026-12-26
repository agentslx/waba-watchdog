# 43 — Own auth: email code login and sessions (replaces Clerk)

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users sign up and sign in to the app and admin portal with a one-time email code (no password, no hosted vendor). The email is verified before the account exists. Sessions use our own short-lived signed access token and a rotating refresh cookie that can be revoked (log out, log out all devices). All Clerk code and docs are removed. Part of the template (ADR-0009).

**Blocked by:** 07, 08

**Status:** done

- [x] `infra-auth` keeps its `TokenVerifier`/`AuthUser`/`AdminUser` interface; Clerk impl replaced by our own token verifier (key in SSM via infra-secrets, key id + rotation)
- [x] New auth feature (Lambda): request code → email via SES (localized, all 6 locales) → verify code → create user on first verify → issue access token + refresh cookie (HttpOnly, Secure, SameSite) ; refresh with rotation and reuse detection; logout; logout-all
- [x] Codes: 6 digits, stored hashed, 10-min expiry, max attempts per code, rate limits per email and per IP, constant-time compare; disposable-email blocklist reused
- [x] Internal user ids; Login Identity table mapping (method, subject) → user id; existing `workspace` data keyed by our user id (migrate any Clerk-shaped ids in code/tests)
- [x] Admin role stored on our user, settable by a dev/ops command; admin portal uses the same login
- [x] CSRF protection for cookie-based refresh; CORS for app/admin origins
- [x] App and admin: sign-up/sign-in screens with code entry (all locales for app, en/vi for admin); dev auth mode kept for local
- [x] Remove `@clerk/*` packages, Clerk env vars, `docs/runbooks/clerk-setup.md`; add `docs/runbooks/auth.md` (SES sandbox/production access, key rotation, making an admin)
- [x] Seam-1 tests: full code flow, expiry, brute-force lockout, refresh rotation + reuse detection, logout-all, disposable email; frontend Vitest/Playwright with MSW

## Comments

**Done (agent), not deployed.** Runbook: `docs/runbooks/auth.md`. Rules: `backend/CLAUDE.md` / `frontend/CLAUDE.md` "Auth".

**Access token:** JWT, `alg` EdDSA (Ed25519, `jsonwebtoken` 12 with the RustCrypto backend, no custom crypto), header `kid`, 15 min. Claims `iss`, `aud`, `sub` (internal user id, UUID v4, opaque), `email` (lowercased), `email_verified` (true), `role` (array, `["admin"]` or `[]`), `iat`, `exp`. Signed only by `auth` (`infra_auth::jwt::AccessTokenSigner`, secret `auth_signing_key` = `<kid>:<base64 PKCS#8 DER>`). Verified by every feature (`infra_auth::jwt::JwtVerifier`, secret `auth_verification_keys` = `<kid>:<base64 32-byte public key>,...`): alg, known kid, signature, iss, aud exact, exp/iat vs the injected clock (5 s leeway). Rotation = several public keys at once (runbook). `make auth-keygen` prints new keys.

**Endpoints** (`auth` Lambda, port 8085, edge route `/auth/` rate limited): all POST, all need `X-Requested-With` (any value) and an `Origin` in `AUTH_ALLOWED_ORIGINS` (else 403 `csrf_rejected`). Error bodies `{"code"}`.
- `/auth/request-code {email, locale}` -> 202 `{"status":"code_sent"}` for any valid address (no enumeration). 422 `invalid_email`, 403 `disposable_email` (blocklist moved to `shared_entities::email_policy`, also used by `workspace`), 429 `rate_limited` + `Retry-After` (5/h per email, 20/h per IP), 503 `email_unavailable`.
- `/auth/verify-code {email, code}` -> 200 `{access_token, token_type:"Bearer", expires_in:900, user:{id,email,roles}, new_user}` + cookie. 401 `invalid_code`, 401 `code_expired` (expired, used, replaced, none), 429 `too_many_attempts` (5 entries per code; each entry is a compare-and-swap, so parallel guesses cannot exceed 5), 429 `rate_limited` (30/10 min per IP).
- `/auth/refresh` -> 200 same body (`new_user:false`), rotated cookie; roles/email re-read from the user record. 401 `session_expired` (+ cookie cleared).
- `/auth/logout` -> 204 (also without a session). `/auth/logout-all` -> 204, 401 `session_expired`.

**Codes:** 6 digits from `rand::random_range` (OS-seeded CSPRNG), stored as HMAC-SHA-256(`auth_code_key`, email \0 code), compared with `Mac::verify_slice` (constant time), 10 min, one pending code per email (new request replaces it), single use. Rate limits: DynamoDB atomic counters in fixed windows with TTL (`auth_rate_counter`). Email: `login-code-subject` / `login-code-body` in all 6 `.ftl` files, sent via `infra-notifier` SES (`SES_FROM_ADDRESS`; unset locally = code in the log, refused on Lambda/prod).

**Cookie:** `waba_refresh=<32 random bytes base64url>; Path=/auth; Max-Age=<= 30 d; HttpOnly; Secure; SameSite=Strict` (`AUTH_COOKIE_SAME_SITE`, Pulumi `authCookieSameSite`; dev stack `None` because `*.pages.dev` and `*.workers.dev` are different sites). Stored as SHA-256. Session family: 90 days max; every refresh marks the token used and issues a new one; a used token presented again revokes the family (reuse detection). logout-all revokes every family of the user. Access tokens already issued live until expiry (<= 15 min).

**Data** (`features/auth/src/data/datasources/db_datasource.rs`): `auth_user` (id, email, roles), `login_identity` (subject/method -> user id; email: method `email`, subject = normalized address), `login_code`, `session_family` (under user), `refresh_token`, `auth_rate_counter`.

**How features get the user:** unchanged: `AuthUser(user)` / `AdminUser(user)` extractors with a `SharedVerifier` from `infra_auth::from_env().await` (now async; features `jwt`, `dev`). `AUTH_MODE=jwt` (default) needs `AUTH_ISSUER`, `AUTH_AUDIENCE` and secret `auth_verification_keys` (deployment: `secrets: ["auth_verification_keys"]`; done for `workspace`; billing/admin need the same when they are added to `domains.ts`). `AUTH_MODE=dev` kept (local, `make dev-*`; `DEV_AUTH_MODE=jwt` to verify real tokens). Edge header `X-Client-Authorization` still read first. Admin search: a query without `@` is tried as an exact id first (no `user_` prefix assumed); test ids are UUIDs now.

**Admin role:** on `auth_user.roles`; `make make-admin EMAIL=... [REMOVE=1]` (DynamoDB Local, or `DYNAMODB_TABLE=` for AWS; creates the user if new). In the token from the next refresh.

**Frontend:** `frontend/shared/auth` (`@waba/auth`): client, in-memory session with restore-on-load, single-flight refresh 30 s before expiry, one refresh + retry on 401, Web Lock across tabs; `EmailCodeForm`. App + admin use it (`NEXT_PUBLIC_AUTH_MODE` / `VITE_AUTH_MODE` = `email` default | `dev`; `NEXT_PUBLIC_AUTH_API_URL`, `VITE_AUTH_API_URL`). Settings: "Sign out of all devices". Clerk packages, env vars, legal subprocessor entry removed; legal cookie table lists `waba_refresh`.

**Deployment/edge:** `auth` domain in `deployment/src/domains.ts` (`sendsEmail` -> `ses:SendEmail` with `ses:FromAddress` condition + `SES_FROM_ADDRESS`; secrets `auth_signing_key`, `auth_code_key`; smoke `POST /auth/refresh` -> 403). Config keys: removed `clerkIssuer`, `clerkAuthorizedParties`; added `authIssuer`, `authAudience`, `authCookieSameSite`, `sesFromAddress`, secrets `authSigningKey`, `authVerificationKeys`, `authCodeKey`. Edge: `/auth/` route in `edge/wrangler.jsonc`, CORS allows `X-Requested-With`, test that `Set-Cookie`/`Cookie`/`Origin` pass.

Tests: `features/auth/tests/{code_flow,sessions,guards}.rs` (30, fake clock), `shared/modules/auth/tests/jwt.rs` (10: bad signature, tampered, `alg:none`, expired, future iat, wrong aud/iss, rotation, key parsing); frontend Vitest + Playwright (MSW) code flow in 6 locales and admin en/vi.

Human steps: SES domain identity + DKIM/SPF/DMARC, production access request; `make auth-keygen` per stack and `pulumi config set --secret ...`; `authIssuer`, `sesFromAddress`; `make make-admin EMAIL=<you>` against the stack table; app build env `NEXT_PUBLIC_AUTH_API_URL`/`NEXT_PUBLIC_API_URL` = edge host.

Open:
- Before a custom domain, app and API are cross-site: `SameSite=None` cookies can be blocked by Safari/ITP. Get the domain (same site) before launch, then `authCookieSameSite: Strict`.
- Strict reuse detection: two truly parallel refreshes with the same cookie (no Web Locks) -> one 401 (no revocation). A short grace window could be added if it shows up.
- Per-email rate limit lets someone delay another person's code requests for up to an hour (accepted; edge limiter + per-IP limits).
- `workspace` CorsLayer / `CORS_ALLOWED_ORIGINS` still there (edge owns CORS; removal left to a cleanup).
- Ticket 44 (Google) adds a Login Identity method `google`; the user/identity tables are ready for it.
