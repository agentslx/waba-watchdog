// Vite `?raw` imports (file contents as a string) and values from
// vitest.config.mts `define`.
declare module "*?raw" {
  const content: string;
  export default content;
}

/** SHA-256 (hex) of the Meta webhook fixture file bytes, computed in Node. */
declare const __FIXTURE_SHA256__: string;

declare namespace Cloudflare {
  interface Env {
    ROUTES: unknown;
    CORS_ALLOWED_ORIGINS: string;
    AUTH_RATE_LIMITER: RateLimit;
    ACCESS_DISABLED: string;
  }
}
