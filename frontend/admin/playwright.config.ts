import { defineConfig, devices } from "@playwright/test";

// Smoke tests run against the static build in dist/ (run `pnpm build` first).
// `serve -s` falls back to index.html like Cloudflare Pages does for an SPA.
// E2E_PORT: another free port when this one is taken (e.g. a second checkout running e2e).
const PORT = Number(process.env.E2E_PORT ?? 4330);

export default defineConfig({
  testDir: "./e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.CI ? [["github"], ["list"]] : "list",
  use: {
    baseURL: `http://localhost:${PORT}`,
    trace: "retain-on-failure",
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: {
    // Same security headers as Cloudflare Pages (written by the build next to dist/).
    command: `pnpm exec serve dist -s -c ../.serve-headers.json -l ${PORT} --no-clipboard`,
    url: `http://localhost:${PORT}/`,
    reuseExistingServer: !process.env.CI,
  },
});
