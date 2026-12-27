# Auth runbook (own auth, ADR-0009)

Email code login, Google, Two-Step Verification (TOTP), own access tokens, rotating refresh cookies. Code: `backend/features/auth` (Lambda), `backend/shared/modules/auth` (`infra-auth`, verifier used by every feature), `frontend/shared/auth` (client). Ticket 43 Comments has the design.

## How it works (short)

1. App -> `POST /auth/request-code {email, locale}` -> 6-digit code by email (SES), 10 min, 5 tries, plus cookie `saas_template_login` (Login Attempt, `Path=/auth/verify-code`, 10 min). Same answer for new and known emails.
2. App -> `POST /auth/verify-code {email, code}` (with `saas_template_login`) -> first time: user (UUID) + Login Identity (`email`, address) created. Answer: access token (EdDSA JWT, 15 min, kept in memory) + cookie `saas_template_refresh` (HttpOnly, Secure, SameSite, `Path=/auth`, 30 days, max 90 days per session) + cookie `saas_template_device` (Known Device, `Path=/auth/request-code`, 1 year). See "Email code limits".
3. App -> `POST /auth/refresh` before the token expires (and once after a 401). Each refresh rotates the cookie; an old cookie used again revokes that session, except in the grace window below.
4. `POST /auth/logout` (this device), `POST /auth/logout-all` (all devices). Access tokens already issued stay valid until they expire (<= 15 min).
5. User with Two-Step Verification on: step 2 does not give a session yet, see "Two-Step Verification (TOTP)".

All `/auth/*` calls need header `X-Requested-With` and an `Origin` from `AUTH_ALLOWED_ORIGINS` (CSRF). The edge Worker rate limits `/auth/` per IP; the Lambda also limits codes and code entries (next section). The Lambda's client IP is the `X-Edge-Client-Ip` header only (the edge sets it from `CF-Connecting-IP` and drops a client value; Function URLs accept only the edge's signed calls). `X-Forwarded-For` is ignored. Without the edge (local servers) every caller shares one `unknown` bucket.

## Email code limits

Goal: a stranger who knows an email must not be able to lock the real user out, and must not be able to guess a code in reasonable time. Code: `features/auth/src/domain/usecases/request_code.rs`, `verify_code.rs`.

- **Login Attempt** (`saas_template_login`): each `request-code` makes a random token for the browser (HttpOnly cookie) and stores the code under (email, SHA-256 of the token). `verify-code` only looks at the code of the browser's own attempt. No or another cookie = 401 `code_expired`, nothing counted. So nobody else can enter guesses against the user's code or burn its 5 tries; a stranger who asks for a code for the same email gets their own, separate code. A new request in the same browser replaces the older code (as before).
- **Known Device** (`saas_template_device`): after a passed code the browser gets a signed token for that email (`<random id>.<HMAC(auth_code_key, email, id)>`, no table). It only changes which request budget applies; it grants no access. Rotating `auth_code_key` makes all of them unknown again (harmless: users fall back to the shared budget once).
- Budgets per `request-code`:
  - per IP: 20 / hour;
  - Known Device of this email: 10 / hour per device (the per-email budgets below do not apply);
  - every other browser shares the per-email budget: 5 / hour and 10 / UTC day.
- Code entries: 5 per code (then 429 `too_many_attempts`, ask for a new code), 30 per IP per 10 min.

What a stranger can still do: flood one email from new browsers until the shared budget is used up (max 10 code emails a day to that inbox). The real user is then blocked only on a browser that never signed in with that email (first sign-in, cleared cookies, new device) until the next UTC day; their usual browser and Google sign-in keep working.

Brute force bound: only the stranger's own codes can be guessed, max 10 codes x 5 tries = 50 guesses per email per day, from any number of IPs. With 10^6 codes that is about 0.15% per month, about 1.8% per year of non-stop attack, while the victim gets 10 unasked code emails every day. Before this change it was about 1.8% per month.

