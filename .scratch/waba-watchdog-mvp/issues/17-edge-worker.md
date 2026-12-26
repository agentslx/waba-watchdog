# 17 — Edge Worker proxy with SigV4 signing

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** All API calls and Meta webhooks go through a Cloudflare Worker that routes paths to the right Lambda Function URL and signs requests with SigV4, keeping the webhook raw body intact so signature checks still pass.

**Blocked by:** 16

**Status:** ready-for-agent

- [ ] edge/ TypeScript Worker; route table per domain
- [ ] SigV4 signing with an IAM user limited to lambda:InvokeFunctionUrl
- [ ] Raw body passthrough verified with a signed Meta fixture end to end
- [ ] CORS for app/admin origins
- [ ] Miniflare tests for routing and signing; deployed by Pulumi
