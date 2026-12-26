# 43 — Own auth: email code login and sessions (replaces Clerk)

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users sign up and sign in to the app and admin portal with a one-time email code (no password, no hosted vendor). The email is verified before the account exists. Sessions use our own short-lived signed access token and a rotating refresh cookie that can be revoked (log out, log out all devices). All Clerk code and docs are removed. Part of the template (ADR-0009).

**Blocked by:** 07, 08

**Status:** ready-for-agent

- [ ] `infra-auth` keeps its `TokenVerifier`/`AuthUser`/`AdminUser` interface; Clerk impl replaced by our own token verifier (key in SSM via infra-secrets, key id + rotation)
- [ ] New auth feature (Lambda): request code → email via SES (localized, all 6 locales) → verify code → create user on first verify → issue access token + refresh cookie (HttpOnly, Secure, SameSite) ; refresh with rotation and reuse detection; logout; logout-all
- [ ] Codes: 6 digits, stored hashed, 10-min expiry, max attempts per code, rate limits per email and per IP, constant-time compare; disposable-email blocklist reused
- [ ] Internal user ids; Login Identity table mapping (method, subject) → user id; existing `workspace` data keyed by our user id (migrate any Clerk-shaped ids in code/tests)
- [ ] Admin role stored on our user, settable by a dev/ops command; admin portal uses the same login
- [ ] CSRF protection for cookie-based refresh; CORS for app/admin origins
- [ ] App and admin: sign-up/sign-in screens with code entry (all locales for app, en/vi for admin); dev auth mode kept for local
- [ ] Remove `@clerk/*` packages, Clerk env vars, `docs/runbooks/clerk-setup.md`; add `docs/runbooks/auth.md` (SES sandbox/production access, key rotation, making an admin)
- [ ] Seam-1 tests: full code flow, expiry, brute-force lockout, refresh rotation + reuse detection, logout-all, disposable email; frontend Vitest/Playwright with MSW
