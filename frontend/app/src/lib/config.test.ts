import { describe, expect, it } from "vitest";
import { resolveConfig } from "./config";

describe("resolveConfig", () => {
  it("uses the dev auth mode only when asked", () => {
    expect(resolveConfig({ NEXT_PUBLIC_AUTH_MODE: "dev" }).authMode).toBe("dev");
    expect(resolveConfig({}).authMode).toBe("unconfigured");
    expect(resolveConfig({ NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY: "pk_test_x" }).authMode).toBe("clerk");
  });

  it("refuses the dev auth mode in production", () => {
    for (const env of ["production", "prod", "Production"]) {
      expect(() => resolveConfig({ NEXT_PUBLIC_AUTH_MODE: "dev", NEXT_PUBLIC_APP_ENV: env })).toThrow(/refused/);
    }
    expect(
      resolveConfig({ NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY: "pk_live_x", NEXT_PUBLIC_APP_ENV: "production" }).authMode,
    ).toBe("clerk");
  });

  it("defaults the API to the local workspace server and trims trailing slashes", () => {
    expect(resolveConfig({}).apiUrl).toBe("http://localhost:8082");
    expect(resolveConfig({ NEXT_PUBLIC_API_URL: "https://api.example.com/" }).apiUrl).toBe("https://api.example.com");
  });
});
