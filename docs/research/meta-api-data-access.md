# Meta WhatsApp Cloud API: Data Access for WABA Watchdog

Research date: 2026-12-26. Graph API version in current docs: v27.0.
Primary source: Meta developer docs (developers.facebook.com). Meta moved WhatsApp docs to
`developers.facebook.com/documentation/business-messaging/whatsapp/...`. Old `/docs/whatsapp/...` URLs often still work or redirect.
Doc index: https://developers.facebook.com/documentation/business-messaging/whatsapp/llms.txt (append `.md` to any page for raw markdown).

Legend: **[VERIFIED]** = read in official doc today. **[UNCERTAIN]** = doc silent / inconsistent, needs live test. **[COMMUNITY]** = BSP vendor doc or general knowledge, not Meta.

---

## 0. Big context change in 2026: the new account model (read first)

Source: https://developers.facebook.com/documentation/business-messaging/whatsapp/account-model-evolution

- WABA splits into two accounts. GA rollout from **2026-09-23**, all businesses by mid-Oct 2026. **[VERIFIED]**
  - **WhatsApp account (WAAC)**: holds 1 phone number, business profile, quality rating. Always owned by client. Can be shared with **up to 5 Solution Partners**.
  - **Messaging account**: holds templates, billing, **analytics**, **webhook subscriptions**. Existing WABA ID = Messaging account ID (same value). Can be owned by client or partner. Can be shared with **up to 2 partners**.
- One phone number can have **many Messaging accounts** (one per partner). Templates, billing and metrics are isolated per Messaging account.
- Embedded Signup (standard flow) now **creates a new per-partner Messaging account** for the onboarding app. Coexistence flow is the exception (converts existing account and shares it). **[VERIFIED]**
- Phase 2 (H1 2027): new WAAC IDs, new `whatsapp_account` webhook topic, **separate app permissions for WAAC and Messaging account scopes**, ES settings to "control if and where the Messaging account gets created". Phase 3 (H1 2028): APIs with phone number ID in path must use WAAC ID. **[VERIFIED, details TBD by Meta]**
- System users need Partial/Full asset access on **both** WAAC and Messaging account. In Business Suite, assign both explicitly (API grant cascades, interim only). https://developers.facebook.com/documentation/business-messaging/whatsapp/access-tokens **[VERIFIED]**
- On-Behalf-Of (OBO) ownership model is **deprecated**: last OBO onboarding 2025-09-29; OBO accounts transferred / auto-migrated to clients through end of 2025. https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/obo-model-deprecation **[VERIFIED]**

**Impact for Watchdog:** a monitoring product must watch the Messaging account the **BSP** uses (that is where templates, cost, webhooks are). If we onboard via standard Embedded Signup, Meta would create a **new, empty** Messaging account for our app. That is not what we want (see Q4).

---

## 1. Analytics on GET /{WABA_ID}

Source: https://developers.facebook.com/documentation/business-messaging/whatsapp/analytics (old: https://developers.facebook.com/docs/whatsapp/business-management-api/analytics)

Syntax: `GET /<WABA_ID>?fields=<field>.start(..).end(..).granularity(..)...` (filters chained with dots).
Fields available: `analytics`, `conversation_analytics`, `pricing_analytics`, `template_analytics`, `template_group_analytics`, `call_analytics`, `group_analytics`.

Permission: `whatsapp_business_management` ("needed to access ... all analytics"). https://developers.facebook.com/documentation/business-messaging/whatsapp/permissions **[VERIFIED]**

### 1.1 pricing_analytics (use this) [VERIFIED]

| Param | Values |
|---|---|
| `start`, `end` | required, UNIX ts |
| `granularity` | required: `HALF_HOUR`, `DAILY`, `MONTHLY` |
| `phone_numbers` | optional array (default: all numbers in the WAAC hierarchy linked to this Messaging account) |
| `country_codes` | optional, 2-letter |
| `metric_types` | `COST`, `VOLUME` (empty = all) |
| `pricing_categories` | `AUTHENTICATION`, `AUTHENTICATION_INTERNATIONAL`, `MARKETING`, `MARKETING_LITE`, `SERVICE`, `UTILITY`, `REFERRAL_CONVERSION` |
| `pricing_types` | `FREE_CUSTOMER_SERVICE`, `FREE_ENTRY_POINT`, `REGULAR` |
| `dimensions` | `COUNTRY`, `PHONE`, `PRICING_CATEGORY`, `PRICING_TYPE`, `TIER` |

