# Launch load estimate vs free tiers

This is a load and cost estimate for the MVP launch scale. It compares expected usage with the AWS and Cloudflare free tiers, and gives a rough monthly bill at modest scale.

Sources used:

- `deployment/src/domains.ts` (Lambdas, memory, routes, schedules, SNS subscriptions)
- `deployment/src/backend.ts` (table billing mode, TTL, PITR, default 256 MB / 10 s Lambda)
- `edge/wrangler.jsonc` and `edge/src/` (Worker routes, CORS, Access, rate limit, SigV4)
- `.scratch/waba-watchdog-mvp/spec.md` (Schedules and data acquisition)
- AWS public price list for us-east-1, published 2026-12-10 (Lambda, DynamoDB) and 2026-12-15 (SNS); AWS and Cloudflare public pricing pages

All amounts are USD. Numbers are engineering estimates, not measured values. Update this file after the first live deployment and load test.

## Short answer

| Question | Scenario A: Webhook | Scenario B: Polling only |
|---|---|---|
| Fits free tier? | **No, not fully.** Lambda requests, SNS requests, and all DynamoDB on-demand reads/writes are paid. | **Almost.** Lambda, SNS, Worker, and Scheduler are free. DynamoDB on-demand reads/writes, SES, and PITR are paid. |
| Expected monthly bill | **~$10.80** | **~$0.86** |
| Main cost driver | DynamoDB on-demand transactional writes (`spend` billing path) | DynamoDB on-demand pricing poll writes (~$0.56) |
| First paid breakpoint | DynamoDB on-demand reads/writes are billed from the first request | Same; no DynamoDB request free tier in `PAY_PER_REQUEST` mode |

Marginal cost past the free tiers is about **$0.008 per 1,000 message status events** (~$8 per 1 million status events).

## Scenarios and assumptions

Common fleet for both scenarios:

- 20 Workspaces, 30 WABAs, 30 Phone Numbers (one per WABA), 20 Templates per WABA.
- 5 of the 30 WABAs have opted in to per-template analytics.
- About 2,000 API HTTP requests per day: `workspace` 600, `spend` 600, `templates` 500, `alerts` 150, `billing` 100 (including 50 Paddle webhooks), `admin` 30, `auth` 20.
- `ingest` connection management: 50 HTTP requests per day.
- 20 AI Lint jobs per day (average 2 s model call each) and 2 Appeal Pack drafts per day. Worst case: 22 × 40 s = 880 s/day, still only ~6,600 GB-s/month.
- About 20 emails per day: ~10 login-code emails and ~10 Alert emails (600/month).
- 30-day month.
- All Lambdas are arm64, 256 MB (0.25 GB), `provided.al2023`. Memory is the default in `deployment/src/backend.ts`; `templates` has timeout 60 s, `ingest` 300 s, all others 10 s.
- Assumed average durations include cold starts. They are weighted averages over schedule, SNS, and HTTP work in each Lambda.
- All DynamoDB items are small: each read is counted as 1 RRU (conservative; up to 4 KB), each non-transactional write as 1 WRU (up to 1 KB), and each transactional write item as 2 WRU. Some raw webhook payload items may be larger than 1 KB, so WRU is slightly conservative.

Scenario A: Webhook mode

- All 30 WABAs use Webhook mode.
- 50,000 message-status Observations per day: ~20,000 messages × 2.5 statuses (`sent`, `delivered`, `read`).
- Meta batches average 10 statuses per webhook POST: 5,000 status POSTs plus 300 other webhook POSTs per day = 5,300 ingest webhook HTTP requests per day.
- 80% of the 20,000 delivered messages carry a Template id: 16,000 Template volume writes per day.
- 0.5% of status events are Frequency-Cap Failures: 250/day.
- 30 phone-quality push webhooks per day (1 per WABA/day), 50 template-category webhooks per day, 600 Template state Observations per day from the daily Safety Poll.
- Alert signals: 250 `frequency_cap.counted`, 5 `budget.threshold_reached`, 2 `reclassification.detected`, 2 `phone_quality.changed` per day.
- `pricing_analytics` schedule still runs every 30 minutes, but Webhook-mode WABAs are covered except one daily reconcile.

