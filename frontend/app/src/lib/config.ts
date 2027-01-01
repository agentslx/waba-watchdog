// Build-time app config (NEXT_PUBLIC_* is inlined by Next.js at build time).
//
// Auth mode (NEXT_PUBLIC_AUTH_MODE):
//   email (default)   own email-code login against the `auth` Lambda (docs/runbooks/auth.md)
//   dev               dev-only sign-in, no email sent (`make fe-dev`)
// Dev mode is refused when NEXT_PUBLIC_APP_ENV=production (the build throws).
//
// API: NEXT_PUBLIC_API_URL (default http://localhost:8082, the workspace Lambda);
// NEXT_PUBLIC_BILLING_API_URL (default NEXT_PUBLIC_API_URL, else http://localhost:8083);
// NEXT_PUBLIC_AUTH_API_URL (default NEXT_PUBLIC_API_URL, else http://localhost:8085);
// NEXT_PUBLIC_TEMPLATES_API_URL (default NEXT_PUBLIC_API_URL, else http://localhost:8087; Lint).
// NEXT_PUBLIC_ALERTS_API_URL (default NEXT_PUBLIC_API_URL, else http://localhost:8088; Alerts).
// NEXT_PUBLIC_SPEND_API_URL (default NEXT_PUBLIC_API_URL, else http://localhost:8086; Estimated Spend).
// NEXT_PUBLIC_INGEST_API_URL (default NEXT_PUBLIC_API_URL, else http://localhost:8081):
// Meta App Connections (`/connections`, the `ingest` Lambda).
// Sign-in providers: NEXT_PUBLIC_AUTH_PROVIDERS (comma separated, `google`; default none).
// Shows "Continue with Google" in the email auth mode; the backend must have the
// provider configured (docs/runbooks/auth.md, "Google sign-in").
// Landing site: NEXT_PUBLIC_SITE_URL (default https://waba-watchdog.pages.dev).
// Paddle.js checkout: NEXT_PUBLIC_PADDLE_CLIENT_TOKEN (client-side token, test_... / live_...;
// unset = checkout unavailable) and NEXT_PUBLIC_PADDLE_ENV (sandbox, the default, or production).
// Meta Embedded Signup (Tech Provider Data Mode, docs/runbooks/meta-tech-provider.md):
// NEXT_PUBLIC_META_APP_ID (the product's Meta app) and NEXT_PUBLIC_META_CONFIG_ID (the
// Embedded Signup configuration); both public, both needed, else the option is hidden.

import { type OidcProvider, parseOidcProviders } from "@waba/auth";

export type AuthMode = "email" | "dev";

export interface AppConfig {
  authMode: AuthMode;
  /** Base URL of the backend API (the `workspace` Lambda routes start with /workspace). */
  apiUrl: string;
  /** Base URL of the `billing` Lambda (routes start with /billing). */
  billingApiUrl: string;
  /** Base URL of the `templates` Lambda (routes start with /templates: Lint). */
  templatesApiUrl: string;
  /** Base URL of the `alerts` Lambda (routes start with /alerts). */
  alertsApiUrl: string;
  /** Base URL of the `spend` Lambda (routes start with /spend). */
  spendApiUrl: string;
  /** Base URL of the `auth` Lambda (routes start with /auth). */
  authApiUrl: string;
  /** Base URL of the `ingest` Lambda (Meta App Connections, routes start with /connections). */
  ingestApiUrl: string;
  /** Sign-in providers offered next to the email code (shown in the email auth mode only). */
  authProviders: OidcProvider[];
  /** Public landing site (pricing section, Plan comparison). */
  siteUrl: string;
  /** Paddle.js client-side token; undefined = checkout unavailable. */
  paddleClientToken?: string;
  paddleEnvironment: "sandbox" | "production";
  /** Meta Embedded Signup (Tech Provider); undefined = not configured. */
  metaSignup?: { appId: string; configId: string };
}

const PROD_ENVS = ["prod", "production"];

const stripSlash = (url: string) => url.replace(/\/+$/, "");

