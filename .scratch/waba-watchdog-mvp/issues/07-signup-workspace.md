# 07 — Sign-up with verified email creates a Workspace

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A new user signs up in the app with an email code verified before the account exists (or Google when enabled), and on first login gets a Workspace with themselves as owner Member. They can set timezone, Workspace Currency and UI language.

**Blocked by:** 02, 06

**Status:** ready-for-agent

- [ ] `auth` module: TokenVerifier trait, Clerk impl (JWKS), test impl
- [ ] Clerk configured: email verification required before account creation; Google login available via config toggle
- [ ] Disposable-email domain blocklist rejects sign-up with a clear translated message
- [ ] `workspace` Lambda: first authenticated call creates Workspace + owner Member idempotently; GET/PATCH settings (timezone default UTC, currency, language)
- [ ] Shared user entity in shared entities
- [ ] App: sign-up, sign-in, onboarding settings step, all 6 locales
- [ ] Seam-1 tests for first-login provisioning (twice → one Workspace) and settings
