# 18 — Frontend hosting, admin protection, Sentry and prod stack

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** App, admin and landing are deployed to Cloudflare Pages and talk to the backend through the Worker; the admin portal sits behind Cloudflare Access; frontend and backend errors reach Sentry; a prod stack exists next to dev.

**Blocked by:** 17, 08, 14

**Status:** ready-for-agent

- [ ] Pulumi manages Pages projects, Access policy for admin, Worker routes
- [ ] Sentry wired in app, admin, landing and Lambdas
- [ ] prod stack deploys with the same command
- [ ] Runs on free subdomains until a domain is bought
