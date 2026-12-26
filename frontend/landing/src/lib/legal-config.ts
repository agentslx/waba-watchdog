// Founder fills these values ONCE; every legal and info page (all locales) reads them.
// Each value is an ICU argument in messages/legal/*.json and messages/landing/*.json,
// so the translated texts never contain a name, an address or an email.
// Until a value is filled, its {PLACEHOLDER} shows on the page so nothing ships blank.
// Lawyer review checklist: frontend/landing/LEGAL_REVIEW.md.

export const LEGAL_VALUES = {
  /** Legal name of the seller as registered (Paddle wants it in the Terms). */
  COMPANY_NAME: "{COMPANY_NAME}",
  /** Registered business address, one line. */
  COMPANY_ADDRESS: "{COMPANY_ADDRESS}",
  /** General, sales and support inbox (also the Contact page mailto links). */
  CONTACT_EMAIL: "{CONTACT_EMAIL}",
  /** Privacy, DPA and data subject requests. May be the same inbox. */
  PRIVACY_EMAIL: "{PRIVACY_EMAIL}",
  /** Law that governs the Terms, e.g. "Singapore" or "England and Wales". */
  GOVERNING_LAW: "{GOVERNING_LAW}",
  /** Courts with jurisdiction, e.g. "Singapore". */
  VENUE: "{VENUE}",
  /** GDPR Art. 27 representative (needed when selling to the EU without an EU entity). */
  EU_REPRESENTATIVE: "{EU_REPRESENTATIVE}",
  /** AWS region(s) where the backend runs, as a location, e.g. "European Union (Frankfurt)". */
  AWS_REGION: "{AWS_REGION}",
  /** LLM provider used through the OpenAI-compatible API (ADR-0007), company name. */
  LLM_PROVIDER: "{LLM_PROVIDER}",
  /** Where that provider processes data, e.g. "United States". */
  LLM_PROVIDER_LOCATION: "{LLM_PROVIDER_LOCATION}",
  /** PostHog Cloud region chosen at sign-up: "United States" or "European Union". */
  POSTHOG_REGION: "{POSTHOG_REGION}",
  /** Money-back window in days. FOUNDER TO CONFIRM (Paddle expects at least 14). */
  REFUND_DAYS: 14,
} as const;

export type LegalValueName = keyof typeof LEGAL_VALUES;

/** Date shown as "Last updated" on every legal page (ISO, UTC). Bump on every text change. */
export const LEGAL_LAST_UPDATED = "2026-12-27";