- Response `pricing_analytics.data[].data_points[]`: `start`, `end`, `phone_number`, `country`, `tier`, `pricing_type`, `pricing_category`, `volume`, `cost`.
- Tier: need dimensions `TIER`+`PRICING_CATEGORY`+`COUNTRY`. Format `"<LOWER>:<UPPER>"` (e.g. `0:750000`, `0:MAX`). Only utility/auth have real tiers; marketing shows `0:MAX`; omitted for free msgs.
- Counts **delivered** messages only (Meta bills on delivery).
- **Currency: Messaging account currency** (not USD). Read `GET /<WABA_ID>?fields=currency`.
- Cost is "approximate and may differ from what's shown on invoices".
- **CRITICAL: `COST` is NOT returned for Messaging accounts that share a Solution Partner's credit line.** Asking only for COST returns error "Cost not available" ("Cost is no longer shown for businesses who bill through a partner"). `VOLUME` still works. Most Wati/AiSensy/Gupshup/Interakt-style customers pay via BSP credit line -> **we get volume, not cost** -> we must compute cost = volume x Meta rate card ourselves.
- Semantics change 2026-10-01: `SERVICE` and `UTILITY` definitions changed; service messages beyond free tier (1,000/month/number) and utility-in-CSW now `REGULAR` (billable).
- Example: `?fields=pricing_analytics.start(1748761200).end(1749687703).granularity(DAILY).dimensions(PRICING_CATEGORY,PRICING_TYPE,TIER,COUNTRY).country_codes(US,IN)`

### 1.2 conversation_analytics (legacy) [VERIFIED]
- Conversation-based pricing deprecated 2025-06-30. **Field removed from 2026-11-01** ("will no longer be available beginning November 1, 2026"). Do not build on it.
- Params were: granularity `HALF_HOUR|DAILY|MONTHLY`; metric_types `COST|CONVERSATION`; conversation_categories, conversation_types (`FREE_ENTRY_POINT|FREE_TIER|REGULAR`), conversation_directions; dimensions `CONVERSATION_CATEGORY|CONVERSATION_DIRECTION|CONVERSATION_TYPE|COUNTRY|PHONE`.

### 1.3 analytics (messaging sent/delivered) [VERIFIED]
- granularity `HALF_HOUR|DAY|MONTH` (note: different spelling). `product_types`: `0` template, `2` non-template, `100` incoming. Returns `sent`, `delivered` per data point. Good for delivery-rate monitoring (sent vs delivered gap).

### 1.4 template_analytics [VERIFIED]
- Endpoint: `GET /<WABA_ID>/template_analytics?start=..&end=..&granularity=daily&metric_types=..&template_ids=[..]`
- `granularity` = `DAILY` only. `template_ids` required, **max 10 per call**. Lookback **90 days**. UTC by default; `use_waba_timezone=true` (then start/end as YYYY-MM-DD).
- metric_types: `SENT`, `DELIVERED`, `READ`, `CLICKED`, `COST` (+ many conversion metrics, MM API only). Default `[SENT,DELIVERED,READ]`.
- Response per data point: `template_id`, `start`, `end`, `sent`, `delivered`, `read`, `clicked[]` (`url_button`, `unique_url_button`, quick reply), `cost[]` (`amount_spent`, `cost_per_delivered`, `cost_per_url_button_click`).
- COST not returned when the account uses a Solution Partner credit line (same rule).
- Read/click counted only up to 7 days after send. Clicks only for MARKETING/UTILITY.
- **Not supported** for Messaging accounts owned by / shared with businesses in **EU or Japan**, or numbers with EU/JP country codes.
- **Must be enabled first**: `POST /<WABA_ID>?is_enabled_for_insights=true` (or in WhatsApp Manager). **Cannot be disabled once confirmed**, enables link tracking and data collection. -> This is a WRITE with permanent effect: ask user explicit consent, never do it silently. Check if already enabled.
- `template_group_analytics`: same rules, `template_group_ids` max 10.

