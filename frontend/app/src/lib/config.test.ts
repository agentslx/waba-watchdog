import { describe, expect, it } from "vitest";
import { resolveConfig } from "./config";

describe("resolveConfig", () => {
  it("uses the dev auth mode only when asked", () => {
    expect(resolveConfig({ NEXT_PUBLIC_AUTH_MODE: "dev" }).authMode).toBe("dev");
    expect(resolveConfig({}).authMode).toBe("email");
    expect(resolveConfig({ NEXT_PUBLIC_AUTH_MODE: "email" }).authMode).toBe("email");
  });

  it("refuses the dev auth mode in production", () => {
    for (const env of ["production", "prod", "Production"]) {
      expect(() => resolveConfig({ NEXT_PUBLIC_AUTH_MODE: "dev", NEXT_PUBLIC_APP_ENV: env })).toThrow(/refused/);
    }
    expect(resolveConfig({ NEXT_PUBLIC_APP_ENV: "production" }).authMode).toBe("email");
  });

  it("defaults the API to the local workspace server and trims trailing slashes", () => {
    expect(resolveConfig({}).apiUrl).toBe("http://localhost:8082");
    expect(resolveConfig({ NEXT_PUBLIC_API_URL: "https://api.example.com/" }).apiUrl).toBe("https://api.example.com");
  });

  it("sends billing calls to the local billing server unless an API origin is set", () => {
    expect(resolveConfig({}).billingApiUrl).toBe("http://localhost:8083");
    // One API origin behind the edge serves every route.
    expect(resolveConfig({ NEXT_PUBLIC_API_URL: "https://api.example.com" }).billingApiUrl).toBe("https://api.example.com");
    expect(
      resolveConfig({ NEXT_PUBLIC_API_URL: "https://api.example.com", NEXT_PUBLIC_BILLING_API_URL: "https://billing.example.com/" })
        .billingApiUrl,
    ).toBe("https://billing.example.com");
  });

  it("offers Meta Embedded Signup only with both the App ID and the configuration id", () => {
    expect(resolveConfig({}).metaSignup).toBeUndefined();
    expect(resolveConfig({ NEXT_PUBLIC_META_APP_ID: "1234" }).metaSignup).toBeUndefined();
    expect(resolveConfig({ NEXT_PUBLIC_META_APP_ID: "abc", NEXT_PUBLIC_META_CONFIG_ID: "99" }).metaSignup).toBeUndefined();
    expect(resolveConfig({ NEXT_PUBLIC_META_APP_ID: " 1234 ", NEXT_PUBLIC_META_CONFIG_ID: "99" }).metaSignup).toEqual({
      appId: "1234",
      configId: "99",
    });
  });

  it("sends Alerts calls to the local alerts server unless an API origin is set", () => {
    expect(resolveConfig({}).alertsApiUrl).toBe("http://localhost:8088");
    expect(resolveConfig({ NEXT_PUBLIC_API_URL: "https://api.example.com" }).alertsApiUrl).toBe("https://api.example.com");
    expect(resolveConfig({ NEXT_PUBLIC_ALERTS_API_URL: "https://alerts.example.com/" }).alertsApiUrl).toBe("https://alerts.example.com");
  });

  it("sends Spend calls to the local spend server unless an API origin is set", () => {
    expect(resolveConfig({}).spendApiUrl).toBe("http://localhost:8086");
    expect(resolveConfig({ NEXT_PUBLIC_API_URL: "https://api.example.com" }).spendApiUrl).toBe("https://api.example.com");
    expect(resolveConfig({ NEXT_PUBLIC_SPEND_API_URL: "https://spend.example.com/" }).spendApiUrl).toBe(
      "https://spend.example.com",
    );
  });

  it("sends Lint calls to the local templates server unless an API origin is set", () => {
    expect(resolveConfig({}).templatesApiUrl).toBe("http://localhost:8087");
    expect(resolveConfig({ NEXT_PUBLIC_API_URL: "https://api.example.com" }).templatesApiUrl).toBe("https://api.example.com");
    expect(resolveConfig({ NEXT_PUBLIC_TEMPLATES_API_URL: "https://lint.example.com/" }).templatesApiUrl).toBe(
      "https://lint.example.com",
    );
  });

  it("sends auth calls to the local auth server unless an API origin is set", () => {
    expect(resolveConfig({}).authApiUrl).toBe("http://localhost:8085");
    expect(resolveConfig({ NEXT_PUBLIC_API_URL: "https://api.example.com" }).authApiUrl).toBe("https://api.example.com");
    expect(resolveConfig({ NEXT_PUBLIC_AUTH_API_URL: "https://auth.example.com/" }).authApiUrl).toBe("https://auth.example.com");
  });

  it("sends Meta App Connection calls to the local ingest server unless an API origin is set", () => {
    expect(resolveConfig({}).ingestApiUrl).toBe("http://localhost:8081");
    expect(resolveConfig({ NEXT_PUBLIC_API_URL: "https://api.example.com" }).ingestApiUrl).toBe("https://api.example.com");
    expect(resolveConfig({ NEXT_PUBLIC_INGEST_API_URL: "http://localhost:9081/" }).ingestApiUrl).toBe("http://localhost:9081");
  });

  it("offers Google sign-in only when configured", () => {
    expect(resolveConfig({}).authProviders).toEqual([]);
    expect(resolveConfig({ NEXT_PUBLIC_AUTH_PROVIDERS: "google, okta" }).authProviders).toEqual(["google"]);
  });

  it("links to the landing site, by default its Pages subdomain", () => {
    expect(resolveConfig({}).siteUrl).toBe("https://waba-watchdog.pages.dev");
    expect(resolveConfig({ NEXT_PUBLIC_SITE_URL: "https://wabawatchdog.com/" }).siteUrl).toBe("https://wabawatchdog.com");
  });
});

describe("Paddle checkout config", () => {
  it("has no checkout without a client token and defaults to the sandbox", () => {
    expect(resolveConfig({}).paddleClientToken).toBeUndefined();
    expect(resolveConfig({}).paddleEnvironment).toBe("sandbox");
    const live = resolveConfig({ NEXT_PUBLIC_PADDLE_CLIENT_TOKEN: " live_abc ", NEXT_PUBLIC_PADDLE_ENV: "Production" });
    expect(live.paddleClientToken).toBe("live_abc");
    expect(live.paddleEnvironment).toBe("production");
  });
});