Scenario B: Polling only

- Same fleet, all 30 WABAs use Polling mode. No message-status webhooks.
- `poll-pricing-analytics` runs 48 times/day and polls all 30 WABAs (1,440 WABA polls/day). 80% of WABA-windows have data; 20% write only the watermark.
- `poll-quality` runs hourly and polls all 30 WABAs (720 WABA quality reads/day).
- Template polls run daily, plus every 6 h on days 24–31 (only days 27–31 actually poll): 50 full Template polls per WABA per month = 1,000 Template state Observations per day on average.

## Deployed Lambda shape

From `deployment/src/domains.ts` and `deployment/src/backend.ts`:

| Lambda | Memory | Timeout | Edge routes | Schedules | SNS subscriptions |
|---|---|---|---|---|---|
| `ingest` | 256 MB | 300 s | `/webhooks/meta/`, `/connections` | `poll-templates` daily, `poll-templates-month-end` every 6 h on days 24–31, `poll-quality` hourly | `observation.phone_quality_update` |
| `workspace` | 256 MB | 10 s | `/workspace` | none | `workspace.currency_suggested` |
| `billing` | 256 MB | 10 s | `/billing`, `/billing/checkout`, `/billing/admin/`, `/billing/webhooks/paddle` | `end-expired-trials` hourly, `end-expired-overrides` hourly | `workspace.created`, `lint.ai_usage`, `regional_band.countries` |
| `admin` | 256 MB | 10 s | `/admin` | none | `entitlements.changed` |
| `spend` | 256 MB | 10 s | `/spend`, `/spend/admin/` | `update-fx` daily, `poll-pricing-analytics` every 30 min | `observation.message_status` |
| `templates` | 256 MB | 60 s | `/templates`, `/templates/admin/` | `poll-template-analytics` daily | `entitlements.changed`, `lint.review_requested`, `appeal_pack.draft_requested`, `observation.template_state`, `observation.template_category_update`, `observation.message_status` |
| `alerts` | 256 MB | 10 s | `/alerts`, `/alerts/admin/` | `deliver-alerts` every 5 min | `reclassification.detected`, `phone_quality.changed`, `budget.threshold_reached`, `frequency_cap.counted` |
| `auth` | 256 MB | 10 s | `/auth/` | none | none |

All HTTP routes are reached only through the edge Worker. Schedule and SNS calls go directly to each Lambda.

## Lambda invocations and GB-seconds

### Invocations per day

| Lambda | A: schedules | A: SNS | A: HTTP | A: total | B: schedules | B: SNS | B: HTTP | B: total |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `ingest` | 26.1 | 30 | 5,350 | 5,406 | 26.1 | 0 | 50 | 76.1 |
| `workspace` | 0 | 0 | 600 | 600 | 0 | 0 | 600 | 600 |
| `billing` | 48 | 20 | 100 | 168 | 48 | 20 | 100 | 168 |
| `admin` | 0 | 1 | 30 | 31 | 0 | 1 | 30 | 31 |
| `spend` | 49 | 50,000 | 600 | 50,649 | 49 | 0 | 600 | 649 |
| `templates` | 1 | 50,673 | 500 | 51,174 | 1 | 1,023 | 500 | 1,524 |
| `alerts` | 288 | 259 | 150 | 697 | 288 | 9 | 150 | 447 |
| `auth` | 0 | 0 | 20 | 20 | 0 | 0 | 20 | 20 |
| **Total** | **412.1** | **100,983** | **7,350** | **108,745** | **412.1** | **1,053** | **2,050** | **3,515** |

Notes:

