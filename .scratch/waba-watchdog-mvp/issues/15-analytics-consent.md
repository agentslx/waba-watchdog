# 15 — Analytics package and consent banner

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Landing and app load GA4, PostHog and Microsoft Clarity only after consent (Google Consent Mode v2), Search Console is verified, and the main funnel (sign-up → connect WABA → first Alert) is tracked.

**Blocked by:** 13, 07

**Status:** ready-for-agent

- [ ] Shared analytics package with one interface; providers configured by env
- [ ] Consent banner in all locales; nothing loads before consent; choice stored and changeable
- [ ] Funnel events defined and emitted from the app
- [ ] Search Console verification tag on landing
- [ ] Tests: no analytics network calls before consent
