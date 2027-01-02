# 42 — Launch hardening and checklist

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The product is safe and cheap to launch: free-tier load check, security review, and the human-only checks done.

**Blocked by:** All tickets 01–41, 43, 44

**Status:** ready-for-human

- [x] Load estimate vs free tiers (Lambda, DynamoDB, SNS, Worker) documented
- [ ] Security review (credentials, webhook auth, tenant isolation, LLM prompt injection)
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
