// Build-time admin config (VITE_* is inlined by Vite at build time).
//
// Auth mode (same Clerk application as the customer app):
//   VITE_AUTH_MODE=dev              dev-only sign-in, no Clerk keys (local + e2e builds)
//   VITE_CLERK_PUBLISHABLE_KEY      Clerk (pk_test_... / pk_live_...)
//   neither                         "unconfigured": sign-in shows a setup notice
// Dev mode is refused when VITE_APP_ENV=production (the build throws).
// VITE_API_URL: base URL of the `admin` Lambda (routes start with /admin).
// VITE_BILLING_API_URL: base URL of the `billing` Lambda (Plan overrides live
// there: /billing/admin/...). Same origin as VITE_API_URL behind the edge Worker.

export type AuthMode = "clerk" | "dev" | "unconfigured";

export interface AdminConfig {
  authMode: AuthMode;
  clerkPublishableKey?: string;
  apiUrl: string;
  billingApiUrl: string;
}

const PROD_ENVS = ["prod", "production"];

export function resolveConfig(env: Record<string, string | undefined>): AdminConfig {
  const appEnv = (env.VITE_APP_ENV ?? "").trim().toLowerCase();
  const wantsDev = env.VITE_AUTH_MODE === "dev";
  if (wantsDev && PROD_ENVS.includes(appEnv)) {
    throw new Error("VITE_AUTH_MODE=dev is refused when VITE_APP_ENV=production");
  }
  const key = env.VITE_CLERK_PUBLISHABLE_KEY?.trim() || undefined;
  const authMode: AuthMode = wantsDev ? "dev" : key ? "clerk" : "unconfigured";
  const apiUrl = (env.VITE_API_URL?.trim() || "http://localhost:8084").replace(/\/+$/, "");
  const billingApiUrl = (env.VITE_BILLING_API_URL?.trim() || "http://localhost:8083").replace(/\/+$/, "");
  return { authMode, clerkPublishableKey: key, apiUrl, billingApiUrl };
}

export const config: AdminConfig = resolveConfig({
  VITE_APP_ENV: import.meta.env.VITE_APP_ENV,
  VITE_AUTH_MODE: import.meta.env.VITE_AUTH_MODE,
  VITE_CLERK_PUBLISHABLE_KEY: import.meta.env.VITE_CLERK_PUBLISHABLE_KEY,
  VITE_API_URL: import.meta.env.VITE_API_URL,
  VITE_BILLING_API_URL: import.meta.env.VITE_BILLING_API_URL,
});