- `ingest` schedules: 1 daily + 32/30 month-end + 24 hourly = 26.1/day. Month-end has 32 invocations/month; 12 are no-ops (outside the last 5 days).
- `ingest` HTTP includes 5,300 webhook POSTs + 50 connection API calls in A; only connection API calls in B.
- `templates` SNS in A: 50,000 status events + 600 Template states + 50 category updates + 1 entitlement + 20 Lint jobs + 2 Appeal drafts = 50,673/day.
- `templates` SNS in B: 1,000 Template states + 1 entitlement + 20 Lint jobs + 2 Appeal drafts = 1,023/day.
- `spend` receives one SNS invocation for every status event, even when the event is a duplicate or needs no write.
- `templates` also receives one SNS invocation for every status event, even though only delivered statuses with a Template id write volume.
- `alerts` schedule is `rate(5 minutes)` = 288/day.

### GB-seconds

`GB-s/month = invocations/day × average seconds × 0.25 GB × 30 days`.

| Lambda | A: avg duration | A: GB-s/month | B: avg duration | B: GB-s/month |
|---|---:|---:|---:|---:|
| `ingest` | 258 ms | 10,461 | 2,887 ms | 1,648 |
| `workspace` | 80 ms | 360 | 80 ms | 360 |
| `billing` | 215 ms | 271 | 215 ms | 271 |
| `admin` | 150 ms | 35 | 150 ms | 35 |
| `spend` | 82 ms | 31,149 | 767 ms | 3,733 |
| `templates` | 62 ms | 23,796 | 112 ms | 1,280 |
| `alerts` | 117 ms | 612 | 127 ms | 426 |
| `auth` | 150 ms | 22 | 150 ms | 22 |
| **Total** | | **66,706** | | **7,775** |

How the averages were built:

- Webhook `ingest`: ~5,300 POSTs × 250 ms (payload check, connection read, 10 Observation dedupe/write/publish cycles), plus short schedule work.
- `spend` status handling: ~82 ms average. A billed message does a service read, 6 versioned reads, and a ~6-item transaction; non-bill statuses do 2–4 reads.
- `templates` status handling: ~62 ms average. Only delivered messages with a Template id write the 2-item volume transaction.
- Polling `ingest`: hourly quality run over 30 WABAs is ~8 s per run × 24 = 192 s/day; daily Template Safety Poll ~12 s; month-end polls average ~8 s over the month.
- Polling `spend`: 48 runs/day × ~8.5 s each = 408 s/day. Each run loops over 30 WABAs and calls Meta Graph analytics plus DynamoDB counters.
- Webhook `spend`: 48 schedule runs, where 47 only check Coverage Watermarks (~0.75 s each) and one daily reconcile calls Meta for 30 WABAs (~12 s).

## DynamoDB load

### Billing mode and free tier note

The deployed table sets `billingMode: "PAY_PER_REQUEST"` (`deployment/src/backend.ts`). The DynamoDB free tier is **25 GB storage plus 25 provisioned WCU and 25 provisioned RCU**. It applies to provisioned capacity, not to an on-demand table. So with the current deployment:

- Storage: first 25 GB free. Early table size is well under 1 GB (35-day TTL on `message_billing`, 30-day TTL on raw webhook payloads, 7-day dedupe, small Template/Alert/spend rows).
- Reads and writes: **all billed** at on-demand rates: $0.125 per million RRU and $0.625 per million WRU (us-east-1, price list 2026-12-10).
- PITR (enabled in prod) is $0.20 per GB-month. Assume <1 GB at launch, so up to ~$0.20/month.

### Scenario A: Webhook — item operations per day

Units are thousands per day. Transactional items already count at 2 WRU each.

