# WABA Watchdog

An independent, BSP-agnostic watchdog for WhatsApp Business Cloud API accounts. It warns businesses early when Meta reclassifies their templates, when spend or delivery goes wrong, and helps them react — it only analyzes and advises, it never acts on the customer's systems.

## Language

### Tenancy

**Workspace**:
The tenant: the unit that owns connections, settings, plan and alerts. An agency or a business.
_Avoid_: Account, tenant, organization, team

**Member**:
A user who belongs to a Workspace with a role (owner first; more roles later).
_Avoid_: Seat, teammate

**Profile**:
What a signed-in user sees of themselves: their user record (email, language), their Member record and the Workspace it belongs to (`GET /workspace`).
_Avoid_: Account, me

**Login Identity**:
One way a user proves who they are (email code, Google, later others), linked to exactly one user; a user can have several.
_Avoid_: Account, provider account, auth method

**Two-Step Verification**:
A second proof at sign-in, after the Login Identity: a code from the user's authenticator app, or a Recovery Code. Optional for users, required for operators of the admin portal.
_Avoid_: 2FA, two-factor, MFA (in UI text; `mfa` is fine in code and API error codes)

**Recovery Code**:
One of ten one-time codes shown once when Two-Step Verification is turned on; each replaces the authenticator app for one sign-in.
_Avoid_: Backup code

**Login Attempt**:
One request for an email code, bound to the browser that made it (HttpOnly cookie); the code works only in that browser, so nobody else can use it or lock it.
_Avoid_: Login session, code session

**Known Device**:
A browser that signed in with an email code for this email before (signed cookie). It has its own budget for new codes, so strangers who flood that email cannot lock the user out there. It grants no access by itself.
_Avoid_: Trusted device, remembered device

**Meta App Connection**:
The credentials a Workspace gives us to read one Meta App's data: app id, app secret, system user token, and the webhook verify token.
_Avoid_: Integration, credential, link

**Data Mode**:
How we get data for a WABA: **Polling** (we call Graph API with the user's token), **Webhook** (Meta pushes events to us), or **Tech Provider** (user connects via Meta's one-click signup).
_Avoid_: Sync type, connection type

### Meta assets

**WABA**:
A WhatsApp Business Account the Workspace monitors. Since late 2026 Meta splits it into a **WhatsApp Account** (owns phone numbers, always client-owned) and a **Messaging Account** (owns templates, billing, analytics, webhooks; per partner).
_Avoid_: Business account, channel

**Phone Number**:
A WhatsApp sender number under a WABA, with a **Quality Rating** (GREEN / YELLOW / RED) and a messaging limit tier.
_Avoid_: Sender, line

**Template**:
A pre-approved message template under a WABA, with a name, language, status and **Category**.
_Avoid_: Message template (in UI is fine), HSM

**Category**:
Meta's pricing class of a template or message: Marketing, Utility, Authentication, Service.
_Avoid_: Type, class

### Monitoring

**Reclassification**:
Meta changing a Template's Category (usually Utility → Marketing). **Impending Reclassification** = announced but not yet applied (24h warning, or upcoming monthly change). **Applied Reclassification** = already in effect.
_Avoid_: Category change, recategorization

**Observation**:
One fact we learned about a Meta asset, from any Data Mode, identified by a natural key so the same fact seen twice is stored once.
_Avoid_: Event (too generic), record

**Coverage Watermark**:
For a WABA and a kind of data, the point in time up to which we already hold that data, and from which source.
_Avoid_: Cursor, checkpoint

**Safety Poll**:
The low-frequency poll that always runs, even when webhooks are healthy, to catch data Meta failed to push.
_Avoid_: Backup sync, fallback poll

**Recipient Hash**:
A pseudonymous code that stands for one message recipient within one Workspace, made from the phone number with a secret key, so messages can be counted per recipient without keeping the number. The number itself is never stored.
_Avoid_: Phone hash, recipient id, user id

**Frequency-Cap Failure**:
A message that failed because Meta's per-user marketing cap blocked it (error 131049).
_Avoid_: Spam block, 131049 error (in UI)

### Money

**Rate Card**:
Meta's published price list per Market and Category, versioned by effective date.
_Avoid_: Price list, tariff

**Market**:
The country or country group a Rate Card price applies to, derived from the recipient's phone number.
_Avoid_: Region, zone

**Estimated Spend**:
What we calculate the Workspace owes Meta, from message statuses and the Rate Card.
_Avoid_: Cost, bill

**Meta-Reported Spend**:
What Meta's own analytics say (volume, and cost when Meta shares it).
_Avoid_: Actual cost, real spend

**Workspace Currency**:
The currency all money is shown and budgeted in; defaults to the WABA's Meta currency, user can change it.
_Avoid_: Display currency, base currency

**Budget**:
A daily spend limit per Workspace or WABA, counted by the Workspace's local date.
_Avoid_: Cap, quota, limit

**BSP Reconciliation**:
Comparing a BSP's invoice against Meta-Reported Spend and the Rate Card to expose markup.
_Avoid_: Invoice audit, billing check

### Alerts and help

**Alert**:
A notice raised for a Workspace when a rule fires (reclassification, frequency-cap spike, quality drop, budget). It is open, acknowledged, or resolved.
_Avoid_: Notification (that is the delivery), incident, warning

**Alert Threshold**:
A setting of an Alert rule (minimum severity to send, failure count, Budget percentage, ...). Each has a product default the operator can change; a Workspace can override it. New Alerts use the value in effect when they are created.
_Avoid_: Trigger, sensitivity, rule limit

**Channel**:
A destination where Alerts are delivered: Slack, Discord, Telegram, email, or an Action Webhook.
_Avoid_: Integration, target

**Action Webhook**:
A Channel that POSTs a signed, advisory message (with a suggested action such as "pause") to the customer's own automation. We never perform the action ourselves.
_Avoid_: Circuit breaker, kill switch, auto-pause

**Playbook**:
The per-Alert-type guidance: what happened, why it matters, and next steps with links.
_Avoid_: Runbook, guide

**Lint**:
A review of a Template draft that flags wording likely to be classified Marketing and suggests Utility-safe rewrites.
_Avoid_: Check, scan, validation

**Appeal Pack**:
The exported evidence (timeline, template snapshots, delivery stats, appeal text) a user files with Meta within 60 days of a Reclassification.
_Avoid_: Dispute file, report

### Commerce

**Plan**:
A subscription tier (Free, Starter, Pro, Agency, later Scale/Enterprise).
_Avoid_: Package, tier (in code is fine)

**Entitlement**:
A limit or feature a Workspace gets from its Plan (e.g. number of WABAs, monthly Lints). Exceeding one never stops monitoring.
_Avoid_: Quota, permission

**Discount Code**:
A code created by an admin that reduces a Plan's price; private, never listed publicly.
_Avoid_: Coupon, promo code, voucher

**Regional Band**:
The price level a Workspace pays (A list, B -30%, C -50%), set by the countries of its monitored Phone Numbers: the band with the smallest discount among them; unknown or unlisted country, or no number, means A. Changes apply to new purchases and Plan changes, never re-price a running Subscription on their own.
_Avoid_: PPP tier, price zone, region (alone; Market is the Rate Card term)
