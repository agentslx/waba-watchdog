// Error monitoring (Sentry) for app, admin and landing. Errors only: no
// performance tracing, no session replay, no release-health sessions, no
// cookies or storage. Runs under legitimate interest (not consent-gated);
// listed in the Privacy Policy as a processor. PII is scrubbed before send
// (scrub.ts). No DSN = nothing is loaded.
//
// Public build-time env (see each frontend's lib/monitoring.ts):
//   app      NEXT_PUBLIC_SENTRY_DSN, NEXT_PUBLIC_SENTRY_ENVIRONMENT, NEXT_PUBLIC_SENTRY_RELEASE
//   admin    VITE_SENTRY_DSN, VITE_SENTRY_ENVIRONMENT, VITE_SENTRY_RELEASE
//   landing  PUBLIC_SENTRY_DSN, PUBLIC_SENTRY_ENVIRONMENT, PUBLIC_SENTRY_RELEASE
import { scrubBreadcrumb, scrubEvent } from "./scrub.ts";

export { scrubBreadcrumb, scrubEvent, scrubText } from "./scrub.ts";

export interface MonitoringEnv {
  dsn?: string;
  environment?: string;
  release?: string;
}

export interface MonitoringConfig {
  dsn: string;
  environment: string;
  release?: string;
}

const DSN = /^https:\/\/[A-Za-z0-9]+@[A-Za-z0-9.-]+\/\d+$/;

/** Valid config, or undefined (Sentry off) for a missing or malformed DSN. */
export function monitoringConfig(env: MonitoringEnv): MonitoringConfig | undefined {
  const dsn = env.dsn?.trim();
  if (!dsn || !DSN.test(dsn)) return undefined;
  const release = env.release?.trim() || undefined;
  return { dsn, environment: env.environment?.trim() || "local", ...(release ? { release } : {}) };
}

/** Integrations we never run (sessions = release health, no replay/tracing is added). */
const DROPPED_INTEGRATIONS = new Set(["BrowserSession"]);

type SentryModule = typeof import("@sentry/browser");
type InitOptions = Parameters<SentryModule["init"]>[0];

/** The options passed to `Sentry.init` (exported for tests). */
export function sentryOptions(config: MonitoringConfig): NonNullable<InitOptions> {
  return {
    dsn: config.dsn,
    environment: config.environment,
    ...(config.release ? { release: config.release } : {}),
    // Collect no user info, cookies, headers, query params or bodies (scrub.ts is the second net).
    dataCollection: {
      userInfo: false,
      cookies: false,
      httpHeaders: false,
      httpBodies: [],
      urlQueryParams: false,
    },
    // No browserTracingIntegration / replayIntegration: errors only.
    integrations: (defaults) => defaults.filter((i) => !DROPPED_INTEGRATIONS.has(i.name)),
    maxBreadcrumbs: 50,
    beforeSend: (event) => scrubEvent(event),
    beforeBreadcrumb: (breadcrumb) => scrubBreadcrumb(breadcrumb),
  };
}

let sentry: Promise<SentryModule | undefined> | undefined;

/**
 * Starts Sentry once per page (browser only). The SDK is a separate chunk,
 * fetched only when a DSN is configured. Returns whether it started.
 */
export function startMonitoring(
  env: MonitoringEnv,
  load: () => Promise<SentryModule> = () => import("@sentry/browser"),
): Promise<boolean> {
  if (typeof window === "undefined") return Promise.resolve(false);
  const config = monitoringConfig(env);
  if (!config) return Promise.resolve(false);
  sentry ??= load()
    .then((mod) => {
      mod.init(sentryOptions(config));
      return mod;
    })
    .catch(() => undefined);
  return sentry.then((mod) => mod !== undefined);
}

/** Reports a caught error (e.g. from an error boundary). No-op when Sentry is off. */
export function captureError(error: unknown): void {
  void sentry?.then((mod) => mod?.captureException(error));
}

/** Tests only. */
export function resetMonitoringForTests(): void {
  sentry = undefined;
}
