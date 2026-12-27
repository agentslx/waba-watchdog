import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { cloudflareTest } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vitest/config";

// The webhook fixture used by the raw-body test. Its SHA-256 is taken
// from the file bytes here (Node), so the test can prove the `?raw` import
// it signs is exactly the file.
const FIXTURE = fileURLToPath(
  new URL(
    "../backend/features/billing/tests/fixtures/paddle_webhooks/subscription_created_pro_monthly.json",
    import.meta.url,
  ),
);

export default defineConfig({
  plugins: [cloudflareTest({ main: "./src/index.ts", wrangler: { configPath: "./wrangler.jsonc" } })],
  define: {
    __FIXTURE_SHA256__: JSON.stringify(createHash("sha256").update(readFileSync(FIXTURE)).digest("hex")),
  },
  server: { fs: { allow: [".", "../backend/features/billing/tests/fixtures"] } },
  test: {
    include: ["test/**/*.test.ts"],
  },
});
