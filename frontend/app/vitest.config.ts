import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    setupFiles: ["./test/setup.ts"],
    // Component tests run the dev auth mode against an MSW-mocked API.
    env: { NEXT_PUBLIC_AUTH_MODE: "dev", NEXT_PUBLIC_API_URL: "http://api.test", NEXT_PUBLIC_AUTH_PROVIDERS: "google" },
  },
});
