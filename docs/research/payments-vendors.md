# Payments vendors for WABA Watchdog (solo founder in Vietnam)

Researched: 2026-12-26. Sources are official docs/pricing pages fetched on this date unless marked.
Legend: **[V]** = verified on primary source today. **[U]** = uncertain / not confirmed, ask vendor.
Note: web search was not available during this research, so **community reports (Reddit, IndieHackers, X) were NOT checked**. Every "risk" below comes from vendor docs, not user stories.

## TL;DR

- **Stripe direct: not possible.** Vietnam is not on Stripe's country list [V] https://stripe.com/global
- **Stripe Managed Payments (Stripe's own MoR): not possible.** It only accepts businesses in US/CA/EU/UK/CH/NO/AU/HK/JP/SG [V] https://docs.stripe.com/payments/managed-payments/eligibility
- **Lemon Squeezy: dead end.** No new sign-ups. Shuts down **2027-03-31**. Existing merchants move to Stripe Managed Payments, but unsupported countries (incl. VN) cannot move [V] https://www.lemonsqueezy.com/
- **Paddle: OK as primary.** VN is not on the blocked list. Individuals/sole traders are accepted (no business docs). Payout by wire (USD) or Payoneer. Billing features are the most complete of all options.
- **Backup MoR: Creem (cheapest fee) or Dodo Payments.** Both accept VN, both accept individuals (Dodo confirmed; Creem likely).
- **Stripe Atlas: breaks the $0/month rule.** About $500 setup, then at least about $500/yr fixed (registered agent + Delaware tax), plus IRS Form 5472 filing with a $25,000 penalty if missed.
- **VND payers: payOS or SePay** (bank transfer via VietQR + webhook). Neither does real auto-recurring card billing. Use them for manual "pay per period" renewals.

## 1. Paddle (tentative choice)

| Item | Finding | Source |
|---|---|---|
| VN seller accepted? | Yes. VN is not on the unsupported list (list "subject to change"). [V] | https://www.paddle.com/help/start/intro-to-paddle/which-countries-are-supported-by-paddle |
| Individual, no company? | Yes. "Business identification is not required for individuals or sole traders." [V] Identity check via Sumsub (gov ID + proof of address, maybe a liveness video). Usually instant, manual 1-3 business days. [V] | https://www.paddle.com/help/start/account-verification/what-is-business-verification , https://www.paddle.com/help/start/account-verification/what-is-identity-verification |
| Fees | 5% + $0.50 per checkout transaction. No monthly fee. Under-$10 products can ask for custom pricing. [V] | https://www.paddle.com/pricing |
| Payout methods | Wire transfer or Payoneer only (no PayPal listed). Wise-type accounts OK if they give SWIFT/IBAN. [V] | https://www.paddle.com/help/manage/get-paid/when-and-how-do-i-get-paid |
| Payout schedule / threshold | Monthly. Balance checked on the 1st, sent by the 15th. Threshold you choose: $100 to $100,000. Below threshold rolls over. [V] | same |
| Payout currencies | 13: AUD, GBP, CAD, CNY, CZK, DKK, EUR, HUF, PLN, ZAR, SEK, CHF, USD. **No VND**, so VN = USD by SWIFT. [V] | https://www.paddle.com/help/manage/get-paid/can-i-be-paid-in-my-local-currency |
| Payout fees | Free only for local rails (ACH/SEPA/GBP/CAD/AUD). Other cases go by SWIFT: **$15 wire fee per payout**, plus intermediary/receiving bank fees. FX margin up to 1.5% if payout currency differs from balance currency. Payoneer: Payoneer's own fees. [V] | https://www.paddle.com/help/manage/get-paid/is-there-a-fee-taken-for-payouts |
| Approval (domain review) | Live HTTPS site with: product description, pricing (screenshot OK if not ready), features, Terms, Refund Policy, Privacy Policy reachable from navigation, business name in T&Cs (sole proprietor: legal name preferred). Each checkout domain/subdomain approved separately. Sandbox needs no approval. [V] | https://www.paddle.com/help/start/account-verification/what-is-domain-verification |
| Subscription features | Recurring prices with flexible cycles; per-seat via quantity; add-ons; free trials (card required), paid trials, cardless trials (early access); proration to the minute; pause/resume; dunning + Paddle Retain; discounts (%, flat, flat per seat; once/N periods/forever; codes, limits, expiry); localized pricing (auto FX + per-country price overrides); hosted customer portal with cancel flow; webhooks. 30+ currencies, 200+ markets. [V] | https://developer.paddle.com/get-started/how-paddle-works/saas/ , https://developer.paddle.com/concepts/subscriptions/trials/ , https://developer.paddle.com/build/products/offer-localized-pricing/ |
| Usage-based billing | **Early access only** (sandbox; live needs waitlist). Workaround: custom line items / credit packs. All items in a subscription must share the billing period (no monthly add-on on yearly plan). [V] | same docs (via Paddle docs search) |
| Tax | Paddle is MoR: collects/remits sales tax, VAT, GST; handles fraud, chargebacks, buyer support. [V] | https://www.paddle.com/pricing |

Paddle cost example, $20/mo plan: fee $1.50 (7.5%). Payout to VN bank in USD: $15 SWIFT per payout + VN bank receive fee (often small %, [U]). Tip: set threshold high (for example $500-$1,000) so the $15 is paid less often, or use Payoneer and compare fees.

## 2. Comparison table

| Vendor | Accepts VN seller? | MoR? | Fees (intl card, subscription) | Payout to VN | Subscription features | Main risks |
|---|---|---|---|---|---|---|
| **Paddle** | Yes, individuals OK [V] | Yes | 5% + $0.50, $0 monthly [V] | USD SWIFT ($15 per payout) or Payoneer; monthly; min $100 [V] | Most complete: trials, seats, discounts, localized prices, portal, webhooks. Usage billing still early access [V] | Higher % on small tickets. Monthly payout only. Account review / risk holds possible ([U], no community check) |
| **Creem** | Yes, VN listed, no restriction flag [V]. Individuals: form asks "individual name and/or business entity name", so likely yes [U] | Yes [V] | 3.9% + $0.40, "no international card fees", $0 monthly [V] | Bank transfer (partner = Wise), 1st and 15th of month. Fee: **max(7 USD/EUR, 1% of payout)** [V]. Crypto/USDC also offered [V] | Subscriptions, usage-based, meters, credit wallets, multi-currency, webhooks, revenue split [V]. Trials/seats/portal: [U] | Younger, smaller company. Needs own domain (no vercel.app), branded support email, in-app cancel [V] |
| **Dodo Payments** | Yes, VN listed; individuals OK (gov ID from listed country) [V] | Yes | 4% + $0.40 base, **+1.5% intl, +0.5% subscription** = ~6% + $0.40 [V]. Refund $1, dispute $30 [V] | SWIFT in USD (wire fee deducted) or Payoneer (no fee where local details) [V]. $5 per payout under $1,000 [V]. Min $100 (can lower to $50), twice monthly [V] | Subscriptions, add-ons, usage-based, customer portal, webhooks [V, from doc index] | Higher effective % than Creem. Bank name must exactly match KYC name [V] |
| **Polar.sh** | Yes, VN in payout country list [V]. Individual depends on Stripe Connect Express rules for VN [U]; Stripe Global Payouts lists VN individual recipients (VND or USD wire) [V] | Yes | Starter: 5% + $0.50, **+1.5% non-US cards** [V]. Paid plans $20-$400/mo cut % (breaks $0/mo rule) | Via Stripe Connect Express: **$2/month with payouts + 0.25% + $0.25 per payout + FX up to 1%** [V] | Subscriptions, trials, seats, discounts, customer portal, usage meters, webhooks (known from Polar docs, not re-checked today [U]) | Highest fee for non-US buyers. Chargeback limit 0.4%; must answer support within 48h; payouts held during reviews [V] |
| **Lemon Squeezy** | Listed VN for bank payouts, but **no new sign-ups; shutdown 2027-03-31** [V] | Yes (until shutdown) | 5% + $0.50 + extras | n/a | n/a | **Not an option.** |
| **Stripe Managed Payments** | **No** (VN not eligible) [V] | Yes | n/a | n/a | Stripe Billing | Only usable via US LLC (Atlas). |
| **FastSpring** | "Anywhere in the world" claim; no country list. Quote form asks company name + business email [V]. Individual: [U] | Yes | Custom quote only, no public % [V]. No minimum volume [V] | Not stated on site [U] | Mature subscriptions (not re-checked) [U] | Sales-led, may ignore tiny solo seller. Pricing opaque. |
| **2Checkout (Verifone)** | VN **not** on the 2Sell/2Subscribe excluded list; no full allow list [V]. Individual: [U] | 2Monetize = MoR/reseller; 2Sell/2Subscribe = PSP [V] | Public pricing page did not load; historically ~3.5%+$0.35 (2Sell) to ~6%+$0.60 (2Monetize) [U] | Wire $15 (USD/GBP/EUR) for 2Sell/2Subscribe; PayPal USD (no 2CO fee); Payoneer card USD. Min payout 50 / 100 [V] | 2Subscribe has recurring billing [U] | Old platform, known for slow/strict onboarding [U]. Some plans may have monthly fee [U] |
| **Stripe Atlas (US LLC)** | Yes, non-US founders OK [V] | No (you are merchant; need Stripe Tax + own compliance) unless you add Managed Payments | Stripe ~2.9% + $0.30 + intl/FX extras [U]; Managed Payments extra fee [U] | Stripe payout to US bank; then move money to VN | Full Stripe Billing | **Fixed costs**: $500 setup (incl. 1st yr agent) [V]; agent $100/yr after [V]; Delaware LLC tax **$400/yr due June 1** (late: $200 + 1.5%/mo) [V]; IRS pro forma 1120 + Form 5472 every year, paper/fax only, **$25,000 penalty** if missed [V]; likely accountant fee [U]. EIN takes weeks without SSN [V]. **Breaks $0/month rule.** |

Sources for table:
- Creem: https://www.creem.io/pricing , https://docs.creem.io/merchant-of-record/supported-countries , https://docs.creem.io/merchant-of-record/account-reviews/account-reviews
- Dodo: https://dodopayments.com/pricing , https://docs.dodopayments.com/miscellaneous/accepted-countries-and-territories.md , https://docs.dodopayments.com/features/payouts/payout-structure.md , https://docs.dodopayments.com/miscellaneous/verification-process.md , https://docs.dodopayments.com/features/customer-portal.md
- Polar: https://polar.sh/resources/pricing , https://polar.sh/docs/merchant-of-record/supported-countries , https://polar.sh/docs/merchant-of-record/account-reviews , https://docs.stripe.com/global-payouts/recipient-requirements
- Lemon Squeezy: https://www.lemonsqueezy.com/ , https://www.lemonsqueezy.com/pricing , https://www.lemonsqueezy.com/blog/saying-goodbye-to-lemon-squeezy
- Stripe: https://stripe.com/global , https://docs.stripe.com/payments/managed-payments/eligibility
- FastSpring: https://fastspring.com/pricing/
- 2Checkout: https://docs.2checkout.com/readme.md (payout docs, queried via docs ask endpoint)
- Atlas/US: https://stripe.com/atlas , https://corp.delaware.gov/alt-entitytaxinstructions/ , https://www.irs.gov/instructions/i5472

### Fee example: one $20/month subscription, buyer outside US (fee per charge, before payout fees)

| Vendor | Fee | Net |
|---|---|---|
| Creem | 3.9% + 0.40 = $1.18 | $18.82 |
| Paddle | 5% + 0.50 = $1.50 | $18.50 |
| Dodo | 6% + 0.40 = $1.60 | $18.40 |
| Polar Starter | 6.5% + 0.50 = $1.80 | $18.20 |

For a $200/yr annual plan: Creem $8.20, Paddle $10.50, Dodo $12.40, Polar $13.50.
Payout side at low volume (~$300/month): Paddle $15 SWIFT; Creem $7; Dodo $5 + SWIFT wire fee [U amount]; Polar ~$3. At low volume, payout fees matter as much as the %.

## 3. Local Vietnam option for VND payers

| Option | What it is | Who can register | Fees | Recurring? | Source |
|---|---|---|---|---|---|
| **payOS** (PayOS / Casso) | VietQR bank-transfer gateway; money goes straight to your own bank account; payment link API + webhook (signed) + SDKs + sandbox [V] | Individuals and businesses; "only a CCCD", no business license, ~5 min [V] | Marketed as near-free (bank-sponsored); BIDV-1K free package for business customers until 2026-12-31 [V]. Exact per-tx price not published on pages fetched [U] | **No recurring/subscription in docs** — one payment link per order [V] | https://payos.vn/ , https://payos.vn/docs/ |
| **SePay** | Bank-transfer notification + webhook/API on your own bank account (personal or business) [V] | Personal, household business, enterprise accounts [V] | FREE: 0đ/mo, 50 tx; STARTUP: 120,000đ/mo for 180 tx; overage billed [V] | No auto-debit; you generate QR per invoice and match by webhook [V, by design] | https://sepay.vn/bang-gia.html |
| **VNPay** | Card/ATM/QR gateway | Usually requires registered business (company or household business) + contract [U, page not reachable] | Per-tx % + possibly setup fee [U] | Token/recurring exists for some partners [U] | https://vnpay.vn (pages 404 today) |
| **MoMo Business** | E-wallet gateway | Usually requires business registration [U] | [U] | Auto-debit ("thanh toán định kỳ") exists for partners [U] | https://business.momo.vn/ (no details loaded) |

Advice: for VND payers, do **manual renewal**: send a VietQR invoice (payOS or SePay) each month/year, activate plan on webhook. Offer annual VND plan to cut friction. Note: when you sell directly (not via MoR), **you** are the seller for Vietnam tax purposes (see section 4).
Alternative: just let VN customers pay via Paddle with a card (Paddle is MoR, handles tax) — check if Paddle supports VND display/local methods in VN [U].

## 4. Vietnam-side considerations (high level, not tax advice)

- **Tax residents pay PIT on worldwide income**, wherever paid or received [V] https://taxsummaries.pwc.com/vietnam/individual/taxes-on-personal-income (last reviewed 2026-09-23).
- **New PIT Law** (Law 109/2025/QH15 per Vietnamese sources [U on number]) effective **2026-07-01**; provisions on salary and **business activities apply from 2026-01-01** [V] https://taxsummaries.pwc.com/vietnam/individual/significant-developments
- **Business income of individuals**: PwC says individuals with business income **≤ VND 1 billion/year owe no PIT** on it; above that, tax is either **0.5%-5% of revenue** (by business type) or **15%-20% of net profit** (by revenue band) [V per PwC; exact rate for software/SaaS service and which method applies to you: U]. Note: earlier drafts/news used a VND 500 million threshold — confirm the current number with tax office [U].
- **MoR payouts likely count as business income** (you sell software via a reseller) rather than salary. Paddle invoices you a payout statement monthly; keep these as revenue proof [U on classification — ask a VN tax adviser].
- **Registration / declaration**: everyone with taxable income must register; Vietnamese citizens' tax code = CCCD number. Non-employment income is self-declared per income type; annual return due last day of 4th month after year-end [V] https://taxsummaries.pwc.com/vietnam/individual/tax-administration . Exact form and frequency for individual business income (quarterly/annual): [U].
- **Selling direct to VN customers (payOS/SePay)**: you are the seller → VAT/PIT on revenue and possibly e-invoice duty may apply once you register as business individual/household business [U].
- **Bank receiving USD**: VN banks (Vietcombank, Techcombank, VIB, etc.) accept inbound USD SWIFT to personal accounts; banks may ask for proof of source (e.g., Paddle payout invoice / contract) and usually convert to VND or keep in a USD account; receiving fee often ~0.05%-0.2% with min/max [U — check your bank's fee table]. Payoneer → VN bank withdrawal in VND is a common alternative [U on fees].
- When revenue grows past the threshold or you want B2B invoices (hóa đơn) for VN customers, consider registering a household business (hộ kinh doanh) or a company [U].

## 5. Recommendation

1. **Primary: Paddle.** Only vendor with all of: VN individual accepted [V], mature subscriptions (trials, seats, discounts, per-country prices, portal, webhooks) [V], $0 monthly [V], large/stable MoR (important since Lemon Squeezy just died). Accept the higher % for now.
   - Payout: USD wire to a VN USD account, threshold ~$500+ to amortise $15 SWIFT fee; or test Payoneer.
   - Prepare site before applying: own domain + HTTPS, pricing page, Terms, Privacy, Refund Policy in nav, your legal name in T&Cs.
2. **Backup / cost option: Creem** (lowest %, VN supported). Keep billing code behind an interface so you can switch. Dodo is second backup.
3. **Do not use**: Lemon Squeezy (closing), Stripe direct / Managed Payments (VN not eligible), Stripe Atlas (≥ ~$500/yr fixed + $25k-penalty filing; revisit only at meaningful revenue).
4. **VND customers**: payOS (free, CCCD only) or SePay free tier, manual renewal via QR + webhook. Or simply route them through Paddle card checkout to stay $0 tax work.
5. Talk to a VN tax adviser once revenue starts; keep all payout statements.

## 6. Must verify by contacting vendor (before integration)

**Paddle (sellers@paddle.com / support):**
- Confirm a Vietnam-resident **individual** (no company) can complete onboarding and receive payouts — and whether sole-trader tax ID (MST = CCCD) is needed.
- USD wire to a VN bank: is the $15 SWIFT fee charged? Any intermediary bank deductions? Is Payoneer available for VN and cheaper?
- Is WABA Watchdog (WhatsApp Business API monitoring SaaS) acceptable under AUP — no issue with "Meta/WhatsApp" trademark use in name? [U]
- Usage-based billing early-access status if you plan metered pricing.
- Does Paddle collect and remit tax for buyers in Vietnam and India? Any VN local payment methods?
- Payout hold / reserve policy for new accounts.

**Creem:** individual (no company) allowed for VN? KYC docs? payout to VN bank in USD vs VND, real fee; trials / seat quantity / customer portal support.

**Dodo:** exact SWIFT wire fee for USD to VN; Payoneer for VN; does subscription +0.5% apply to annual plans.

**Polar:** can a VN individual complete Stripe Connect Express onboarding (recipient agreement)? Payout currency for VN (VND vs USD).

**FastSpring / 2Checkout:** do they onboard individual sellers from VN; current fees; any monthly minimum.

**VN bank:** USD inbound fee, documents needed to receive service-export income as an individual, USD account availability.

**VN tax office / adviser:** current revenue exemption threshold (1 billion vs 500 million VND), classification of MoR payouts, declaration form + frequency.