Trade-offs considered:
- Longer codes (8 digits) would cut the odds 100x, but every user types or pastes a longer code on every sign-in. Not worth it while the numbers above hold. Change only if the per-email budgets must go up.
- Fewer tries per code (3) would cut the odds by 40%, but typos then cost a new email more often. Tries now only matter for the attacker's own codes, so 5 stays.
- A daily lock of the email after many wrong entries would let any stranger lock the user out on purpose (the old problem), so there is none.
- A CAPTCHA (Turnstile) on `request-code` would make flooding costly; not added yet (needs a frontend widget in all locales). Add it if the logs show flooding.

Tuning: the constants `PER_EMAIL`, `PER_EMAIL_DAY`, `PER_DEVICE`, `PER_IP` and `MAX_ATTEMPTS` (`domain/entities/login_code.rs`). Keep `PER_EMAIL_DAY.max * MAX_ATTEMPTS` small; that product is the guess budget.

## Refresh races (grace window)

Two tabs, or a tab and a retry after a lost response, can send the same refresh cookie at nearly the same time. The first rotates it; without a grace the second would look like reuse and sign the user out everywhere.

- Server (`features/auth/src/domain/usecases/sessions.rs`): a used refresh token still gets an **access token only** (no new cookie, `Cache-Control: no-store`) when all hold: it was used less than `REFRESH_GRACE_SECS` = 30 s ago, at most `REFRESH_GRACE_MAX_USES` = 3 times, and its successor token exists and was **not used yet**. Otherwise it is reuse: the session is revoked and the answer is 401 `session_expired`.
- Why this is safe enough: a thief with a stolen old cookie gets at most 3 access tokens of 15 min inside 30 s, and never a new refresh cookie, so they cannot keep the session. As soon as the real client uses the new cookie, the grace ends and a later replay revokes the session as before. Tokens are stored hashed; the grace counter is a conditional write, so parallel replays cannot pass the limit.
- Client (`frontend/shared/auth/src/tabs.ts`): refreshes are single-flight in a tab and across tabs. Lock: Web Locks (`navigator.locks`), else a localStorage lock (owner + expiry 10 s), else none. The tab that refreshed shares the new session on `BroadcastChannel("saas-template-auth")` with a generation counter in localStorage; a tab that waited for the lock takes the shared session instead of sending its (now old) cookie. The server grace covers what is left (no lock support, lost responses).

## Local dev

- Default: `make fe-dev` / `make fe-dev-admin` use the dev auth mode (no backend login, unsigned dev tokens; `make dev-workspace` etc. accept them).
- Real flow locally: `make dev-auth` (port 8085, fake keys from the Makefile, codes printed in the log because `SES_FROM_ADDRESS` is unset), the APIs with `DEV_AUTH_MODE=jwt make dev-workspace`, and the app built without dev mode: `NEXT_PUBLIC_AUTH_MODE=email make fe-dev`. Admin: `VITE_AUTH_MODE=email make fe-dev-admin`.
- Use `make db` + `DYNAMODB_ENDPOINT=http://localhost:8000` for `dev-auth` if you want users to survive restarts and to use `make make-admin`.

## Env vars and secrets

