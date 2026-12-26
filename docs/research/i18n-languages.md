# i18n: which UI languages to support

Researched 2026-12-26. Defaults already chosen: en, es, vi, zh-CN, ja, ko.

## Method

Each candidate language gets a score on three signals:
1. **Market size**: WhatsApp users by country, plus whether Meta lists the country as its own market on the rate card. Meta only breaks out a country when it has enough API volume, so a standalone listing is a reasonable proxy for API spend.
2. **Need for a local UI**: EF English Proficiency Index (EPI) 2026 band. Low or very low English means buyers want a native UI. High or very high English means many buyers will use the English UI anyway.
3. **Build cost**: RTL, fonts, plural rules, text length.

Limit: no public source gives WhatsApp Business **API** spend by country. Meta and the BSPs do not publish it. Rate-card structure, local billing currencies and user counts are used as proxies.

## Key data

**WhatsApp users, 2024** (World Population Review, which cites Mobilesquared): India 854M, Brazil 148M, Indonesia 112M, US 98M, Philippines 88M, Mexico 77M, Russia 67M, Turkey 60M, Egypt 56M, Pakistan 52M.

**Meta rate card, Oct 2026**: 39 standalone countries. These include Argentina, Brazil, Chile, Colombia, Egypt, France, Germany, Hong Kong, India, Indonesia, Israel, Iraq, Italy, Kuwait, Malaysia, Mexico, Morocco, Netherlands, Nigeria, Oman, Pakistan, Peru, Poland, Qatar, Russia, Saudi Arabia, Singapore, Spain, Turkey, UAE and the UK.
- Local billing currencies show where Meta itself is investing: INR (Jan 2026), BRL (Jul 2026), IDR (rate changes Jan 2027).
- Japan, Vietnam and Australia sit in the "Rest of Asia Pacific" group. Korea and China are not broken out at all.

**EF EPI 2026 (rank and band)**:

| Band | Countries |
|---|---|
| Very high | Germany #4 |
| High | Nigeria #21, Malaysia #23, Philippines #25, Argentina #26 |
| Moderate | Italy #31, Spain #33, France #36, Israel #40, Russia #49, Korea #50 |
| Low | Vietnam #62, Turkey #66, UAE #67, Colombia #68, India #69, Brazil #73, Indonesia #73, China #75, Egypt #83, Japan #86 |
| Very low | Mexico #96, Saudi Arabia #107, Thailand #107 |

## Ranked recommendation (beyond the defaults)

