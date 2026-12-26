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
  });

  it("refuses the dev mode in production builds", () => {
    expect(() => resolveConfig({ VITE_AUTH_MODE: "dev", VITE_APP_ENV: "production" })).toThrow();
  });
});
