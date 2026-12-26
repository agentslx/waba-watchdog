# 42 — Launch hardening and checklist

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The product is safe and cheap to launch: free-tier load check, security review, and the human-only checks done.

**Blocked by:** All tickets 01–41, 43, 44

**Status:** ready-for-human

- [ ] Load estimate vs free tiers (Lambda, DynamoDB, SNS, Worker) documented
- [ ] Security review (credentials, webhook auth, tenant isolation, LLM prompt injection)
- [ ] Human checks: Paddle approval + Vietnam payout; accountant on tax threshold; lawyer review of legal pages; Meta business verification; domain purchase
- [ ] Live tests: BSP statuses to second app, pricing_analytics latency