| # | Language | Locale | Key markets | Rationale | Tier |
|---|---|---|---|---|---|
| 1 | Portuguese (Brazil) | `pt-BR` | Brazil (also Portugal, Angola, Mozambique) | Second-largest WhatsApp market (148M users). WhatsApp is the default channel for Brazilian commerce. Standalone rate-card market with BRL billing since Jul 2026. EPI low. Many SMBs and n8n/Make agencies. | **Launch** |
| 2 | Indonesian | `id` | Indonesia (Malaysian readers can mostly follow it) | 112M users. Standalone market, IDR price changes Jan 2027. EPI low. Big SMB e-commerce and social-commerce base. Latin script, cheap to add. | **Launch** |
| 3 | Turkish | `tr` | Turkey | 60M users. Standalone market, rates changed Apr 2026. EPI low. Strong e-commerce and logistics sectors. Latin script, but watch for the dotted/dotless i bug (see notes). | **Soon** |
| 4 | Arabic | `ar` | Saudi Arabia, UAE, Egypt, Iraq, Kuwait, Qatar, Oman, Morocco (+ Rest of Middle East) | Nine standalone Arabic-speaking markets on the rate card, more than any other language. Gulf buyers have high willingness to pay. Saudi EPI is very low and Egypt low. Most expensive language to add because it needs RTL. Gulf B2B buyers often accept English, but Egypt and Saudi SMBs prefer Arabic. | **Soon** (do the RTL groundwork early) |
| 5 | German | `de` | Germany, Austria, Switzerland | Standalone market and high willingness to pay. English is very high (EPI #4), but DACH SMBs (clinics, retailers) strongly prefer a German UI and expect GDPR wording in German. German strings are about 30% longer, so layouts must handle long text. | **Soon** |
| 6 | French | `fr` | France, Morocco, Francophone West/Central Africa, Belgium, Quebec | France is standalone and its marketing rate changed Jan 2026. Morocco is standalone from Oct 2026. EPI moderate. One translation covers many "Rest of Africa" markets. | **Soon** |
| 7 | Italian | `it` | Italy | Standalone market. WhatsApp is very popular for SMB commerce. Marketing rates rose Jul 2026, which makes the spend tracking feature useful there. EPI moderate. | **Later** (move up if signups arrive) |
| 8 | Hindi | `hi` | India | Largest market by far (854M users, INR billing). But Indian B2B SaaS buyers, agencies and BSP staff work almost entirely in English UIs, so Hindi brings little conversion lift. Better to localize currency (INR) and number format (`en-IN` lakh/crore grouping). | **Later** (do `en-IN` formatting now) |
| 9 | Russian | `ru` | Russia, Kazakhstan, Ukraine (partly), Central Asia | 67M users, standalone. Russia has restricted WhatsApp and Meta, and sanctions make card payments hard. Russian also serves Kazakhstan, standalone from Oct 2026. Hard to monetize. | **Later / skip** |
| 10 | Traditional Chinese | `zh-HK` / `zh-TW` | Hong Kong, Macau (Taiwan uses LINE) | Hong Kong standalone from Jul 2026, and WhatsApp is dominant there. Mostly a conversion from zh-CN. | **Later** |
| 11 | Thai | `th` | Thailand | EPI very low, but LINE dominates in Thailand and WhatsApp is weak. Thai script needs line-breaking via ICU or `Intl.Segmenter`. | **Later** |
| 12 | Hebrew | `he` | Israel | Standalone, EPI moderate, small market. Reuses the RTL work done for Arabic. | **Later** |
| — | Malay, Filipino, Urdu, Dutch, Polish | `ms`, `fil`, `ur`, `nl`, `pl` | MY, PH, PK, NL, PL | Business users in these markets mostly use English (MY, PH, NL, PL have high English; PK business runs in English). Low lift. | Skip for now |

Spanish (already a default) covers Mexico, Colombia, Argentina, Chile, Peru, Spain and the rest of Latin America: 7 standalone rate-card markets plus a regional group. Use neutral Latin American Spanish (`es-419`) as the base, because most of the volume is in Latin America, not Spain.

## Sanity check on the defaults (honest)

- **zh-CN: keep, but for a niche.** WhatsApp is blocked in mainland China, where WeChat/Weixin dominates. The real audience is Chinese exporters, cross-border e-commerce sellers and factories selling to LatAm, MEA and SEA, which use WhatsApp Business heavily with overseas buyers. That is a real buyer group for template, spend and quality monitoring, but small for a v1. China is not a rate-card market because recipients are abroad, so spend shows up under the destination countries.
- **ja: weak.** LINE reaches 92.6% of Japan's internet users (DataReportal 2026), and Japan is just part of "Rest of Asia Pacific". Few Japanese businesses run WABA. Low English (EPI #86) means Japanese buyers do need a native UI, but there are few of them. Suggest moving ja to "later", or keeping it only if a Japanese partner or customer asks.
- **ko: weakest.** KakaoTalk has about 90% market share in Korea and 93% of the population uses it. Korean businesses message through Kakao's AlimTalk, not WhatsApp. English is moderate (EPI #50). Suggest dropping ko from launch.
- **vi:** Zalo dominates in Vietnam domestically and WhatsApp is minor. Keep vi only if it is the team's own market or a go-to-market choice. It is not a WhatsApp-demand language.

**If launch scope is limited, the strongest set by demand is:** en, es (es-419), pt-BR, id, plus zh-CN for exporters. Then tr, ar, de, fr.

## Implementation notes

- **RTL (ar, he; fa/ur if ever added):**
  - Set `dir="rtl"` on `<html>` per locale.
  - Use CSS logical properties everywhere (`margin-inline-start`, `padding-inline-end`, `inset-inline-start`) from day one. Tailwind supports `ms-*`/`me-*`/`ps-*` and the `rtl:` variant.
  - Mirror directional icons (arrows, chevrons) but not logos or charts' time axes. Time-series charts usually keep left-to-right time in Arabic UIs; check with native users.
  - Phone numbers, template names, WABA IDs and code must stay LTR inside RTL text. Wrap them in `<bdi>` or use `unicode-bidi: isolate`.
  - Arabic needs a proper font such as Noto Sans Arabic or IBM Plex Sans Arabic, with a larger line-height.
  - Use `Intl.NumberFormat`. The `ar-SA` locale defaults to Arabic-Indic digits; decide whether to use `-u-nu-latn`. Gulf B2B usually prefers Latin digits.
  - Arabic has 6 plural forms; use ICU MessageFormat.
- **Plurals and formatting:** use ICU MessageFormat (e.g. FormatJS or i18next-icu). Russian and Arabic plural rules break naive `count === 1` code. Format all money with `Intl.NumberFormat` using the account currency. Meta now bills in USD, INR, BRL, IDR and others.
- **Turkish:** `toUpperCase()` and `toLowerCase()` turn `i` into `I` instead of `İ`. Use `toLocaleUpperCase('tr')`, and never compare locale-cased strings in logic.
- **Text length:** German and Russian run about 30–40% longer than English. Avoid fixed-width buttons and table headers.
- **CJK and Thai:** keep the system font stack plus Noto CJK fallbacks, and do not self-host full CJK fonts (each is several MB). Thai and Japanese need `Intl.Segmenter` or CSS `word-break: auto-phrase` for line-breaking.
- **Meta terms:** keep Meta's own terms ("Utility", "Marketing", "Authentication", "Quality rating") in English or in Meta's official localized form, because users match them against WhatsApp Manager. Meta localizes WhatsApp Manager, so copy its glossary per language.

## Sources

- Meta, WhatsApp Business Platform pricing (rate-card markets, pricing changes 2025–2027): https://developers.facebook.com/docs/whatsapp/pricing
- World Population Review, WhatsApp Users by Country (2024 data, citing Mobilesquared and Verloop): https://worldpopulationreview.com/country-rankings/whatsapp-users-by-country
- EF English Proficiency Index 2026: https://www.ef.com/wwen/epi/ and the summary table at https://en.wikipedia.org/wiki/EF_English_Proficiency_Index
- DataReportal, Digital 2026 Japan (LINE reach 92.6%): https://datareportal.com/reports/digital-2026-japan
- DataReportal, Digital 2026 Global Overview (WeChat preference is 99% China-based; WhatsApp 54% monthly use worldwide): https://datareportal.com/reports/digital-2026-global-overview-report
- Wikipedia, KakaoTalk (about 90% share, 93% population usage): https://en.wikipedia.org/wiki/KakaoTalk
- Wikipedia, WhatsApp (3B MAU May 2025, about 200M Business app users 2023, China ban): https://en.wikipedia.org/wiki/WhatsApp
- Not verified with a primary source in this pass (from background knowledge, so treat with care):
  - Russia's restrictions on WhatsApp (2025)
  - Zalo dominance in Vietnam and LINE dominance in Thailand and Taiwan
  - Chinese exporters' heavy use of WhatsApp
