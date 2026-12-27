# Own authentication instead of a hosted auth vendor

We build auth ourselves in Rust as a template module: passwordless email code (via SES) verified before the account exists, Google via OIDC, our own signed access token plus a rotating, revocable refresh cookie, and internal user ids with a Login Identity mapping so providers can be added or removed without touching user data. Hosted vendors (Clerk, initially chosen) lock in the frontend components and user ids; self-hostable OSS (Keycloak, Zitadel, Authentik, Ory Kratos, SuperTokens) needs an always-on server, which breaks the $0 fixed-cost rule. The cost is owning the security work (rate limits, code brute-force protection, redirect checks, CSRF), so only well-tested crates are used and ticket 42 includes a security review.

## Considered Options

- Clerk: fastest, but hosted and frontend lock-in (replaced; ticket 07 shipped it first).
- AWS Cognito: free tier, weak UI, AWS lock-in.
- Better Auth / Auth.js: need a Node server; our frontends are static.

## Addendum: Two-Step Verification (ticket 46)

The second factor is TOTP (RFC 6238, `totp-rs`) with one-time Recovery Codes, built into the same `auth` Lambda. Chosen over WebAuthn/passkeys for now: works with any authenticator app, no browser API or attestation handling, small surface to test. Passkeys can be added later as another second factor. The session records how it was authenticated (`amr`, e.g. `["email","otp"]`) and every refresh keeps it, so verifiers decide from the token alone; the admin guard in `infra-auth` requires `otp`. Required only for the admin portal; customers may turn it on later (the client in `@saas-template/auth` is shared).
