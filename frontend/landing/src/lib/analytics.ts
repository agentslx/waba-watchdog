// Landing analytics (@saas-template/analytics), configured at build time:
//   PUBLIC_GA4_MEASUREMENT_ID, PUBLIC_POSTHOG_KEY, PUBLIC_POSTHOG_HOST, PUBLIC_CLARITY_PROJECT_ID.
// None set: a no-op. Nothing loads before consent (banner in Layout.astro).
import { getAnalytics } from "@saas-template/analytics";

export function startLandingAnalytics(): void {
  getAnalytics({
    ga4MeasurementId: import.meta.env.PUBLIC_GA4_MEASUREMENT_ID,
    posthogKey: import.meta.env.PUBLIC_POSTHOG_KEY,
    posthogHost: import.meta.env.PUBLIC_POSTHOG_HOST,
    clarityProjectId: import.meta.env.PUBLIC_CLARITY_PROJECT_ID,
    // Marketing pages show no personal or customer data: replays keep the text (inputs stay masked).
    maskAllText: false,
  }).page(location.pathname);
}
