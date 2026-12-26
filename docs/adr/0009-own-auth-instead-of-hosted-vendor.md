# Own authentication instead of a hosted auth vendor

We build auth ourselves in Rust as a template module: passwordless email code (via SES) verified before the account exists, Google via OIDC, our own signed access token plus a rotating, revocable refresh cookie, and internal user ids with a Login Identity mapping so providers can be added or removed without touching user data. Hosted vendors (Clerk, initially chosen) lock in the frontend components and user ids; self-hostable OSS (Keycloak, Zitadel, Authentik, Ory Kratos, SuperTokens) needs an always-on server, which breaks the $0 fixed-cost rule. The cost is owning the security work (rate limits, code brute-force protection, redirect checks, CSRF), so only well-tested crates are used and ticket 42 includes a security review.

## Considered Options

- Clerk: fastest, but hosted and frontend lock-in (replaced; ticket 07 shipped it first).
- AWS Cognito: free tier, weak UI, AWS lock-in.
- Better Auth / Auth.js: need a Node server; our frontends are static.