### 1.5 Latency, freshness, retention
- Lookback: messaging / conversation / pricing analytics **1 year** (since 2025-12-01, before was 10 years). Template + template group analytics **90 days**. **[VERIFIED]**
- Data latency / freshness: **not documented**. **[UNCERTAIN]** Community experience: pricing/analytics usually lag from minutes to a few hours; HALF_HOUR buckets may fill late. Plan: poll every 1-3 h, re-fetch last 48-72 h each run and upsert (treat as eventually consistent).
- Retention implication: Watchdog should store its own history (Meta only keeps 1 year / 90 days).

---

## 2. Webhooks: overrides, multiple apps, limits

Sources: https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/override , https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/overview , https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/manage-webhooks

### 2.1 Subscribe / override [VERIFIED]
- Subscribe app to a Messaging account: `POST /<WABA_ID>/subscribed_apps` (token of the app that subscribes). List: `GET` (returns all subscribed apps with `id`, `name`, `link`, `override_callback_uri`). Remove: `DELETE`.
- Must subscribe **each** Messaging account individually.
- WABA-level override: `POST /<WABA_ID>/subscribed_apps` body `{"override_callback_uri": "...", "verify_token": "..."}`. URL max 200 chars. Re-subscribe with empty body removes override.
- Phone-level override: `POST /<PHONE_NUMBER_ID>` body `{"webhook_configuration": {"override_callback_uri": "...", "verify_token": "..."}}`. Read: `GET /<PHONE_NUMBER_ID>?fields=webhook_configuration`. Remove: set `override_callback_uri` to `""`.
- Precedence: phone override -> WABA override -> app default callback URL. Overrides are **per app** (they change where *your app's* webhooks go, not other apps').
- Overrides work only for ~14 fields (incl. `messages`, `calls`, `history`). **Template webhooks (`message_template_status_update` etc.) and account webhooks (`account_update`, `account_review_update`, `account_alerts`) do NOT support override** -> always go to the app's default callback URL.
- Use case for us: one Watchdog-owned app with one default URL is simplest. In BYO-app mode, override lets the customer keep their own app default URL and route one WABA to us (but template/account events still go to the app default URL -> customer app default URL must point to us anyway).

### 2.2 Multiple apps on one WABA
- **Yes, multiple apps can subscribe** to one Messaging account. Doc: "Meta sends retries to all apps that have subscribed to webhooks (and their appropriate fields) for the Messaging account". GET returns a list of all subscribed apps. **[VERIFIED, implied]**
- **Max number of apps per WABA: not documented.** **[UNCERTAIN]**
- Each app gets fields it enabled in its own App Dashboard > WhatsApp > Configuration.
- Permissions: `whatsapp_business_messaging` for `messages` + `calls`; `whatsapp_business_management` for all other fields. Some webhooks are not sent if app is in Dev mode -> app must be **Live**. **[VERIFIED]**
- **Status webhooks (sent/delivered/read + pricing) for messages sent by the BSP's app:** new-model doc says "Delivery receipts return to the sending app regardless of which Messaging account was charged." https://developers.facebook.com/documentation/business-messaging/whatsapp/account-model-evolution/messaging **[UNCERTAIN, important]** -> Our second app may receive **incoming messages** and **template/quality/account** webhooks, but maybe **not statuses** of BSP-sent messages. Must test live. If true, per-message pricing webhooks are only available to the sender (BSP) -> use `pricing_analytics` VOLUME for cost instead.
- Alternative Meta-native observer path: **Standby partner** (Conversation Routing): app subscribes to `standby` field; business grants standby visibility in Business Suite; gives copies of inbound, echoes and sent/delivered/read receipts of other responders. Needs business to accept Meta Business Agents and Platform ToS. https://developers.facebook.com/documentation/business-messaging/whatsapp/conversation-routing/standby-partners **[VERIFIED doc, UNCERTAIN fit for non-partner monitoring app]**
- Other webhook facts: payload up to 3 MB; retries up to 7 days; duplicates and out-of-order possible (dedupe by wamid+status; keep furthest status); mTLS supported.

