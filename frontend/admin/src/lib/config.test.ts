import { describe, expect, it } from "vitest";
import { resolveConfig } from "./config";

describe("resolveConfig", () => {
  it("uses Clerk when a publishable key is set", () => {
    const c = resolveConfig({ VITE_CLERK_PUBLISHABLE_KEY: "pk_test_x", VITE_API_URL: "https://api.example/" });
    expect(c.authMode).toBe("clerk");
    expect(c.apiUrl).toBe("https://api.example");
  });

  it("uses the dev mode when asked, and defaults to the local admin API", () => {
    const c = resolveConfig({ VITE_AUTH_MODE: "dev" });
    expect(c.authMode).toBe("dev");
    expect(c.apiUrl).toBe("http://localhost:8084");
    expect(c.billingApiUrl).toBe("http://localhost:8083");
  });

  it("takes the billing API origin for Plan overrides", () => {
    expect(resolveConfig({ VITE_BILLING_API_URL: "https://api.example/" }).billingApiUrl).toBe("https://api.example");
  });

  it("is unconfigured without key or dev flag", () => {
    expect(resolveConfig({}).authMode).toBe("unconfigured");
  });

  it("refuses the dev mode in production builds", () => {
    expect(() => resolveConfig({ VITE_AUTH_MODE: "dev", VITE_APP_ENV: "production" })).toThrow();
  });
});