| Path | RRU/day | WRU/day | What it comes from |
|---|---:|---:|---|
| `ingest` webhook path | 63.9k | 82.9k | 5,300 POSTs: 2 reads each; payload store + dedupe transaction (2 items = 4 WRU), health + Coverage Watermark writes. 50,300 Observations: 1 dedupe read + 1 mark write each. |
| `spend` status path | 333.7k | 273.3k | 50,000 events × 2 reads (Coverage Watermark + message billing state); 20,000 billed messages × (6 reads + 6.3-item transaction ×2 = 12.6 WRU); 20,000 `sent` memories (1 read + 1 write); service reads; budget checks; 250 frequency-cap transactions. |
| `templates` status path | 85.0k | 65.6k | 50,000 feature-flag reads; 16,000 delivered volumes × (2 reads + 2-item transaction = 4 WRU); Template state/category updates; HTTP. |
| `alerts` | 2.0k | 1.5k | Outbox query every 5 min, Alert/Alert signal writes, HTTP. |
| `billing` | 1.2k | 0.3k | Hourly sweeps, Paddle webhooks, HTTP. |
| `workspace` | 2.4k | 0.6k | HTTP. |
| `admin` | 0.2k | 0.1k | HTTP. |
| `auth` | 0.1k | 0.1k | HTTP. |
| **Total/day** | **488.5k** | **424.4k** | |

Per 1,000 status events this is about **9,770 RRU and 8,490 WRU**.

Monthly cost:
- Reads: 488.5k × 30 = 14.655M RRU × $0.125/M = **$1.83**
- Writes: 424.4k × 30 = 12.732M WRU × $0.625/M = **$7.96**
- **Total: ~$9.79/month**

### Scenario B: Polling only — item operations per day

| Path | RRU/day | WRU/day | What it comes from |
|---|---:|---:|---|
| `ingest` polls & connections | 5.0k | 3.3k | Daily/month-end Template polls; hourly quality polls (30 WABAs × 24): flag + quality read/write + health + watermark; HTTP connections. |
| `spend` pricing polls & HTTP | 14.3k | 16.8k | 48 runs × 30 WABAs: target reads, watermark reads; active WABA-windows do 1 watermark versioned read, 1 Meta-Reported Spend read, ~5 day-counter reads, and a ~7-item transaction (14 WRU). |
| `templates` polls/state/HTTP | 3.7k | 2.4k | 1,000 Template state Observations, daily per-template analytics poll for 5 WABAs, HTTP. |
| `alerts` | 1.0k | 0.5k | Outbox, HTTP, 9 signals/day. |
| `billing` | 1.2k | 0.3k | Hourly sweeps, Paddle webhooks, HTTP. |
| `workspace` | 2.4k | 0.6k | HTTP. |
| `admin` | 0.2k | 0.1k | HTTP. |
| `auth` | 0.1k | 0.1k | HTTP. |
| **Total/day** | **27.9k** | **24.1k** | |

Monthly cost:
- Reads: 27.9k × 30 = 0.837M RRU × $0.125/M = **$0.10**
- Writes: 24.1k × 30 = 0.723M WRU × $0.625/M = **$0.45**
- **Total: ~$0.56/month**

The poller is cheaper than webhook mode because it aggregates volume per WABA-window instead of writing per-message state and 5–6 daily spend rows.

## SNS load

Publishes per day (one publish = one request; Lambda deliveries are free):

| Event type | Scenario A | Scenario B |
|---|---:|---:|
| `observation.message_status` | 50,000 | 0 |
| `observation.template_state` | 600 | 1,000 |
| `observation.template_category_update` | 50 | 0 |
| `observation.phone_quality_update` | 30 | 0 |
| `frequency_cap.counted` | 250 | 0 |
| `budget.threshold_reached` | 5 | 5 |
| `reclassification.detected` | 2 | 2 |
| `phone_quality.changed` | 2 | 2 |
| `entitlements.changed` | 1 | 1 |
| `lint.review_requested` | 20 | 20 |
| `appeal_pack.draft_requested` | 2 | 2 |
| `lint.ai_usage` | 20 | 20 |
| onboarding events (`workspace.created`, `workspace.currency_suggested`, `regional_band.countries`) | 0.3 | 0.3 |
| **Total/day** | **~50,982** | **~1,052** |
| **Total/month** | **~1.53M** | **~31.6k** |

