// The one typed list of product analytics events (funnel: sign-up -> onboarding; add the
// product's own activation events here). Props must never carry PII (no email, name, phone
// number); ids are opaque.

export interface AnalyticsEvents {
  /** A verified user reached onboarding with a new Workspace. */
  sign_up_completed: { locale: string };
  /** Onboarding form saved (time zone, Currency, language). */
  onboarding_completed: { locale: string };
}

export type AnalyticsEvent = keyof AnalyticsEvents;

export const ANALYTICS_EVENTS = [
  "sign_up_completed",
  "onboarding_completed",
] as const satisfies readonly AnalyticsEvent[];

export type EventProps = Record<string, string | number | boolean>;