| Name | Where | Meaning |
|---|---|---|
| `AUTH_ISSUER`, `AUTH_AUDIENCE` | `auth` + every verifier | `iss` / `aud` of access tokens. Same values everywhere. Pulumi `authIssuer` (e.g. `https://api.<domain>`), `authAudience` (default `saas-template`). |
| `auth_signing_key` (secret) | `auth` only | `<kid>:<base64 PKCS#8 DER Ed25519 private key>`. Pulumi `authSigningKey`. |
| `auth_verification_keys` (secret) | every verifier | `<kid>:<base64 32-byte public key>,...`. Pulumi `authVerificationKeys`. |
| `auth_code_key` (secret) | `auth` only | base64 of 32 random bytes, HMAC key for stored codes. Pulumi `authCodeKey`. |
| `AUTH_ALLOWED_ORIGINS` | `auth` | App + admin origins (from Pulumi `corsAllowedOrigins`). |
| `AUTH_COOKIE_SAME_SITE` | `auth` | `Strict` (default, app and API on the same site, e.g. `app.<domain>` + `api.<domain>`). Before a custom domain the app (`*.pages.dev`) and API (`*.workers.dev`) are different sites: set Pulumi `authCookieSameSite: None` (works in Chrome/Firefox; Safari may block third-party cookies, so get the domain before launch). |
| `SES_FROM_ADDRESS` | `auth` | Verified SES identity, e.g. `SaaS Template <login@<domain>>`. Pulumi `sesFromAddress`. IAM allows `ses:SendEmail` only from this address. |
| `AUTH_OIDC_PROVIDERS`, `AUTH_OIDC_GOOGLE_CLIENT_ID` | `auth` | `google` + the OAuth client id (Pulumi `googleClientId`); unset = no Google. See "Google sign-in". |
| `oidc_google_client_secret` (secret) | `auth` only | Google OAuth client secret. Pulumi `oidcGoogleClientSecret`. |
| `AUTH_PUBLIC_URL` | `auth` | Public API origin (edge), for the OIDC redirect URI. From Pulumi `apiUrl`. |
| `AUTH_MODE` | verifiers | `jwt` (default) or `dev` (refused when `APP_ENV=prod` and on Lambda). Dev tokens count as two-step verified (local only). |
| `auth_verification_keys`, `cipher_master_keys` (secrets) | `auth` | Also needed by `auth` since ticket 46: it checks its own access tokens on the TOTP settings routes and seals TOTP secrets (the shared `infra-cipher` keyring). |
| Frontend | build time | App: `NEXT_PUBLIC_AUTH_MODE` (`email` default, `dev`), `NEXT_PUBLIC_AUTH_API_URL` (else `NEXT_PUBLIC_API_URL`). Admin: `VITE_AUTH_MODE`, `VITE_AUTH_API_URL`. |

## Generate keys (first deploy, per stack)

```sh
make auth-keygen KID=2027a          # prints the three values; KID = any short unique id
cd deployment
pulumi config set --secret authSigningKey       '<kid>:<private>'     -s dev
pulumi config set --secret authVerificationKeys '<kid>:<public>'      -s dev
pulumi config set --secret authCodeKey          '<code key>'          -s dev
pulumi config set authIssuer https://api-dev.<domain>                 -s dev
pulumi config set sesFromAddress 'SaaS Template <login@<domain>>'     -s dev
```

Different keys per stack. Never commit them. The values are also in SSM `/saas-template/<stack>/<name>`.

## Rotate the signing key

1. `make auth-keygen KID=<new>`.
2. Add the new public key in front: `authVerificationKeys = "<new>:<pub>,<old>:<pub>"`, `make deploy`. All verifiers now accept both. (Lambdas read secrets at cold start; a deploy restarts them.)
3. Set `authSigningKey` to the new private key, `make deploy`. New tokens use the new `kid`.
4. After 15 minutes (one access token lifetime) drop the old public key, `make deploy`.

Leaked signing key: do steps 1-3 at once and drop the old public key immediately (everyone gets a 401 once and the app refreshes; refresh cookies are not signed, so sessions survive).

Rotate `authCodeKey`: just replace it; only codes requested in the last 10 minutes stop working, and Known Device cookies become unknown (users fall back to the shared per-email budget until their next code sign-in).

## SES: sandbox -> production

New SES accounts are in the sandbox: mail only to verified addresses, 200/day.

