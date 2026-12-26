import { defineConfig, devices } from "@playwright/test";
import { CONSENT_STORAGE_KEY, serializeConsent } from "@waba/analytics";

// Smoke tests run against the static export in out/ (run `pnpm build` first).
const PORT = 4310;
// Suites start with a stored "reject all", so the consent banner stays out of the way;
// e2e/consent.spec.ts resets this to test the banner itself.
const rejected = serializeConsent({ status: "decided", choice: { analytics: false, functional: false }, decidedAt: Date.now() })!;

export default defineConfig({
  testDir: "./e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.CI ? [["github"], ["list"]] : "list",
  use: {
    baseURL: `http://localhost:${PORT}`,
    trace: "retain-on-failure",
    storageState: {
      cookies: [],
      origins: [{ origin: `http://localhost:${PORT}`, localStorage: [{ name: CONSENT_STORAGE_KEY, value: rejected }] }],
    },
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: {
    command: `pnpm exec serve out -l ${PORT} --no-clipboard`,
    url: `http://localhost:${PORT}/en/`,
    reuseExistingServer: !process.env.CI,
  },
});
