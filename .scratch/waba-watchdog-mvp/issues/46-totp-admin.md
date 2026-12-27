# 46 — TOTP two-factor authentication (required for the admin portal)

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users can add a second factor to our own login: a TOTP authenticator app (RFC 6238) plus one-time recovery codes. Once enabled, every sign-in (email code or Google) needs a code from the app before a session starts. The admin portal requires it: an operator without TOTP is sent to enrollment first, and every admin API (the `admin` Lambda and the `infra-auth` admin guard, so also `billing` admin routes) refuses tokens without a second factor. Generic, part of the SaaS template (ADR-0009). The customer app does not require it yet.

**Blocked by:** 43, 44

**Status:** done

- [x] RFC 6238 TOTP via `totp-rs` (SHA-1, 6 digits, 30 s, accept ±1 step); a used step is never accepted again for that user (replay)
- [x] Enrollment for a signed-in user: start -> secret (encrypted with `infra-cipher`, AAD bound to user id + field), `otpauth://` URI (issuer "WABA Watchdog", label = email) + manual key; confirm with a valid code -> enabled; 10 recovery codes shown once, stored hashed
- [x] Regenerate recovery codes and disable TOTP need a fresh TOTP or recovery code
- [x] Login step 2: after the email code or Google, a user with TOTP gets a short-lived, single-use, hashed pending-MFA challenge (attempt limit, rate limits like email codes); session only after a valid TOTP / recovery code
- [x] Access token carries `amr` (`["email","otp"]`, `["google","otp"]`); refresh keeps the session's MFA level
- [x] Admin guard: role `admin` AND an MFA session, else 403 `mfa_enrollment_required` / `mfa_required`; dev auth mode (local only) bypasses, documented
- [x] Admin portal (en, vi): forced enrollment page (QR, manual key, confirm, recovery codes copy/download), login step-2 page (TOTP or recovery code), security settings (regenerate codes, disable); client in `frontend/shared/auth` reusable by the app
- [x] Storage only via the tables API, users keyed by internal UUID; secrets never logged or returned after enrollment
- [x] Docs: runbook `docs/runbooks/auth.md` (incl. `make make-admin`), ADR-0009, CONTEXT.md if a domain term appears
- [x] Tests: Seam 1 (auth Lambda: enrollment, step 2, replay, limits, recovery codes, admin guard), Seam 2 (TOTP rules), infra-auth verifier/guard; frontend Vitest + Playwright (MSW) for admin en/vi

## Comments

### 2026-12-27 — done (agent, worktree branch, not merged)

- Backend: `features/auth` `domain/usecases/mfa.rs`, `domain/entities/mfa.rs`, `data/totp.rs`. Tables `auth_totp` (one row per user id: sealed secret, enabled, `last_used_step`, Recovery Code hashes; pending row expires after 15 min) and `mfa_challenge` (key = HMAC of the token, 5 min, 5 attempts). Rate limits per user 10/10 min, per IP 30/10 min. Session family stores `amr`; turning TOTP on upgrades this session and revokes the others; turning it off drops `otp` at next refresh.
- Challenge token: HttpOnly cookie `waba_mfa` (`Path=/auth/mfa`) for email and Google; Google redirect adds `?auth_mfa=required`. No token in URLs.
- Routes: `POST /auth/mfa/verify`; bearer: `GET /auth/mfa/totp`, `POST /auth/mfa/totp/{enroll,confirm,disable}`, `POST /auth/mfa/recovery-codes`.
- Token claims `amr`, `mfa_enrolled`, `sid`. `AdminUser`: 403 `mfa_enrollment_required` / `mfa_required`; dev tokens get `["dev","otp"]`.
- `make make-admin EMAIL=.. RESET_MFA=1` removes a lost factor.
- Frontend: `@waba/auth` client + store step 2 + `MfaCodeForm`, `TotpQrCode` (`uqr`, local), `RecoveryCodeList`; admin `AdminGate` enrollment/step 2, `/security`. App UI not built (needs 6 locales).
- Tests: auth `tests/two_factor.rs` (16), `tests/totp_rules.rs` (5), infra-auth jwt/extractor, admin authorization; Vitest `admin/src/two-factor.test.tsx`, `shared/auth` session tests; Playwright `admin/e2e/two-factor.spec.ts` + smoke updated.
- Local real run (dev-auth :18085): enroll, confirm, refresh -> `["email","otp"]`, sign in again -> `mfa_required`, wrong code 401, TOTP ok, refresh keeps level, replay refused, Recovery Code ok (9 left). No secret in logs.

Human steps before deploy: SSM params `<prefix>/auth_verification_keys` and `<prefix>/cipher_master_keys` for the auth Lambda (deployment now lists them). Existing admins enroll at next admin sign-in.

Open: passkeys/WebAuthn later; app settings UI; QR uses raw black/white (not tokens) for scanning.
