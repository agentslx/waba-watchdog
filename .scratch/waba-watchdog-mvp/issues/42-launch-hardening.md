# 42 — Launch hardening and checklist

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The product is safe and cheap to launch: free-tier load check, security review, and the human-only checks done.

**Blocked by:** All tickets 01–41, 43, 44

**Status:** ready-for-human

- [x] Load estimate vs free tiers (Lambda, DynamoDB, SNS, Worker) documented
- [x] Security review (credentials, webhook auth, tenant isolation, LLM prompt injection)
- [x] Security review (credentials, webhook auth, tenant isolation, LLM prompt injection)
- [ ] Human checks: Paddle approval + Vietnam payout; accountant on tax threshold; lawyer review of legal pages; Meta business verification; domain purchase
- [ ] Live tests: BSP statuses to second app, pricing_analytics latency

## Comments

**Done (agent), load estimate only.** Document: `docs/launch/load-estimate.md`. It reads the deployed shape from `deployment/src/domains.ts`, `deployment/src/backend.ts`, `edge/wrangler.jsonc`, and the spec Schedules.

Headline numbers (20 Workspaces, 30 WABAs, 20 Templates/WABA, 30 Phone Numbers):
- **Scenario A (Webhook, 50k status events/day):** ~$10.80/month. Does not fit free tier: Lambda requests 3.26M/month (free 1M), SNS 1.53M requests/month (free 1M), DynamoDB on-demand reads/writes have no free request tier (billing mode is `PAY_PER_REQUEST`; free tier is 25 GB storage + 25 provisioned WCU/RCU). ~$9.79 of the bill is DynamoDB.
- **Scenario B (Polling only):** ~$0.86/month. Lambda, SNS, Worker, and Scheduler are free; DynamoDB on-demand (~$0.56), SES (~$0.10), and PITR (≤$0.20) are paid.
- **Marginal cost:** ~$0.008 per 1,000 message status events (~$8 per 1M) in Webhook mode once past free quotas.
- **First paid breakpoints:** DynamoDB on-demand from the first read/write; SES from the first email for new accounts; Lambda requests at ~14k status events/day; SNS at ~32k status events/day; Lambda GB-s at ~300k status events/day; Worker at 100k requests/day.
- **Follow-ups:** the $1 AWS budget alarm will fire before Scenario A spend; `spend` has a 10 s timeout and one `poll-pricing-analytics` run over ~30 polling WABAs is estimated at ~8.5 s, so recheck after live latency tests.

## Comments

Load estimate (2026-12-28): documented at `docs/launch/load-estimate.md`. Headline: Webhook scenario (20 Workspaces, 50k status events/day) ~$10.80/month, past the free tier mainly on DynamoDB on-demand and SNS; polling-only ~$0.86/month; marginal ~$0.008 per 1,000 status events.

Security review (2026-12-28): whole-codebase, no high findings. Verdict: launch may proceed on the security axis. Post-launch hardening backlog:

- W-1 (low): app CSP keeps `script-src 'unsafe-inline'` (Next static export). Acceptable now (token memory-only, no user HTML); consider hash-based entries later.
- W-2 (low): dev log-mailer guard lives only in `config.rs`; add a belt-and-braces `infra_env::deployed()` check inside `DevLogNotifier::send`.
- W-3 (low): webhook handshake returns 404 (unknown connection) vs 403 (bad verify token); optionally answer 404 for both.
- S-1 (info): `/webhooks/meta/*` is unthrottled at the edge; a generous per-IP limit would bound Lambda spend under garbage traffic.
- S-3 (info): `ACCESS_DISABLED` local-dev flag could be renamed `ACCESS_UNSAFE_DISABLED` for visibility.

Checked clean: cipher AAD binding on every secret place (incl. cross-feature token reads), JWT EdDSA pinning, dev auth refused in prod at both layers, admin double-layer (Cloudflare Access + backend AdminUser/TOTP), Meta/Paddle/Action-Webhook HMAC + replay windows, SSRF-safe public client, tenant isolation on every user route (workspace from token, never request), LLM prompts treat all user content as data with re-validated output, bounded CSV/body inputs at the edge and in Lambdas.
