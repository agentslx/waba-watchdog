import { describe, expect, it } from "vitest";
import { resolveConfig } from "./config";

describe("resolveConfig", () => {
  it("uses the email-code login by default and trims API URLs", () => {
    const c = resolveConfig({ VITE_API_URL: "https://api.example/", VITE_AUTH_API_URL: "https://api.example/" });
    expect(c.authMode).toBe("email");
    expect(c.apiUrl).toBe("https://api.example");
    expect(c.authApiUrl).toBe("https://api.example");
    expect(resolveConfig({ VITE_APP_ENV: "production" }).authMode).toBe("email");
  });

  it("uses the dev mode when asked, and defaults to the local admin and auth APIs", () => {
    const c = resolveConfig({ VITE_AUTH_MODE: "dev" });
    expect(c.authMode).toBe("dev");
    expect(c.apiUrl).toBe("http://localhost:8084");
    expect(c.authApiUrl).toBe("http://localhost:8085");
    expect(c.billingApiUrl).toBe("http://localhost:8083");
    expect(c.templatesApiUrl).toBe("http://localhost:8087");
  });

  it("takes the billing API origin for Plan overrides", () => {
    expect(resolveConfig({ VITE_BILLING_API_URL: "https://api.example/" }).billingApiUrl).toBe("https://api.example");
    expect(resolveConfig({ VITE_SPEND_API_URL: "https://api.example/" }).spendApiUrl).toBe("https://api.example");
    expect(resolveConfig({}).spendApiUrl).toBe("http://localhost:8086");
  });

  it("takes the templates API origin for Lint rules", () => {
    expect(resolveConfig({ VITE_TEMPLATES_API_URL: "https://api.example/" }).templatesApiUrl).toBe("https://api.example");
  });

  it("takes the alerts API origin for Alert thresholds and Playbooks", () => {
    expect(resolveConfig({ VITE_ALERTS_API_URL: "https://api.example/" }).alertsApiUrl).toBe("https://api.example");
    expect(resolveConfig({}).alertsApiUrl).toBe("http://localhost:8088");
  });

  it("sends the Cloudflare Access cookie only when the API is behind Access", () => {
    expect(resolveConfig({}).apiAccess).toBe(false);
    expect(resolveConfig({ VITE_API_ACCESS: "cloudflare" }).apiAccess).toBe(true);
  });

  it("refuses the dev mode in production builds", () => {
    expect(() => resolveConfig({ VITE_AUTH_MODE: "dev", VITE_APP_ENV: "production" })).toThrow();
  });
});
