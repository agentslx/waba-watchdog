// Landing error monitoring (Sentry via @waba/monitoring): errors only, PII
// scrubbed, legitimate interest (not consent-gated). Build-time env:
//   PUBLIC_SENTRY_DSN (unset = off), PUBLIC_SENTRY_ENVIRONMENT, PUBLIC_SENTRY_RELEASE.
import { startMonitoring } from "@waba/monitoring";

export function startLandingMonitoring(): void {
  void startMonitoring({
    dsn: import.meta.env.PUBLIC_SENTRY_DSN,
    environment: import.meta.env.PUBLIC_SENTRY_ENVIRONMENT,
    release: import.meta.env.PUBLIC_SENTRY_RELEASE,
  });
}