1. Domain identity: Pulumi creates it (Easy DKIM, RSA 2048) for the domain of `sesFromAddress` in the stack with `sesCreateIdentity: true` (dev; identities are per account and region, so prod reuses it). Human step: add the DKIM CNAMEs from `pulumi stack output sesDkimRecords -s dev` at the DNS host (Cloudflare DNS, proxy off), wait for "verified" in the SES console. Add SPF (`include:amazonses.com`) and a DMARC record. Optional custom MAIL FROM. An identity made by hand before: `pulumi import aws:sesv2/emailIdentity:EmailIdentity ses-identity <domain> -s dev`, or set `sesCreateIdentity: false`.
2. While in the sandbox, verify each test recipient address (Identities -> email address) to test sign-in.
3. Account dashboard -> "Request production access": use case "transactional: sign-in codes and alerts for our SaaS", expected volume, bounce/complaint handling (we send only to users who asked for a code). AWS answers within ~1 day.
4. Set `sesFromAddress` to an address on the verified domain, `make deploy`.
5. Test: `make smoke STACK=dev` (`auth` answers 403 to the unsigned-CSRF smoke call), then sign in through the app.

## Google sign-in (OIDC)

"Continue with Google" in the app and the admin portal (ticket 44). Code: `features/auth/src/domain/usecases/oidc_login.rs` (rules), `src/data/oidc.rs` (`openidconnect` crate: discovery + JWKS cached 1 h, PKCE S256, `state`, `nonce`, ID token signature/`iss`/`aud`/`exp`/`iat`/`at_hash`).

Flow: app -> `GET /auth/oidc/google/start?return_to=<app or admin URL>` -> Google -> `GET /auth/oidc/google/callback` -> 302 back to `return_to` with the refresh cookie (the app restores the session on load), or with `?auth_error=oidc_cancelled | oidc_unverified_email | disposable_email | rate_limited | oidc_failed`. `return_to` must be on an origin in `AUTH_ALLOWED_ORIGINS` (else 400 `invalid_return_url`, no redirect). `state` is single use, 10 min, stored hashed (`oidc_pending_login`) and bound to the browser by the cookie `saas_template_oidc` (HttpOnly, SameSite=Lax, `Path=/auth/oidc`).

Linking rules (Login Identity):
1. Login Identity (`google`, `sub`) exists -> that user (also when the Google email changed later).
2. Else a user with the same email (an `email` Login Identity) -> the Google Login Identity is added to that user.
3. Else a new user with two Login Identities: (`google`, `sub`) and (`email`, address). A later email-code sign-in finds the same user.
Only `email_verified: true` is accepted (missing = not verified). The disposable-email blocklist applies. Our user's email never changes on a Google sign-in.

### Create the Google OAuth credentials (once per stack)

Use one Google Cloud project per stack (`saas-template-dev`, `saas-template-prod`), so a dev leak never touches prod.

