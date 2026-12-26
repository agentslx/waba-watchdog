# 44 — Google login (OIDC)

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users can sign in with Google. A Google account with a verified email links to the existing user with that email (as a new Login Identity) or creates one. More OIDC providers can be added by config later. Part of the template.

**Blocked by:** 43

**Status:** ready-for-agent

- [ ] OIDC authorization code flow with PKCE, state and nonce checks (well-tested crate, e.g. `openidconnect`)
- [ ] Only verified Google emails accepted; linking rules documented; disposable-email blocklist applied
- [ ] Provider list in config (client id/secret in SSM); "Continue with Google" button in app and admin
- [ ] Redirect URL allow-list; errors shown translated
- [ ] Runbook section: creating Google OAuth credentials
- [ ] Seam-1 tests with a fake OIDC provider (valid, bad state, bad nonce, unverified email, linking)
