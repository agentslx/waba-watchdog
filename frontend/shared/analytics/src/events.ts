// The one typed list of product analytics events (funnel: sign-up -> connect WABA -> first Alert).
// Props must never carry PII (no email, name, phone number, WABA id); ids are opaque.

export interface AnalyticsEvents {
  /** A verified user reached onboarding with a new Workspace. */
  sign_up_completed: { locale: string };
  /** Onboarding form saved (time zone, Currency, language). */
  onboarding_completed: { locale: string };
  /** A WABA was connected (emitted by the connect flow, ticket 20/21). */
  waba_connected: { mode: "polling" | "webhook" };
  /** The Workspace received its first Alert (ticket 23). */
  first_alert_received: { alert_type: string };
}

export type AnalyticsEvent = keyof AnalyticsEvents;

export const ANALYTICS_EVENTS = [
  "sign_up_completed",
  "onboarding_completed",
  "waba_connected",
  "first_alert_received",
] as const satisfies readonly AnalyticsEvent[];

export type EventProps = Record<string, string | number | boolean>;
