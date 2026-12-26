import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["test/**/*.test.ts"],
    // Pulumi mocks are process-global.
    pool: "forks",
    testTimeout: 30_000,
  },
});
