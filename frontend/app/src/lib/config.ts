// Build-time app config (NEXT_PUBLIC_* is inlined by Next.js at build time).
//
// Auth mode:
//   NEXT_PUBLIC_AUTH_MODE=dev            dev-only sign-in, no Clerk keys (local + e2e builds)
//   NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY    Clerk (pk_test_... / pk_live_...)
//   neither                              "unconfigured": sign-in shows a setup notice
// Dev mode is refused when NEXT_PUBLIC_APP_ENV=production (the build throws).

export type AuthMode = "clerk" | "dev" | "unconfigured";

export interface AppConfig {
  authMode: AuthMode;
  clerkPublishableKey?: string;
  /** Base URL of the backend API (the `workspace` Lambda routes start with /workspace). */
  apiUrl: string;
}

const PROD_ENVS = ["prod", "production"];

export function resolveConfig(env: Record<string, string | undefined>): AppConfig {
  const appEnv = (env.NEXT_PUBLIC_APP_ENV ?? "").trim().toLowerCase();
  const wantsDev = env.NEXT_PUBLIC_AUTH_MODE === "dev";
  if (wantsDev && PROD_ENVS.includes(appEnv)) {
    throw new Error("NEXT_PUBLIC_AUTH_MODE=dev is refused when NEXT_PUBLIC_APP_ENV=production");
  }
  const key = env.NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY?.trim() || undefined;
  const authMode: AuthMode = wantsDev ? "dev" : key ? "clerk" : "unconfigured";
  const apiUrl = (env.NEXT_PUBLIC_API_URL?.trim() || "http://localhost:8082").replace(/\/+$/, "");
  return { authMode, clerkPublishableKey: key, apiUrl };
}

// Each NEXT_PUBLIC_* must be referenced literally for Next.js to inline it.
export const config: AppConfig = resolveConfig({
  NEXT_PUBLIC_APP_ENV: process.env.NEXT_PUBLIC_APP_ENV,
  NEXT_PUBLIC_AUTH_MODE: process.env.NEXT_PUBLIC_AUTH_MODE,
  NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY: process.env.NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY,
  NEXT_PUBLIC_API_URL: process.env.NEXT_PUBLIC_API_URL,
});
