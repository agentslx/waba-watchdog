// Rows of the Subprocessors and Cookie Policy tables. Company and cookie names are
// not translated, so they live here; purpose, data, location and duration are in
// messages/legal (subprocessors.items.<id>, cookieItems.<id>).
// Keep in sync with the stack in docs/design.md and with LEGAL_REVIEW.md.
import { LEGAL_VALUES } from "./legal-config.ts";

export interface Subprocessor {
  id: "aws" | "ses" | "google" | "cloudflare" | "paddle" | "llm" | "sentry" | "ga" | "posthog" | "clarity";
  name: string;
  /** Provider's privacy page. */
  url?: string;
}

export const SUBPROCESSORS: readonly Subprocessor[] = [
  { id: "aws", name: "Amazon Web Services, Inc.", url: "https://aws.amazon.com/privacy/" },
  { id: "ses", name: "Amazon Web Services, Inc. (Amazon SES)", url: "https://aws.amazon.com/privacy/" },
  // Optional "Continue with Google" (ticket 44): we receive email, email_verified and the Google account id (sub).
  { id: "google", name: "Google LLC (Sign in with Google)", url: "https://policies.google.com/privacy" },
  { id: "cloudflare", name: "Cloudflare, Inc.", url: "https://www.cloudflare.com/privacypolicy/" },
  { id: "paddle", name: "Paddle.com Market Ltd", url: "https://www.paddle.com/legal/privacy" },
  { id: "llm", name: LEGAL_VALUES.LLM_PROVIDER },
  { id: "sentry", name: "Functional Software, Inc. (Sentry)", url: "https://sentry.io/privacy/" },
  { id: "ga", name: "Google LLC (Google Analytics)", url: "https://policies.google.com/privacy" },
  { id: "posthog", name: "PostHog, Inc.", url: "https://posthog.com/privacy" },
  { id: "clarity", name: "Microsoft Corporation (Clarity)", url: "https://privacy.microsoft.com/privacystatement" },
];

export interface CookieRow {
  id: "consent" | "session" | "oidc" | "paddle" | "ga" | "gaSession" | "posthog" | "clck" | "clsk" | "muid" | "clarityOther";
  /** Cookie or storage key name as set in the browser. */
  name: string;
  provider: string;
  category: "necessary" | "analytics";
}

export const COOKIES: readonly CookieRow[] = [
  // localStorage key, not a cookie: CONSENT_STORAGE_KEY in @waba/analytics (kept CONSENT_MAX_AGE_DAYS).
  { id: "consent", name: "waba_consent", provider: "WABA Watchdog", category: "necessary" },
  // Refresh cookie of our own sign-in (backend `auth` Lambda): HttpOnly, Path=/auth.
  { id: "session", name: "waba_refresh", provider: "WABA Watchdog", category: "necessary" },
  // Google sign-in state (ticket 44): HttpOnly, Path=/auth/oidc, 10 min, login-CSRF check on the callback.
  { id: "oidc", name: "waba_oidc", provider: "WABA Watchdog", category: "necessary" },
  { id: "paddle", name: "paddle_*", provider: "Paddle", category: "necessary" },
  // Lifetimes: GA4 support.google.com/analytics/answer/11397207, PostHog posthog.com/docs/libraries/js/persistence,
  // Clarity learn.microsoft.com/clarity/setup-and-installation/clarity-cookies.
  { id: "ga", name: "_ga", provider: "Google Analytics", category: "analytics" },
  { id: "gaSession", name: "_ga_*", provider: "Google Analytics", category: "analytics" },
  { id: "posthog", name: "ph_*", provider: "PostHog", category: "analytics" },
  { id: "clck", name: "_clck", provider: "Microsoft Clarity", category: "analytics" },
  { id: "clsk", name: "_clsk", provider: "Microsoft Clarity", category: "analytics" },
  { id: "muid", name: "MUID", provider: "Microsoft Clarity", category: "analytics" },
  { id: "clarityOther", name: "CLID, ANONCHK, MR, SM", provider: "Microsoft Clarity", category: "analytics" },
];
