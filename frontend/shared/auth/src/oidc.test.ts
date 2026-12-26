import { describe, expect, it } from "vitest";
import { oidcStartUrl, parseOidcProviders, readOidcError, withoutOidcError } from "./oidc.ts";

describe("provider sign-in helpers", () => {
  it("builds the start URL with the return URL encoded", () => {
    expect(oidcStartUrl("https://api.example.test/", "google", "https://app.example.test/vi/sign-in?x=1")).toBe(
      "https://api.example.test/auth/oidc/google/start?return_to=https%3A%2F%2Fapp.example.test%2Fvi%2Fsign-in%3Fx%3D1",
    );
  });

  it("reads the callback error; unknown values are a generic failure", () => {
    expect(readOidcError("")).toBeNull();
    expect(readOidcError("?next=%2F")).toBeNull();
    expect(readOidcError("?auth_error=oidc_cancelled")).toBe("oidc_cancelled");
    expect(readOidcError("?a=1&auth_error=oidc_unverified_email")).toBe("oidc_unverified_email");
    expect(readOidcError("?auth_error=disposable_email")).toBe("disposable_email");
    expect(readOidcError("?auth_error=<script>")).toBe("oidc_failed");
  });

  it("drops only the error from the address", () => {
    expect(withoutOidcError("http://localhost:3000/en/sign-in/?a=1&auth_error=oidc_failed#top")).toBe(
      "http://localhost:3000/en/sign-in/?a=1#top",
    );
  });

  it("parses the configured providers", () => {
    expect(parseOidcProviders(undefined)).toEqual([]);
    expect(parseOidcProviders("")).toEqual([]);
    expect(parseOidcProviders(" Google , okta")).toEqual(["google"]);
  });
});
