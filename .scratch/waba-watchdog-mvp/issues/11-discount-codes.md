# 11 — Discount Codes and founding-member offer

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The operator creates, edits and expires Discount Codes in the admin portal (saved in Paddle). Users redeem codes at checkout. The first 100 annual buyers get the founding-member price (40% off for life).

**Blocked by:** 10, 08

**Status:** ready-for-agent

- [ ] Admin: create/edit/expire codes (percent or amount, Plans, expiry, max uses, regions) via Paddle API; Paddle is source of truth, local copy for display
- [ ] Checkout accepts a code
- [ ] Founding-member offer applied automatically to first 100 annual purchases; counter visible in admin
- [ ] No public listing of codes
- [ ] Seam-1 tests with fake Paddle API