export function resolveConfig(env: Record<string, string | undefined>): AppConfig {
  const appEnv = (env.NEXT_PUBLIC_APP_ENV ?? "").trim().toLowerCase();
  const wantsDev = env.NEXT_PUBLIC_AUTH_MODE === "dev";
  if (wantsDev && PROD_ENVS.includes(appEnv)) {
    throw new Error("NEXT_PUBLIC_AUTH_MODE=dev is refused when NEXT_PUBLIC_APP_ENV=production");
  }
  const authMode: AuthMode = wantsDev ? "dev" : "email";
  const apiOrigin = env.NEXT_PUBLIC_API_URL?.trim();
  const apiUrl = stripSlash(apiOrigin || "http://localhost:8082");
  // Behind the edge one API origin serves every Lambda; locally each runs on its own port.
  const billingApiUrl = stripSlash(env.NEXT_PUBLIC_BILLING_API_URL?.trim() || apiOrigin || "http://localhost:8083");
  const authApiUrl = stripSlash(env.NEXT_PUBLIC_AUTH_API_URL?.trim() || apiOrigin || "http://localhost:8085");
  const templatesApiUrl = stripSlash(env.NEXT_PUBLIC_TEMPLATES_API_URL?.trim() || apiOrigin || "http://localhost:8087");
  const alertsApiUrl = stripSlash(env.NEXT_PUBLIC_ALERTS_API_URL?.trim() || apiOrigin || "http://localhost:8088");
  const spendApiUrl = stripSlash(env.NEXT_PUBLIC_SPEND_API_URL?.trim() || apiOrigin || "http://localhost:8086");
  const ingestApiUrl = stripSlash(env.NEXT_PUBLIC_INGEST_API_URL?.trim() || apiOrigin || "http://localhost:8081");
  const siteUrl = stripSlash(env.NEXT_PUBLIC_SITE_URL?.trim() || "https://waba-watchdog.pages.dev");
  const paddleClientToken = env.NEXT_PUBLIC_PADDLE_CLIENT_TOKEN?.trim() || undefined;
  const paddleEnvironment = env.NEXT_PUBLIC_PADDLE_ENV?.trim().toLowerCase() === "production" ? "production" : "sandbox";
  const authProviders = parseOidcProviders(env.NEXT_PUBLIC_AUTH_PROVIDERS);
  const metaAppId = env.NEXT_PUBLIC_META_APP_ID?.trim();
  const metaConfigId = env.NEXT_PUBLIC_META_CONFIG_ID?.trim();
  const metaSignup =
    metaAppId && metaConfigId && /^\d+$/.test(metaAppId) && /^\d+$/.test(metaConfigId)
      ? { appId: metaAppId, configId: metaConfigId }
      : undefined;
  return {
    authMode,
    apiUrl,
    billingApiUrl,
    templatesApiUrl,
    alertsApiUrl,
    spendApiUrl,
    authApiUrl,
    ingestApiUrl,
    authProviders,
    siteUrl,
    paddleClientToken,
    paddleEnvironment,
    metaSignup,
  };
}

// Each NEXT_PUBLIC_* must be referenced literally for Next.js to inline it.
export const config: AppConfig = resolveConfig({
  NEXT_PUBLIC_APP_ENV: process.env.NEXT_PUBLIC_APP_ENV,
  NEXT_PUBLIC_AUTH_MODE: process.env.NEXT_PUBLIC_AUTH_MODE,
  NEXT_PUBLIC_API_URL: process.env.NEXT_PUBLIC_API_URL,
  NEXT_PUBLIC_BILLING_API_URL: process.env.NEXT_PUBLIC_BILLING_API_URL,
  NEXT_PUBLIC_AUTH_API_URL: process.env.NEXT_PUBLIC_AUTH_API_URL,
  NEXT_PUBLIC_TEMPLATES_API_URL: process.env.NEXT_PUBLIC_TEMPLATES_API_URL,
  NEXT_PUBLIC_ALERTS_API_URL: process.env.NEXT_PUBLIC_ALERTS_API_URL,
  NEXT_PUBLIC_SPEND_API_URL: process.env.NEXT_PUBLIC_SPEND_API_URL,
  NEXT_PUBLIC_INGEST_API_URL: process.env.NEXT_PUBLIC_INGEST_API_URL,
  NEXT_PUBLIC_AUTH_PROVIDERS: process.env.NEXT_PUBLIC_AUTH_PROVIDERS,
  NEXT_PUBLIC_SITE_URL: process.env.NEXT_PUBLIC_SITE_URL,
  NEXT_PUBLIC_PADDLE_CLIENT_TOKEN: process.env.NEXT_PUBLIC_PADDLE_CLIENT_TOKEN,
  NEXT_PUBLIC_PADDLE_ENV: process.env.NEXT_PUBLIC_PADDLE_ENV,
  NEXT_PUBLIC_META_APP_ID: process.env.NEXT_PUBLIC_META_APP_ID,
  NEXT_PUBLIC_META_CONFIG_ID: process.env.NEXT_PUBLIC_META_CONFIG_ID,
});