### 2.3 Fields useful for Watchdog
`account_alerts`, `account_review_update`, `account_update` (violations, PARTNER_ADDED, removal, offboarding, VOLUME_BASED_PRICING_TIER_UPDATE, SERVICE_PRICING_POLICY_UPDATE), `business_capability_update` (portfolio messaging limit), `message_template_status_update`, `message_template_quality_update`, `message_template_components_update`, `template_category_update`, `phone_number_quality_update`, `phone_number_name_update`, `security`, `messages` (statuses + pricing), `user_preferences` (marketing opt-outs). Full list: webhooks/overview link above.

---

## 3. BSP-hosted WABAs: can the business owner make its own System User token?

### 3.1 Meta rules [VERIFIED]
- Embedded Signup (used by almost all BSPs) creates assets **in the client's own business portfolio** and shares them with the partner app. Partner-initiated creation also = client-owned. OBO (partner-owned) is gone since end-2025.
- So for most BSP customers: the client admin **can** in their own Business Settings: create a system user, assign it to the WhatsApp account + Messaging account, create/own a Meta app (Business type, WhatsApp use case), generate a token with `whatsapp_business_management` (+ `whatsapp_business_messaging` if we need `messages` webhooks). As direct developer on own assets, **no App Review needed**. https://developers.facebook.com/documentation/business-messaging/whatsapp/permissions , https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/app-review
- But under the new model a Messaging account "can be owned by the client or by a partner". **Who owns the per-partner Messaging account created by Embedded Signup is not stated.** If BSP owns it, the client may see only the WAAC, not templates/analytics. **[UNCERTAIN, high impact]** -> onboarding must detect: list Messaging accounts via `GET /<BUSINESS_ID>/owned_whatsapp_business_accounts` and `/client_whatsapp_business_accounts`; check `message_templates` access.
- Accounts on BSP credit line: analytics COST hidden (see 1.1).
- Client must be portfolio **admin** (or have full control) to create system users and assign assets.

### 3.2 Per BSP (all [COMMUNITY]/[UNCERTAIN] unless noted; verify with each customer)
| BSP | Ownership (typical) | Own token possible? | BSP-side data we could integrate |
|---|---|---|---|
| 360dialog | ES, client portfolio; 360dialog is SP with credit line (cost hidden) | Likely yes | Hub lets client set **WABA webhook URL** (all numbers -> 1 endpoint) or channel webhook; Meta-format payloads incl. statuses. https://docs.360dialog.com/docs/hub/webhook-url , https://docs.360dialog.com/docs/messaging/webhook . Partner API + template analytics docs exist. Problem: client can usually set only ONE webhook URL (would replace their own integration) -> we'd need to forward. |
| Twilio | Self Sign-up: WABA in client's portfolio, Twilio gets delegated rights ("allow Twilio to manage your WABA"). https://www.twilio.com/docs/whatsapp/self-sign-up | Likely yes | Twilio status callbacks per message (Twilio format, includes errors; not Meta pricing object). Older Twilio-ISV accounts may differ. |
| Gupshup | ES; SP credit line / wallet | Likely yes | Partner API: subscription management (v3 Meta-format events, "PMP events"), daily usage + billing, template analytics, quality rating, wallet balance. https://partner-docs.gupshup.io/llms.txt (Partner API = for partners, end client may not get it) |
| Wati | ES; credit line / wallet | Likely yes | REST API V3 + webhooks (message received; other events per plan, not confirmed). https://docs.wati.io/reference/introduction |
| Respond.io | ES; SP | Likely yes | Workspace webhooks / integrations (not checked). |
| AiSensy | ES; credit line | Likely yes | API/webhooks on higher plans (not checked). |

Conclusion: do **not** build per-BSP integrations first. Meta API on client-owned assets works across all BSPs. BSP webhook-forwarding = optional later add-on for message-level data.

