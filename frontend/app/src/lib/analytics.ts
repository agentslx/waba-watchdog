// Product analytics for the app (@waba/analytics). Providers come from build-time env:
//   NEXT_PUBLIC_GA4_MEASUREMENT_ID, NEXT_PUBLIC_POSTHOG_KEY, NEXT_PUBLIC_POSTHOG_HOST,
//   NEXT_PUBLIC_CLARITY_PROJECT_ID. None set: a no-op. Nothing runs before consent.
// Funnel events (typed list in @waba/analytics/events): sign_up_completed,
// onboarding_completed, waba_connected, first_alert_received.
import { type Analytics, type AnalyticsEvent, type AnalyticsEvents, getAnalytics } from "@waba/analytics";

// Each NEXT_PUBLIC_* must be referenced literally for Next.js to inline it.
const ANALYTICS_CONFIG = {
  ga4MeasurementId: process.env.NEXT_PUBLIC_GA4_MEASUREMENT_ID,
  posthogKey: process.env.NEXT_PUBLIC_POSTHOG_KEY,
  posthogHost: process.env.NEXT_PUBLIC_POSTHOG_HOST,
  clarityProjectId: process.env.NEXT_PUBLIC_CLARITY_PROJECT_ID,
};

export const analytics = (): Analytics => getAnalytics(ANALYTICS_CONFIG);

export function track<E extends AnalyticsEvent>(event: E, props: AnalyticsEvents[E]): void {
  analytics().track(event, props);
}

const signUpsSeen = new Set<string>();

/** Once per user and page load: the user reached onboarding with a fresh Workspace. */
export function trackSignUpCompleted(userId: string, locale: string): void {
  if (signUpsSeen.has(userId)) return;
  signUpsSeen.add(userId);
  track("sign_up_completed", { locale });
}

/** Placeholder: call from the connect-WABA flow (tickets 20/21) once a WABA is connected. */
export const trackWabaConnected = (mode: AnalyticsEvents["waba_connected"]["mode"]) => track("waba_connected", { mode });

/** Placeholder: call when the Workspace's first Alert arrives (ticket 23). */
export const trackFirstAlertReceived = (alertType: string) => track("first_alert_received", { alert_type: alertType });