Free tier: first 1,000,000 SNS API requests per month. Requests after that cost $0.50 per million; Lambda notifications have no delivery charge.

- Scenario A: 1.53M − 1M = 0.53M requests × $0.50/M = **$0.26/month**
- Scenario B: 31.6k requests, **$0**

Each event is under 64 KB, so each publish is one request. Every publish to a matching subscription is a Lambda invocation, but not an extra SNS request.

## Cloudflare Worker load

| Traffic | Scenario A | Scenario B |
|---|---:|---:|
| Webhook POSTs | 5,300 | 0 |
| API requests | 2,000 | 2,000 |
| CORS preflights (~10% of API) | 200 | 200 |
| **Requests/day** | **~7,500** | **~2,200** |
| **Requests/month** | **~225k** | **~66k** |

The Worker only routes, adds CORS, checks Access on admin routes, rate limits auth-like routes, and signs SigV4. It does no database work.

Cloudflare Workers free plan allows 100,000 requests per day. Scenario A uses ~7.5% of that. Even if Meta sends every status in its own POST (worst case 50,000 webhook POSTs/day), total is ~52,200/day, still under the free limit. Above 100,000/day the Workers Paid plan costs $5/month (10M requests included).

Other Cloudflare pieces: Pages (static frontend) and Access (operator, under 50 users) are free at launch scale.

## SES

About 600 emails per month (login codes + Alert deliveries). New AWS accounts (after July 2026) start on SES Essentials at $0.16 per 1,000 emails; à la carte is $0.10 per 1,000. Do not rely on an SES free tier.

- 600 emails × $0.16/1,000 = **$0.10/month** (or $0.06 on à la carte; $0 if the account has an eligible legacy free allowance).

## EventBridge Scheduler

Total scheduled invocations per month:

- `ingest`: 782
- `billing`: 1,440
- `spend`: 1,470
- `templates`: 30
- `alerts`: 8,640
- **Total: 12,362/month**

Free tier: 14,000,000 invocations per month. Usage is under 0.1% of the free tier, so **$0**.

## Free tier comparison and first paid breakpoint

Pricing and free allowances used (us-east-1; AWS price list published 2026-12-10/15, AWS free tier pages):

| Service | Free allowance | Scenario A | Fits? | Scenario B | Fits? | First paid breakpoint |
|---|---|---|---|---|---:|---|---|
| Lambda requests | 1,000,000/month | 3.26M | **No** | 0.105M | Yes | 1M requests/month = ~33k invocations/day; with 2.1 invocations/status, **~14k status events/day** in Webhook mode. $0.20/million after. |
| Lambda GB-s | 400,000/month | 66.7k | Yes | 7.8k | Yes | At current per-status duration, **~300k status events/day** (about 6× scenario A). $0.0000133334/GB-s after (arm64). |
| DynamoDB | 25 GB storage; 25 provisioned WCU/RCU | 0.8 GB storage; 14.66M reads + 12.73M writes | **No** (on-demand has no request free tier) | 0.7 GB; 0.84M reads + 0.72M writes | **No**, but cheap | **First read/write is billed** under `PAY_PER_REQUEST`. 25 GB storage break is far away. |
| SNS | 1,000,000 API requests/month | 1.53M | **No** | 31.6k | Yes | 1M/month = ~33k publishes/day, or **~32k status events/day**. $0.50/million after; Lambda delivery free. |
| Cloudflare Worker | 100,000 requests/day | 7.5k | Yes | 2.2k | Yes | 100k/day (~13× scenario A; ~2× worst-case unbatched). Workers Paid $5/month after. |
| EventBridge Scheduler | 14M invocations/month | 12.4k | Yes | 12.4k | Yes | 14M/month (~1,100× this load). $1/million after. |
| SES | No free allowance assumed for new accounts | 600 emails | Paid (~$0.10) | 600 emails | Paid (~$0.10) | First email billed; $0.16/1,000 Essentials ($0.10/1,000 à la carte). |

