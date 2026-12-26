# Auth runbook (own auth, ADR-0009)

Email code login, own access tokens, rotating refresh cookies. Code: `backend/features/auth` (Lambda), `backend/shared/modules/auth` (`infra-auth`, verifier used by every feature), `frontend/shared/auth` (client). Ticket 43 Comments has the design.

## How it works (short)

1. App -> `POST /auth/request-code {email, locale}` -> 6-digit code by email (SES), 10 min, 5 tries. Same answer for new and known emails.
2. App -> `POST /auth/verify-code {email, code}` -> first time: user (UUID) + Login Identity (`email`, address) created. Answer: access token (EdDSA JWT, 15 min, kept in memory) + cookie `waba_refresh` (HttpOnly, Secure, SameSite, `Path=/auth`, 30 days, max 90 days per session).
3. App -> `POST /auth/refresh` before the token expires (and once after a 401). Each refresh rotates the cookie; an old cookie used again revokes that session.
4. `POST /auth/logout` (this device), `POST /auth/logout-all` (all devices). Access tokens already issued stay valid until they expire (<= 15 min).

All `/auth/*` calls need header `X-Requested-With` and an `Origin` from `AUTH_ALLOWED_ORIGINS` (CSRF). The edge Worker rate limits `/auth/` per IP; the Lambda also limits codes per email (5/h) and per IP (20/h), and code entries per IP (30/10 min).

## Local dev

- Default: `make fe-dev` / `make fe-dev-admin` use the dev auth mode (no backend login, unsigned dev tokens; `make dev-workspace` etc. accept them).
- Real flow locally: `make dev-auth` (port 8085, fake keys from the Makefile, codes printed in the log because `SES_FROM_ADDRESS` is unset), the APIs with `DEV_AUTH_MODE=jwt make dev-workspace`, and the app built without dev mode: `NEXT_PUBLIC_AUTH_MODE=email make fe-dev`. Admin: `VITE_AUTH_MODE=email make fe-dev-admin`.
- Use `make db` + `DYNAMODB_ENDPOINT=http://localhost:8000` for `dev-auth` if you want users to survive restarts and to use `make make-admin`.

## Env vars and secrets

| Name | Where | Meaning |
|---|---|---|
| `AUTH_ISSUER`, `AUTH_AUDIENCE` | `auth` + every verifier | `iss` / `aud` of access tokens. Same values everywhere. Pulumi `authIssuer` (e.g. `https://api.<domain>`), `authAudience` (default `waba-watchdog`). |
| `auth_signing_key` (secret) | `auth` only | `<kid>:<base64 PKCS#8 DER Ed25519 private key>`. Pulumi `authSigningKey`. |
| `auth_verification_keys` (secret) | every verifier | `<kid>:<base64 32-byte public key>,...`. Pulumi `authVerificationKeys`. |
| `auth_code_key` (secret) | `auth` only | base64 of 32 random bytes, HMAC key for stored codes. Pulumi `authCodeKey`. |
| `AUTH_ALLOWED_ORIGINS` | `auth` | App + admin origins (from Pulumi `corsAllowedOrigins`). |
| `AUTH_COOKIE_SAME_SITE` | `auth` | `Strict` (default, app and API on the same site, e.g. `app.<domain>` + `api.<domain>`). Before a custom domain the app (`*.pages.dev`) and API (`*.workers.dev`) are different sites: set Pulumi `authCookieSameSite: None` (works in Chrome/Firefox; Safari may block third-party cookies, so get the domain before launch). |
| `SES_FROM_ADDRESS` | `auth` | Verified SES identity, e.g. `WABA Watchdog <login@<domain>>`. Pulumi `sesFromAddress`. IAM allows `ses:SendEmail` only from this address. |
| `AUTH_MODE` | verifiers | `jwt` (default) or `dev` (refused when `APP_ENV=prod` and on Lambda). |
| Frontend | build time | App: `NEXT_PUBLIC_AUTH_MODE` (`email` default, `dev`), `NEXT_PUBLIC_AUTH_API_URL` (else `NEXT_PUBLIC_API_URL`). Admin: `VITE_AUTH_MODE`, `VITE_AUTH_API_URL`. |

## Generate keys (first deploy, per stack)

```sh
make auth-keygen KID=2027a          # prints the three values; KID = any short unique id
cd deployment
pulumi config set --secret authSigningKey       '<kid>:<private>'     -s dev
pulumi config set --secret authVerificationKeys '<kid>:<public>'      -s dev
pulumi config set --secret authCodeKey          '<code key>'          -s dev
pulumi config set authIssuer https://api-dev.<domain>                 -s dev
pulumi config set sesFromAddress 'WABA Watchdog <login@<domain>>'     -s dev
```

Different keys per stack. Never commit them. The values are also in SSM `/waba-watchdog/<stack>/<name>`.

## Rotate the signing key

1. `make auth-keygen KID=<new>`.
2. Add the new public key in front: `authVerificationKeys = "<new>:<pub>,<old>:<pub>"`, `make deploy`. All verifiers now accept both. (Lambdas read secrets at cold start; a deploy restarts them.)
3. Set `authSigningKey` to the new private key, `make deploy`. New tokens use the new `kid`.
4. After 15 minutes (one access token lifetime) drop the old public key, `make deploy`.

Leaked signing key: do steps 1-3 at once and drop the old public key immediately (everyone gets a 401 once and the app refreshes; refresh cookies are not signed, so sessions survive).

Rotate `authCodeKey`: just replace it; only codes requested in the last 10 minutes stop working.

## SES: sandbox -> production

New SES accounts are in the sandbox: mail only to verified addresses, 200/day.

1. SES console (region of the stack) -> Identities -> create a **domain** identity for `<domain>`, add the DKIM CNAMEs (Cloudflare DNS), wait for "verified". Add SPF (`include:amazonses.com`) and a DMARC record. Optional custom MAIL FROM.
2. While in the sandbox, verify each test recipient address (Identities -> email address) to test sign-in.
3. Account dashboard -> "Request production access": use case "transactional: sign-in codes and alerts for our SaaS", expected volume, bounce/complaint handling (we send only to users who asked for a code). AWS answers within ~1 day.
4. Set `sesFromAddress` to an address on the verified domain, `make deploy`.
5. Test: `make smoke STACK=dev` (`auth` answers 403 to the unsigned-CSRF smoke call), then sign in through the app.

## Make someone an admin

```sh
make make-admin EMAIL=ops@<domain>                       # DynamoDB Local (make db)
DYNAMODB_TABLE=waba-watchdog-dev AWS_PROFILE=<p> make make-admin EMAIL=ops@<domain>   # AWS
make make-admin EMAIL=ops@<domain> REMOVE=1              # take it away
```

The user is created if they never signed in. The role is in the access token from the next refresh (<= 15 min) or sign-in. The admin portal also sits behind Cloudflare Access.

## Troubleshooting

- `csrf_rejected`: the origin is not in `corsAllowedOrigins`, or a client did not send `X-Requested-With`.
- 401 `session_expired` right after sign-in in production: cookie blocked. Check `AUTH_COOKIE_SAME_SITE` vs. app/API sites (see table).
- `email_unavailable` (503): SES refused (sandbox recipient not verified, wrong From identity, throttling). Logs: `aws logs tail /aws/lambda/waba-watchdog-<stack>-auth`.
- Login codes and tokens are never logged.
