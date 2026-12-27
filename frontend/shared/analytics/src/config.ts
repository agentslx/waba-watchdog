// Providers from public build-time env vars. Unset or malformed ids mean that
// provider is off; none set means analytics is a no-op.
//   app (Next.js)      NEXT_PUBLIC_GA4_MEASUREMENT_ID, NEXT_PUBLIC_POSTHOG_KEY,
//                      NEXT_PUBLIC_POSTHOG_HOST, NEXT_PUBLIC_CLARITY_PROJECT_ID
//   landing (Astro)    same names with the PUBLIC_ prefix
import { type Analytics, type AnalyticsProvider, createAnalytics } from "./analytics.ts";
import { type ConsentStore, getConsentStore } from "./consent.ts";
import { clarityProvider } from "./providers/clarity.ts";
import { ga4Provider } from "./providers/ga4.ts";
import { POSTHOG_DEFAULT_HOST, posthogProvider } from "./providers/posthog.ts";

export interface AnalyticsConfig {
  ga4MeasurementId?: string;
  posthogKey?: string;
  /** https://eu.i.posthog.com (default) or https://us.i.posthog.com, or a reverse proxy. */
  posthogHost?: string;
  clarityProjectId?: string;
  /**
   * Session replay (PostHog, Clarity) masks all page text, default true. Only a
   * site that shows no personal or customer data (landing) turns it off.
   */
  maskAllText?: boolean;
}

const GA4_ID = /^G-[A-Z0-9]{4,20}$/;
const POSTHOG_KEY = /^phc_[A-Za-z0-9]{4,80}$/;
const CLARITY_ID = /^[a-z0-9]{4,20}$/i;

function httpsOrigin(value: string | undefined): string | undefined {
  if (!value?.trim()) return POSTHOG_DEFAULT_HOST;
  try {
    const url = new URL(value.trim());
    return url.protocol === "https:" ? url.href.replace(/\/+$/, "") : undefined;
  } catch {
    return undefined;
  }
}

export function providersFromConfig(config: AnalyticsConfig): AnalyticsProvider[] {
  const providers: AnalyticsProvider[] = [];
  const ga4 = config.ga4MeasurementId?.trim();
  if (ga4 && GA4_ID.test(ga4)) providers.push(ga4Provider(ga4));
  const phKey = config.posthogKey?.trim();
  const phHost = httpsOrigin(config.posthogHost);
  if (phKey && POSTHOG_KEY.test(phKey) && phHost) providers.push(posthogProvider({ apiKey: phKey, host: phHost, maskAllText: config.maskAllText }));
  const clarity = config.clarityProjectId?.trim();
  if (clarity && CLARITY_ID.test(clarity)) providers.push(clarityProvider(clarity, { maskAllText: config.maskAllText }));
  return providers;
}

let pageAnalytics: Analytics | undefined;

/** The page's analytics, created once. A no-op outside the browser or with no provider. */
export function getAnalytics(config: AnalyticsConfig, consent: ConsentStore = getConsentStore()): Analytics {
  if (typeof window === "undefined") return createAnalytics({ providers: [], consent });
  pageAnalytics ??= createAnalytics({ providers: providersFromConfig(config), consent });
  return pageAnalytics;
}