What breaks first, in order:

1. **DynamoDB on-demand reads/writes.** There is no free request allowance in the deployed `PAY_PER_REQUEST` mode. Even Polling-only mode pays ~$0.56/month.
2. **SES.** New accounts pay from the first email (~$0.10/month at this volume).
3. **Lambda requests.** Webhook mode crosses the 1M/month request limit at about 14k status events/day. At 50k/day the overage costs ~$0.45/month.
4. **SNS requests.** Webhook mode crosses the 1M/month request limit at about 32k status events/day. At 50k/day the overage costs ~$0.26/month.
5. **Lambda GB-seconds.** Safe until roughly 300k status events/day.
6. **Cloudflare Worker requests.** Safe until 100k requests/day; not close at launch.

## Monthly cost estimate

| Item | Scenario A: Webhook | Scenario B: Polling only |
|---|---:|---:|
| Lambda requests overage | $0.45 | $0.00 |
| Lambda duration (within 400k GB-s free) | $0.00 | $0.00 |
| DynamoDB on-demand reads/writes | $9.79 | $0.56 |
| DynamoDB storage (within 25 GB free) | $0.00 | $0.00 |
| DynamoDB PITR (prod, assumed <1 GB @ $0.20/GB-month) | ≤$0.20 | ≤$0.20 |
| SNS requests overage | $0.26 | $0.00 |
| SES | $0.10 | $0.10 |
| Cloudflare Worker | $0.00 | $0.00 |
| EventBridge Scheduler | $0.00 | $0.00 |
| **Total** | **~$10.80/month** | **~$0.86/month** |

The dev stack shares the account's free tiers and has little traffic; it adds a small amount of DynamoDB on-demand usage, so treat these as lower bounds for the account.

## Marginal cost per 1,000 message status events

Webhook mode, once the free quotas are used:

| Resource | Per 1,000 status events | Work shown |
|---|---:|---|
| DynamoDB | $0.00653 | 9,770 RRU × $0.125/M = $0.00122; 8,490 WRU × $0.625/M = $0.00531 |
| Lambda | $0.00097 | 2,100 invocations × $0.20/M = $0.00042; 41.25 GB-s × $0.0000133334 = $0.00055 |
| SNS | $0.00050 | 1,000 publishes × $0.50/M |
| Cloudflare Worker | ~$0 | 100 requests/1,000 statuses, inside free quota |
| SES | ~$0 | Alert email rate is low |
| **Total** | **~$0.0080** | **~$8.00 per 1,000,000 status events** |

Memo: 50,000 status events/day = 1.5M/month. At the marginal rate that is ~$12/month before free-tier deductions; free quotas reduce it to the ~$10.80 shown above.

## Risks and follow-ups

- **DynamoDB on-demand is the cost.** The spec allows usage-based cost, but the current mode is ~10× the $1 account budget at 50k statuses/day. If the bill must stay near $0, the options are fewer transactional writes (for example, batch day-counter updates) or switching to provisioned capacity within the free 25 RCU/25 WCU. Both are product/architecture decisions outside this estimate.
- **AWS Budgets alarm.** The account-wide $1 budget alarm will fire well before the ~$10.80 Webhook-mode bill. Expect it during the first real traffic; raise the budget limit when the launch plan supports that spend.
- **`spend` timeout in Polling mode.** `spend` keeps the 10 s default timeout. `poll-pricing-analytics` loops over all WABAs in one run. At ~30 polling WABAs the estimate is ~8.5 s, which is close to the timeout. Re-check after a live latency test; add timeout headroom or split the poll if WABAs grow.
- **Cold-start durations are assumptions.** They come from the 300 ms cold / 50–100 ms warm range in the brief. Measure real Rust arm64 cold starts and DynamoDB latency after deploy, then update the tables.
- **Prices and free tiers change.** Re-check the AWS price list before acting on these numbers. The ranges used are in the sources above.
