// Email-code session: restore from the refresh cookie, silent refresh after a 401
// (once), logout and logout-all. MSW-mocked auth + workspace API.
import { render, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { MockApi } from "../../../test/mock-api";
import { authorized, getProfile } from "../api";
import { type Auth, useAuth } from "./context";
import { EmailAuthProvider } from "./email-auth";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

/** Renders the provider and returns a handle to the latest `Auth`. */
async function signedInAuth(email = "ann@acme.example") {
  api.seed(email);
  api.auth.startSession(email);
  const ref: { current: Auth | null } = { current: null };
  function Probe() {
    ref.current = useAuth();
    return null;
  }
  render(
    <EmailAuthProvider apiUrl="http://api.test">
      <Probe />
    </EmailAuthProvider>,
  );
  await waitFor(() => expect(ref.current?.status).toBe("signedIn"));
  return ref as { current: Auth };
}

describe("email auth session", () => {
  it("is signed out without a refresh cookie", async () => {
    const ref: { current: Auth | null } = { current: null };
    function Probe() {
      ref.current = useAuth();
      return null;
    }
    render(
      <EmailAuthProvider apiUrl="http://api.test">
        <Probe />
      </EmailAuthProvider>,
    );
    expect(ref.current?.status).toBe("loading");
    await waitFor(() => expect(ref.current?.status).toBe("signedOut"));
    expect(await ref.current!.getToken()).toBeNull();
  });

  it("restores the session on load and calls the API with the access token", async () => {
    const auth = await signedInAuth();
    expect(auth.current.email).toBe("ann@acme.example");
    const profile = await authorized(auth.current, getProfile);
    expect(profile.user.email).toBe("ann@acme.example");
    expect(api.auth.calls.refresh).toBe(1);
  });

  it("refreshes once after a 401 and retries the call", async () => {
    const auth = await signedInAuth();
    api.auth.expireAccessTokens();
    const profile = await authorized(auth.current, getProfile);
    expect(profile.user.email).toBe("ann@acme.example");
    expect(api.auth.calls.refresh).toBe(2);
  });

  it("keeps the same `auth` object across a token refresh (effects that depend on it do not run again)", async () => {
    const auth = await signedInAuth();
    const before = auth.current;
    api.auth.expireAccessTokens();
    await authorized(auth.current, getProfile);
    expect(api.auth.calls.refresh).toBe(2);
    expect(auth.current).toBe(before);
  });

  it("gives up after a second 401 with `unauthorized`", async () => {
    const auth = await signedInAuth();
    let calls = 0;
    server.use(
      http.get("*/workspace", () => {
        calls += 1;
        return HttpResponse.json({ code: "unauthorized" }, { status: 401 });
      }),
    );
    await expect(authorized(auth.current, getProfile)).rejects.toMatchObject({ status: 401, code: "unauthorized" });
    expect(calls).toBe(2);
    expect(api.auth.calls.refresh).toBe(2);
  });

  it("logs out this browser", async () => {
    const auth = await signedInAuth();
    await auth.current.signOut();
    await waitFor(() => expect(auth.current.status).toBe("signedOut"));
    expect(api.auth.calls.logout).toBe(1);
    expect(api.auth.signedInEmail).toBeNull();
  });

  it("logs out every device", async () => {
    const auth = await signedInAuth();
    await auth.current.signOutEverywhere();
    await waitFor(() => expect(auth.current.status).toBe("signedOut"));
    expect(api.auth.calls.logoutAll).toBe(1);
  });
});