1. [console.cloud.google.com](https://console.cloud.google.com) -> new project.
2. **Google Auth Platform -> Branding** (OAuth consent screen): app name `SaaS Template`, support email, logo (optional, needs Google review), app home page = landing URL, privacy policy + terms = the landing legal pages, authorized domain = `<domain>` (the domain of the redirect URI and the legal pages; publishing for prod needs our own domain, `*.workers.dev` / `*.pages.dev` are fine for a dev client in "Testing").
3. **Audience**: User type **External**. While "Testing", only listed test users can sign in (max 100); press **Publish app** for production. Only the scopes `openid` and `email` are used (non-sensitive), so no Google verification is needed unless a logo is added.
4. **Data access**: add scopes `openid`, `.../auth/userinfo.email`.
5. **Clients -> Create client** -> type **Web application**, name `saas-template-<stack>`.
   - Authorized JavaScript origins: none needed (the browser never calls Google from JS).
   - Authorized redirect URIs (exact, per stack, = `<apiUrl>/auth/oidc/google/callback`):
     - local: `http://localhost:8085/auth/oidc/google/callback`
     - dev: `https://saas-template-dev-edge.<subdomain>.workers.dev/auth/oidc/google/callback` (or `https://api-dev.<domain>/...`)
     - prod: `https://api.<domain>/auth/oidc/google/callback`
6. Copy the client id and secret, then:

```sh
cd deployment
pulumi config set googleClientId '<id>.apps.googleusercontent.com' -s dev
pulumi config set --secret oidcGoogleClientSecret '<secret>' -s dev
make deploy STACK=dev
```

Pulumi then sets on `auth`: `AUTH_OIDC_PROVIDERS=google`, `AUTH_OIDC_GOOGLE_CLIENT_ID`, `AUTH_PUBLIC_URL=<apiUrl>` (needs `apiUrl` / the edge; the deploy refuses otherwise) and SSM `oidc_google_client_secret`; and on the app/admin builds `NEXT_PUBLIC_AUTH_PROVIDERS=google` / `VITE_AUTH_PROVIDERS=google` (the button appears). Without `googleClientId` nothing changes (email code only).

Check: open the app sign-in page -> "Continue with Google" -> pick an account -> back in the app signed in. `redirect_uri_mismatch` from Google = the redirect URI in step 5 differs from `<apiUrl>/auth/oidc/google/callback` (scheme, host, trailing slash).

Rotate the client secret: Google console -> client -> "Add secret", `pulumi config set --secret oidcGoogleClientSecret ...`, `make deploy`, then disable the old secret in the console.

Local: `AUTH_OIDC_PROVIDERS=google AUTH_OIDC_GOOGLE_CLIENT_ID=<id> OIDC_GOOGLE_CLIENT_SECRET=<secret> make dev-auth`, app with `NEXT_PUBLIC_AUTH_MODE=email NEXT_PUBLIC_AUTH_PROVIDERS=google make fe-dev` (cookies are `Secure`: Chrome accepts them on `localhost`).

More providers later: add the name to `AUTH_OIDC_PROVIDERS` with `AUTH_OIDC_<NAME>_ISSUER`, `AUTH_OIDC_<NAME>_CLIENT_ID`, secret `oidc_<name>_client_secret`; the frontend needs a button for it (`OIDC_PROVIDERS` in `@saas-template/auth`).

## Make someone an admin

```sh
make make-admin EMAIL=ops@<domain>                       # DynamoDB Local (make db)
DYNAMODB_TABLE=saas-template-dev SSM_PREFIX=/saas-template/dev AWS_PROFILE=<p> make make-admin EMAIL=ops@<domain>   # AWS
make make-admin EMAIL=ops@<domain> REMOVE=1              # take it away
make make-admin EMAIL=ops@<domain> RESET_MFA=1           # lost phone and recovery codes
```

The user is created if they never signed in. The role is in the access token from the next refresh (<= 15 min) or sign-in. The admin portal and the admin API paths (`/admin`, `/billing/admin/` on the edge) also sit behind Cloudflare Access (`edge/README.md`).

Every admin API needs a two-step verified session (below). A new admin signs in as usual, then the portal shows "Set up two-step verification" before anything else: scan the QR code, enter a code, save the 10 Recovery Codes. `RESET_MFA=1` removes the TOTP factor (check the person's identity out of band first; it is logged as `two-factor authentication reset by ops`); they enroll again at the next sign-in. AWS: the tool needs the cipher keys, so set `SSM_PREFIX`.

## Two-Step Verification (TOTP)

Ticket 46. Generic (template); required only for the admin portal (`infra-auth` `AdminUser` and therefore the `admin` Lambda and the `billing` admin routes). Code: `features/auth/src/domain/usecases/mfa.rs` (rules), `src/data/totp.rs` (`totp-rs`), client `@saas-template/auth` (`verifyMfa`, `totp*`, `MfaCodeForm`, `TotpQrCode`), admin `src/components/two-factor.tsx`, `src/pages/security-page.tsx`.

- TOTP: RFC 6238, SHA-1, 6 digits, 30 s steps, current step +-1. A code's step must be newer than the last accepted one (no replay). Secret: 20 random bytes, sealed with `infra-cipher` (AAD = user id + `totp_secret`), never logged, returned only by `enroll`. QR drawn in the browser from the `otpauth://` URI (issuer `SaaS Template`, label = email), the secret never goes to a third party.
- Recovery Codes: 10, `xxxxx-xxxxx`, each works once, stored as HMAC-SHA-256 (`auth_code_key`, bound to the user id). Shown once at enrollment or regeneration.
- Sign-in: after the email code (`verify-code` answers `200 {"mfa_required":true,"expires_in":300}`) or Google (302 to `return_to?auth_mfa=required`) the browser gets cookie `saas_template_mfa` (HttpOnly, Secure, SameSite as the refresh cookie, `Path=/auth/mfa`, 5 min; stored as SHA-256). `POST /auth/mfa/verify {code}` (TOTP or Recovery Code) -> session. Limits: 5 entries per challenge (then 429 `too_many_attempts`, sign in again), 10 code checks per user and 30 per IP per 10 min (429 `rate_limited`), on top of the email-code limits. Errors: 401 `invalid_code`, 401 `mfa_expired`.
- Tokens: claim `amr` (`["email"]`, `["google"]`, plus `"otp"` after step 2), `mfa_enrolled`, `sid`. The session family stores `amr`; refresh keeps it (and drops `otp` once TOTP is turned off). Turning TOTP on upgrades the current session and ends every other session of the user.
- Settings (bearer access token, CSRF header): `GET /auth/mfa/totp` -> `{enabled, recovery_codes_left}`; `POST /auth/mfa/totp/enroll` -> `{otpauth_uri, manual_key, expires_in: 900}` (409 `mfa_already_enabled`); `POST /auth/mfa/totp/confirm {code}` -> `{recovery_codes}` (422 `invalid_code`, 409 `mfa_enrollment_expired`); `POST /auth/mfa/recovery-codes {code}` -> new `{recovery_codes}`; `POST /auth/mfa/totp/disable {code}` -> 204 (409 `mfa_not_enabled`). Regenerate and disable need a fresh TOTP or Recovery Code.
- Admin guard: role `admin` and `amr` has `otp`, else 403 `mfa_enrollment_required` (no TOTP yet: the portal shows enrollment) or `mfa_required` (TOTP on, session without it: sign in again).
- Dev mode: `AUTH_MODE=dev` APIs treat dev tokens as two-step verified, and `make fe-dev-admin` has no TOTP step (local only; refused in prod and on Lambda). The real flow runs with `make dev-auth` + `VITE_AUTH_MODE=email`.
- Data: `auth_totp` (per user: sealed secret, enabled, last step, hashed Recovery Codes; an unconfirmed enrollment expires), `mfa_challenge` (TTL 5 min).

Test it locally: `PORT=18085 make dev-auth`, sign in with the code from the log, `POST /auth/mfa/totp/enroll` with the access token, then compute codes from `manual_key` with any TOTP tool (e.g. `oathtool --totp -b <manual_key>`).

## Troubleshooting

- `csrf_rejected`: the origin is not in `corsAllowedOrigins`, or a client did not send `X-Requested-With`.
- 401 `code_expired` with a fresh, correct code: the code was opened in another browser or app than the one that asked for it (codes are bound to the browser, "Email code limits"), or the `saas_template_login` cookie was blocked (check `AUTH_COOKIE_SAME_SITE`, same as for `session_expired`).
- 401 `session_expired` right after sign-in in production: cookie blocked. Check `AUTH_COOKIE_SAME_SITE` vs. app/API sites (see table).
- `email_unavailable` (503): SES refused (sandbox recipient not verified, wrong From identity, throttling). Logs: `aws logs tail /aws/lambda/saas-template-<stack>-auth`.
- Login codes and tokens are never logged. TOTP secrets and Recovery Codes neither.
- `mfa_enrollment_required` / `mfa_required` (403) from admin APIs: the session has no second factor, see "Two-Step Verification (TOTP)". `invalid_code` right after a correct-looking code: the code was already used in this 30 s step (replay protection) or the phone clock is off by more than 30 s.
- Google: `auth_error=oidc_failed` after the callback -> logs `OIDC sign-in rejected` (bad/expired state, nonce, aud, signature: usually a stale tab or a replayed link) or `OIDC sign-in failed` (Google unreachable, storage). 404 `unknown_provider` on start = `googleClientId` not set for the stack.
