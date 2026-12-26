// Build-time admin config (VITE_* is inlined by Vite at build time).
//
// Auth mode (VITE_AUTH_MODE), the same login as the customer app:
//   email (default)   own email-code login against the `auth` Lambda (docs/runbooks/auth.md)
//   dev               dev-only sign-in, no email sent (`make fe-dev-admin`)
// Dev mode is refused when VITE_APP_ENV=production (the build throws).
// VITE_API_URL: base URL of the `admin` Lambda (routes start with /admin, default http://localhost:8084).
// VITE_AUTH_API_URL: base URL of the `auth` Lambda (routes start with /auth, default http://localhost:8085).
// VITE_BILLING_API_URL: base URL of the `billing` Lambda (Plan overrides live
// there: /billing/admin/..., default http://localhost:8083).
// Behind the edge all are the same API origin.
// VITE_AUTH_PROVIDERS: sign-in providers next to the email code (`google`; default none).

import { type OidcProvider, parseOidcProviders } from "@waba/auth";

export type AuthMode = "email" | "dev";

export interface AdminConfig {
  authMode: AuthMode;
  apiUrl: string;
  authApiUrl: string;
  billingApiUrl: string;
  /** "Continue with Google" etc. (shown in the email auth mode only). */
  authProviders: OidcProvider[];
}

const PROD_ENVS = ["prod", "production"];

const stripSlash = (url: string) => url.replace(/\/+$/, "");

export function resolveConfig(env: Record<string, string | undefined>): AdminConfig {
  const appEnv = (env.VITE_APP_ENV ?? "").trim().toLowerCase();
  const wantsDev = env.VITE_AUTH_MODE === "dev";
  if (wantsDev && PROD_ENVS.includes(appEnv)) {
    throw new Error("VITE_AUTH_MODE=dev is refused when VITE_APP_ENV=production");
  }
  const authMode: AuthMode = wantsDev ? "dev" : "email";
  const apiUrl = stripSlash(env.VITE_API_URL?.trim() || "http://localhost:8084");
  const authApiUrl = stripSlash(env.VITE_AUTH_API_URL?.trim() || "http://localhost:8085");
  const billingApiUrl = stripSlash(env.VITE_BILLING_API_URL?.trim() || "http://localhost:8083");
  const authProviders = parseOidcProviders(env.VITE_AUTH_PROVIDERS);
  return { authMode, apiUrl, authApiUrl, billingApiUrl, authProviders };
}

export const config: AdminConfig = resolveConfig({
  VITE_APP_ENV: import.meta.env.VITE_APP_ENV,
  VITE_AUTH_MODE: import.meta.env.VITE_AUTH_MODE,
  VITE_API_URL: import.meta.env.VITE_API_URL,
  VITE_AUTH_API_URL: import.meta.env.VITE_AUTH_API_URL,
  VITE_BILLING_API_URL: import.meta.env.VITE_BILLING_API_URL,
  VITE_AUTH_PROVIDERS: import.meta.env.VITE_AUTH_PROVIDERS,
});
