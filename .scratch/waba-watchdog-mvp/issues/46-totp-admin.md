# 46 — TOTP two-factor authentication (required for the admin portal)

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users can add a second factor to our own login: a TOTP authenticator app (RFC 6238) plus one-time recovery codes. Once enabled, every sign-in (email code or Google) needs a code from the app before a session starts. The admin portal requires it: an operator without TOTP is sent to enrollment first, and every admin API (the `admin` Lambda and the `infra-auth` admin guard, so also `billing` admin routes) refuses tokens without a second factor. Generic, part of the SaaS template (ADR-0009). The customer app does not require it yet.

**Blocked by:** 43, 44

**Status:** ready-for-agent

- [ ] RFC 6238 TOTP via `totp-rs` (SHA-1, 6 digits, 30 s, accept ±1 step); a used step is never accepted again for that user (replay)
- [ ] Enrollment for a signed-in user: start -> secret (encrypted with `infra-cipher`, AAD bound to user id + field), `otpauth://` URI (issuer "WABA Watchdog", label = email) + manual key; confirm with a valid code -> enabled; 10 recovery codes shown once, stored hashed
- [ ] Regenerate recovery codes and disable TOTP need a fresh TOTP or recovery code
- [ ] Login step 2: after the email code or Google, a user with TOTP gets a short-lived, single-use, hashed pending-MFA challenge (attempt limit, rate limits like email codes); session only after a valid TOTP / recovery code
- [ ] Access token carries `amr` (`["email","otp"]`, `["google","otp"]`); refresh keeps the session's MFA level
- [ ] Admin guard: role `admin` AND an MFA session, else 403 `mfa_enrollment_required` / `mfa_required`; dev auth mode (local only) bypasses, documented
- [ ] Admin portal (en, vi): forced enrollment page (QR, manual key, confirm, recovery codes copy/download), login step-2 page (TOTP or recovery code), security settings (regenerate codes, disable); client in `frontend/shared/auth` reusable by the app
- [ ] Storage only via the tables API, users keyed by internal UUID; secrets never logged or returned after enrollment
- [ ] Docs: runbook `docs/runbooks/auth.md` (incl. `make make-admin`), ADR-0009, CONTEXT.md if a domain term appears
- [ ] Tests: Seam 1 (auth Lambda: enrollment, step 2, replay, limits, recovery codes, admin guard), Seam 2 (TOTP rules), infra-auth verifier/guard; frontend Vitest + Playwright (MSW) for admin en/vi

## Comments
