# 16 — Pulumi dev stack for the backend

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** One command deploys the backend dev stack to AWS: domain Lambdas built with cargo-lambda, IAM Function URLs, the DynamoDB table, SNS topic + DLQs, scheduler rules, SSM parameters, log retention and a $1 budget alarm. A smoke test passes after deploy.

**Blocked by:** 04, 07

**Status:** ready-for-agent

- [ ] deployment/ Pulumi (TypeScript), local file state (git-ignored), passphrase secrets provider, stacks dev/prod
- [ ] Builds each feature crate (arm64) and deploys one Lambda per domain
- [ ] Function URLs with AWS_IAM auth only
- [ ] CloudWatch retention 14 days; AWS Budgets alarm at \$1
- [ ] No resources with fixed monthly cost (no customer-managed KMS, no NAT, no API Gateway)
- [ ] Post-deploy smoke test script