---

## 4. Long-term path: Tech Provider + Embedded Signup / Facebook Login for Business

Sources: https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/get-started-for-tech-providers , https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/overview , https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/app-review , https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/overview

- Requirements [VERIFIED]: Meta app with WhatsApp use case, business verification, App Review for **Advanced access**. Without Advanced access to `whatsapp_business_management`, calls on accounts not owned by our business return error 200. App Review avg turnaround ~24 h. One video per permission.
- Tech Provider "get started" page lists **both** `whatsapp_business_messaging` (video: send message, receive in WhatsApp) and `whatsapp_business_management` (video: create template) as required to become a Tech Provider. **[VERIFIED]**
- Management-only (read-only) app: **not addressed** by docs. App Review page lets you request permissions individually and warns "requesting unnecessary permissions is a common reason for rejection" -> a `whatsapp_business_management`-only submission is plausible. But the required video shows *template creation* (a write); a monitoring app would show reading templates/analytics instead -> risk of rejection. **[UNCERTAIN]** No read-only scope variant exists; `whatsapp_business_management` = read+write. Phase 2 (H1 2027) will split permissions by WAAC / Messaging account scope (details TBD).
- Without `whatsapp_business_messaging` we **cannot receive `messages` webhooks** (incoming + statuses + pricing object). Other webhooks need only management.
- Onboarding limits [VERIFIED]: 10 new WhatsApp accounts per rolling 7 days by default; **200/7 days** after Business Verification + App Review + **Access Verification** (https://developers.facebook.com/docs/development/release/access-verification). More -> become Meta Business Partner.
- Tokens: Tech Providers use **Business Integration System User tokens** from Embedded Signup code exchange (Facebook Login for Business configuration). Then `POST /<WABA_ID>/subscribed_apps` with that token -> **yes, grants webhook subscription on client Messaging accounts.** [VERIFIED]
- **Problem for monitoring [VERIFIED + inference]:** standard Embedded Signup now creates a **new per-partner Messaging account** for our app. Our Messaging account would be empty (BSP's templates, analytics and cost live in the BSP's Messaging account). So ES alone does not give visibility into BSP traffic. Options:
  1. **Asset sharing via Meta Business Suite** ("Assign partner" with our business portfolio ID): client shares the WhatsApp account + the BSP-used Messaging account with our portfolio. Our system user + Advanced-access app can then read and subscribe. Limit: a Messaging account can be shared with **max 2 partners** (BSP likely uses 1 slot; if BSP owns it, client cannot share). https://developers.facebook.com/documentation/business-messaging/whatsapp/whatsapp-business-accounts#share-your-account-with-a-partner [VERIFIED limits; UNCERTAIN whether a BSP credit-line Messaging account can be shared further: "If you attach your credit line to a client owned Messaging account, that Messaging account cannot be shared with another partner." -> **BSP credit-line accounts likely cannot be shared with us**]
  2. Wait for Phase 2 ES settings ("control if and where the Messaging account gets created") - may allow "access existing Messaging account" onboarding. [UNCERTAIN]
  3. Facebook Login for Business with a config that only asks for asset access to existing accounts (no ES flow). Not documented for WhatsApp. [UNCERTAIN]
- Verdict: Tech Provider status is worth it later (trust, 1-click, business tokens, higher limits), but **BYO system user token (client-owned app) stays the most reliable way to read BSP credit-line accounts.**

---

## 5. Templates and quality endpoints / webhooks

### 5.1 GET /{WABA_ID}/message_templates [VERIFIED]
Sources: https://developers.facebook.com/docs/graph-api/reference/whats-app-business-account/message_templates/ , https://developers.facebook.com/docs/graph-api/reference/whats-app-business-hsm/
- Filters: `category`, `content`, `language`, `name`, `name_or_content`, `quality_score` (GREEN|YELLOW|RED|UNKNOWN), `status` (APPROVED, IN_APPEAL, PENDING, REJECTED, PAUSED, DISABLED, ...), `since`/`until` (on last_updated_time). Cursor paging. `summary=total_count` gives `total_count`, `message_template_count`, `message_template_limit`.
- Template node fields: `id`, `name`, `language`, `status`, `category`, `previous_category`, `correct_category`, `sub_category`, `quality_score` (object), `rejected_reason`, `components`, `parameter_format` (NAMED|POSITIONAL), `last_updated_time`, `library_template_name`, `message_send_ttl_seconds`, `cta_url_link_tracking_opted_out`, `health_status`, `source`, `display_format`, `optimization_spec`, ...
- Recategorization check: `?fields=category,correct_category`. Match = already updated; mismatch with non-empty correct_category = will be updated; empty = not impacted. https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/template-categorization
- Template limits: 250 per Messaging account if portfolio unverified; up to 6,000 if verified + approved display name.
- Permission: `whatsapp_business_management`.

### 5.2 template_category_update payloads [VERIFIED]
https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/template_category_update
- Common: `message_template_id` (int), `message_template_name`, `message_template_language`.
- **Impending** (sent ~24 h before automatic change): `new_category` = CURRENT category (confusing!), `correct_category` = category it will become, `category_update_timestamp` = when change applies.
- **Applied** (manual or automatic): `previous_category`, `new_category`.
- Detect variant: has `correct_category` -> impending; has `previous_category` -> applied.

### 5.3 message_template_quality_update [VERIFIED]
`previous_quality_score`, `new_quality_score` (GREEN|YELLOW|RED|UNKNOWN), `message_template_id`, `message_template_name`, `message_template_language`.

### 5.4 message_template_status_update [VERIFIED]
- `event`: APPROVED, ARCHIVED, UNARCHIVED, DELETED, DISABLED, FLAGGED, IN_APPEAL, LIMIT_EXCEEDED, LOCKED, PAUSED, PENDING, REINSTATED, PENDING_DELETION, REJECTED.
- `reason`: ABUSIVE_CONTENT, PROMOTIONAL, SCAM, INCORRECT_CATEGORY, TAG_CONTENT_MISMATCH, INVALID_FORMAT, NONE, CATEGORY_NOT_AVAILABLE (deprecated), or null.
- Optional: `message_template_category`, `disable_info.disable_date`, `other_info.title` (FIRST_PAUSE, SECOND_PAUSE, RATE_LIMITING_PAUSE, UNPAUSE, DISABLED) + `description`, `rejection_info.reason/recommendation` (INVALID_FORMAT only).

### 5.5 phone_number_quality_update [VERIFIED]
https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/phone_number_quality_update
- `display_phone_number`, `event` (doc lists `ONBOARDING`, `THROUGHPUT_UPGRADE`; older docs had FLAGGED/UNFLAGGED/UPGRADE/DOWNGRADE - handle unknown values), `max_daily_conversations_per_business` (portfolio limit), `current_limit`/`old_limit` (**deprecated, removal Feb 2026**).
- Tier values: `TIER_50`, `TIER_250`, `TIER_2K`, `TIER_10K`, `TIER_100K`, `TIER_UNLIMITED`, `TIER_NOT_SET`.
- Messaging limits are now **per business portfolio**, shared by all numbers/partners. Use `business_capability_update` (`max_daily_conversations_per_business`, `max_phone_numbers_per_business`, `max_phone_numbers_per_waba`; `max_daily_conversation_per_phone` deprecated Feb 2026). Doc has type inconsistencies (int vs TIER_ string) -> parse both.
- Quality rating of phone number: poll `GET /<PHONE_NUMBER_ID>?fields=quality_rating,messaging_limit_tier,status,name_status,throughput` **[UNCERTAIN: exact field names to confirm in Phone Number API reference]**.

### 5.6 Appeal / category review API
- **No API.** Category review only via WhatsApp Manager -> Business Support Home -> "Template Category Updates" -> Request Review. Allowed for UTILITY/MARKETING REJECTED, or MARKETING APPROVED; within 60 days. [VERIFIED]
- Watchdog can only deep-link the user to https://business.facebook.com/business-support-home/ .
- Also note misuse escalation: warning -> utility rate-limit (error 131064) -> utility restriction -> portfolio restriction. Good alert content.

### 5.7 Rate limits [VERIFIED]
https://developers.facebook.com/docs/whatsapp/cloud-api/overview#rate-limits
- WhatsApp Business Management API: **200 requests/hour per app per Messaging account**; **5,000/hour** if the account hierarchy has >=1 registered phone number. Rolling 1 h. Covers `GET /<WABA_ID>` (incl. analytics fields), `/phone_numbers`, `/message_templates`, `/subscribed_apps`, `/assigned_users`.
- Error `80008` = too many calls for this WABA. Read usage headers (`X-Business-Use-Case-Usage`): https://developers.facebook.com/docs/graph-api/overview/rate-limiting#headers
- Budget estimate per WABA per hour for Watchdog: templates (1-3 pages) + pricing_analytics (1-2) + analytics (1) + phone numbers (1) + template_analytics (N/10) -> well under 200.

---

## 6. Per-message pricing object in status webhook (current values)

Sources: https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/messages/status , https://developers.facebook.com/docs/whatsapp/pricing/updates-to-pricing

**Yes, official.** `statuses[].pricing` appears on `sent` and on one of `delivered` or `read`. [VERIFIED]

| Field | Values |
|---|---|
| `billable` | true/false. **To be deprecated** in a future version -> use `type`+`category` |
| `pricing_model` | `PMP` (per-message). `CBP` only for webhooks before 2025-07-01 |
| `category` | `authentication`, `authentication-international` (hyphen here!), `marketing`, `marketing_lite`, `utility`, `service`, `referral_conversion`, `group_marketing`, `group_utility`, `group_service` |
| `type` | `regular` (billable), `free_customer_service`, `free_entry_point`, `free_group_customer_service` |
| `subtype` | only for free service msgs: `free_tier` (within monthly free tier), `paid_exempt` (gov/non-profit policy, from 2026-10-12) |

- Date semantics: until 2026-09-30, `free_customer_service` = utility template or non-template in open CSW. **From 2026-10-01**: utility in CSW and service beyond 1,000/month free tier = `regular`; `free_customer_service` = free service delivery within free tier.
- `conversation` object: omitted in v24.0+ except free entry point windows.
- Tier info is **not** in webhooks; get it from `pricing_analytics` (`TIER`). `account_update` has `VOLUME_BASED_PRICING_TIER_UPDATE` event.
- Other 2026 pricing changes: Meta Business Agent category (2026-07-01, $2 per 1M tokens); `service_pricing_policy_info` account field + `SERVICE_PRICING_POLICY_UPDATE` webhook (2026-12-02).
- Note: `pricing_analytics` uses `AUTHENTICATION_INTERNATIONAL` (underscore, upper); webhook uses `authentication-international` (hyphen). Normalize.

---

## 7. Recommended data acquisition strategy

Principle: **polling is the backbone** (works for every BSP, no webhook conflict), webhooks add real-time alerts. Store all history ourselves.

| Need | Source | Works on BSP credit line? |
|---|---|---|
| Template status/category/quality | poll `message_templates` + webhooks | yes |
| Upcoming recategorization | poll `correct_category` + `template_category_update` | yes |
| Volume by category/type/country | `pricing_analytics` VOLUME | yes |
| Cost | `pricing_analytics` COST | **no** -> compute from volume x rate card |
| Per-template sent/delivered/read/click | `template_analytics` (needs opt-in, not EU/JP) | yes (no COST) |
| Phone quality / limits | poll phone numbers + `phone_number_quality_update`, `business_capability_update`, `account_alerts` | yes |
| Account bans/violations | `account_update`, `account_review_update` | yes |
| Per-message status + pricing | `messages` webhook | only if our app gets statuses [UNCERTAIN] |

### Mode A: Polling-only (MVP default, lowest friction)
Token: client's own System User token (client-owned app). Only `whatsapp_business_management`. No webhook setup.
Freshness: 15-60 min for templates, 1-3 h for analytics.
User steps:
1. Open Meta Business Suite > Settings (https://business.facebook.com/settings). Must be portfolio admin.
2. Accounts > Apps: create (or pick) a Meta app of type Business with WhatsApp use case at https://developers.facebook.com/apps (owned by your portfolio). No App Review needed.
3. Users > System users > Add > role Admin (simplest) or Employee.
4. If Employee: Assign assets -> select **both** the WhatsApp account and the Messaging account used by your BSP (Full or Partial control). Also assign the app with Manage app.
5. Generate token: choose the app, expiration **Never**, permission `whatsapp_business_management` (add `whatsapp_business_messaging` only if you plan Mode B).
6. Paste token + WABA (Messaging account) ID into Watchdog. Watchdog verifies with `debug_token` and test calls (templates, pricing_analytics VOLUME).
7. Optional: allow Watchdog to enable template analytics (`is_enabled_for_insights=true`) - explain it is permanent.
Watchdog checks: if cost returns "Cost not available" -> mark "BSP credit line, cost estimated".

### Mode B: Direct webhook mode (BYO app, real-time)
Everything in Mode A, plus:
1. Use a **dedicated app** for Watchdog (not the app the BSP uses; usually customer has none). Need App Secret for signature check (`X-Hub-Signature-256`).
2. App Dashboard > WhatsApp > Configuration: set Callback URL = Watchdog URL (per-customer path), Verify token = value Watchdog shows. Subscribe fields: `message_template_status_update`, `message_template_quality_update`, `template_category_update`, `phone_number_quality_update`, `account_update`, `account_alerts`, `account_review_update`, `business_capability_update`, `security`, optionally `messages`.
3. Switch app to **Live** mode (needs privacy policy URL; Watchdog can provide one).
4. Paste App Secret into Watchdog. Watchdog calls `POST /<WABA_ID>/subscribed_apps` with the token (adds our app next to the BSP's app; does **not** affect BSP webhooks).
5. Watchdog confirms via `GET /<WABA_ID>/subscribed_apps` that both apps are listed.
Notes: do NOT touch the BSP app or its override. Template/account webhooks cannot use override, so the app default URL must be Watchdog. Validate live whether BSP-sent statuses reach our app.

### Mode C: Tech Provider mode (later, 1-click)
Our side: business verification, App Review (Advanced access `whatsapp_business_management`, maybe `whatsapp_business_messaging`), Access Verification, Facebook Login for Business config, privacy policy, data deletion. Before verification: max 10 new accounts / 7 days.
User steps (target):
1. Click "Connect WhatsApp" -> Meta login -> select business portfolio and WhatsApp account -> grant permissions.
2. (Because ES creates a new per-partner Messaging account) additionally share the BSP-used Messaging account + WhatsApp account with Watchdog's portfolio ID: Business Suite > Settings > Accounts > Messaging accounts > account > Assign partner > enter our portfolio ID > grant view/analytics permissions. Repeat for WhatsApp accounts.
3. Watchdog subscribes its app and starts polling.
Blockers: Messaging account partner-share max 2; BSP credit-line accounts likely not shareable; BSP-owned Messaging accounts not shareable by client. Re-evaluate in H1 2027 (Phase 2: new ES settings + split permissions).

### Recommendation
1. Ship **Mode A** first (works for all BSPs, 10-min setup, guide above).
2. Offer **Mode B** as "real-time alerts" upgrade for technical users.
3. Start business verification + App Review now (cheap, ~days), test Mode C with friendly users; adopt broadly only after Phase 2 clarifies existing-Messaging-account onboarding.
4. Build a rate-card table (by country, category, tier, currency) to estimate cost when COST is hidden.

---

## 8. Open questions to test live (priority)
1. Does a second subscribed app receive `statuses` (with `pricing`) for messages sent by the BSP app? (Doc hints: no.)
2. Who owns ES-created Messaging accounts for Wati/AiSensy/Gupshup/360dialog customers after the 2026 migration? Can client system user see templates + analytics?
3. Real latency of `pricing_analytics` HALF_HOUR / DAILY data.
4. Can a BSP credit-line Messaging account be shared with a 2nd partner (us)?
5. Will App Review approve `whatsapp_business_management`-only for a monitoring use case?
6. Max number of apps subscribed per WABA.
