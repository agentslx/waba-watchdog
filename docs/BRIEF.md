# WABA Watchdog — Product Brief (MVP)

## Problem
Businesses and automation agencies running the **Meta WhatsApp Business Cloud API** suffer from silent template reclassifications: Meta's AI periodically switches approved **Utility** templates to **Marketing** (increasing message costs 3x–10x and triggering anti-spam delivery caps via error `131049`). Most teams only notice when the monthly bill spikes.

## Target User (MVP)
Solo devs, n8n/Make builders, and agencies managing one or more direct WhatsApp Cloud API accounts (WABAs).

## MVP Capabilities
1. **Multi-WABA Connection (No Meta App Review yet):** Users connect their own WABA(s) directly (e.g., bringing their own Meta System User Token, App Secret, and pointing their Meta webhook to our backend).
2. **Reclassification Early Warning:** Detect both 24-hour advance warnings and upcoming monthly category changes (`UTILITY` -> `MARKETING`) across all templates.
3. **Real-Time Spend & Delivery Tracking:** Estimate USD spend from live message statuses, track phone number quality drops (`GREEN`/`YELLOW`/`RED`), and detect frequency-cap delivery errors (`131049`).
4. **Alerts:** Notify users (Slack, Telegram, Discord, or email) on template reclassification warnings/changes, `131049` spikes, quality drops, or daily budget thresholds.
5. **Dashboard:** Simple web UI to manage connected WABAs, view flagged templates, see estimated spend breakdowns, and review alert history.

## Hard Constraints (Decided)
- **Frontend:** Next.js.
- **Backend:** Rust, deployed **serverless**.
- **Infrastructure Cost:** 100% serverless with **$0/month fixed cost** (scale-to-zero / always-free tiers across compute, database, cron, and hosting).

## Meta Cloud API Domain Facts & Gotchas
*(Pure API behavior — not design mandates)*
- **Webhook Security:** Meta signs `POST` webhooks with `X-Hub-Signature-256` (HMAC-SHA256 over the raw request body). `GET` verification expects `hub.challenge` echoed back when `hub.verify_token` matches.
- **Webhook `template_category_update`:**
  - *24h advance warning:* `new_category` holds the **current** category; `correct_category` holds the **upcoming** category.
  - *Completed change:* `previous_category` is sometimes omitted; rely on stored template state to detect diffs.
  - `message_template_id` can exceed 53-bit JS safe integer limits.
- **Webhook `messages` (`statuses[]`):**
  - Meta retries webhooks and can deliver statuses (`sent`, `delivered`, `read`, `failed`) out of order or duplicate them.
  - `pricing` (`billable`, `category`) may appear on `sent`, `delivered`, or `read`, and `read` can arrive without `delivered`. Billing only applies once per actually delivered/read billable message (never on `sent` -> `failed`).
  - Marketing frequency cap failures return `status: "failed"` with error code `131049`.
- **Pricing Rules (Post-Oct 1, 2026):**
  - Meta webhooks do not include USD amounts; cost must be calculated from `recipient_id` country code + `pricing.category` against Meta's country rate card.
  - Billing is per delivered message. Utility messages are billed even inside the 24h customer service window.
  - Service messages have **1,000 free delivered messages per calendar month per `phone_number_id`**; beyond that, they are billed at the country's Utility rate.
- **Graph API Polling Endpoints:**
  - `GET /{WABA_ID}/message_templates?fields=id,name,language,status,category,correct_category` (catches scheduled start-of-month changes via `correct_category`).
  - `GET /{WABA_ID}/phone_numbers?fields=id,display_phone_number,quality_rating,messaging_limit_tier`.