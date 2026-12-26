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
    env: { VITE_AUTH_MODE: "dev", VITE_API_URL: "http://api.test", VITE_AUTH_PROVIDERS: "google" },
  },
});
