import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { AuthError, createAuthClient } from "./client.ts";
import { REFRESH_MARGIN_MS, SessionStore, withToken } from "./session.ts";
import { ACCESS_TOKEN_SECONDS, MOCK_CODE, MockAuthApi } from "./testing.ts";

let api = new MockAuthApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockAuthApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

function store(now = { t: 1_000_000 }) {
  return { now, store: new SessionStore(createAuthClient("http://auth.test/"), () => now.t) };
}

describe("SessionStore", () => {
  it("is signed out after restore without a refresh cookie", async () => {
    const { store: s } = store();
    expect(s.getSnapshot().status).toBe("loading");
    await s.restore();
    expect(s.getSnapshot()).toEqual({ status: "signedOut", user: null });
    expect(await s.getToken()).toBeNull();
  });

  it("restores a session from the refresh cookie, once even when called twice", async () => {
    api.startSession("ann@acme.example");
    const { store: s } = store();
    await Promise.all([s.restore(), s.restore()]);
    expect(s.getSnapshot().status).toBe("signedIn");
    expect(s.getSnapshot().user?.email).toBe("ann@acme.example");
    expect(api.calls.refresh).toBe(1);
  });

  it("signs in with the emailed code and keeps the token until shortly before expiry", async () => {
    const { store: s, now } = store();
    await s.restore();
    await s.requestCode("Ann@Acme.example ", "vi");
    expect(api.sent).toEqual([{ email: "ann@acme.example", locale: "vi" }]);
    const session = await s.verifyCode("ann@acme.example", MOCK_CODE);
    expect(session.new_user).toBe(true);
    expect(s.getSnapshot().status).toBe("signedIn");

    const first = await s.getToken();
    expect(first).toBe(session.access_token);
    now.t += ACCESS_TOKEN_SECONDS * 1000 - REFRESH_MARGIN_MS - 1000;
    expect(await s.getToken()).toBe(first);
    expect(api.calls.refresh).toBe(1);

    now.t += 2000;
    const [a, b] = await Promise.all([s.getToken(), s.getToken()]);
    expect(a).toBe(b);
    expect(a).not.toBe(first);
    expect(api.calls.refresh).toBe(2);
  });

  it("reports wrong, expired and locked codes with their backend codes", async () => {
    const { store: s } = store();
    await s.requestCode("ann@acme.example", "en");
    await expect(s.verifyCode("ann@acme.example", "000000")).rejects.toMatchObject({ code: "invalid_code" });
    for (let i = 0; i < 3; i++) await s.verifyCode("ann@acme.example", "000000").catch(() => {});
    await expect(s.verifyCode("ann@acme.example", "000000")).rejects.toMatchObject({ code: "too_many_attempts" });
    await expect(s.verifyCode("ann@acme.example", MOCK_CODE)).rejects.toMatchObject({ code: "too_many_attempts" });

    await s.requestCode("ann@acme.example", "en");
    api.expireCode("ann@acme.example");
    await expect(s.verifyCode("ann@acme.example", MOCK_CODE)).rejects.toMatchObject({ code: "code_expired" });
  });

  it("passes Retry-After of a rate-limited request", async () => {
    api.setRateLimited();
    const { store: s } = store();
    const e = await s.requestCode("ann@acme.example", "en").catch((x: unknown) => x);
    expect(e).toBeInstanceOf(AuthError);
    expect(e).toMatchObject({ status: 429, code: "rate_limited", retryAfter: 60 });
  });

  it("signs out when the refresh cookie is no longer valid", async () => {
    api.startSession("ann@acme.example");
    const { store: s } = store();
    await s.restore();
    api.signedInEmail = null;
    expect(await s.getToken({ forceRefresh: true })).toBeNull();
    expect(s.getSnapshot().status).toBe("signedOut");
  });

  it("logs out this session, or every session", async () => {
    api.startSession("ann@acme.example");
    const { store: s } = store();
    await s.restore();
    await s.signOut();
    expect(api.calls.logout).toBe(1);
    expect(api.signedInEmail).toBeNull();
    expect(s.getSnapshot().status).toBe("signedOut");

    api.startSession("ann@acme.example");
    const { store: t } = store();
    await t.restore();
    await t.signOutEverywhere();
    expect(api.calls.logoutAll).toBe(1);
    expect(t.getSnapshot().status).toBe("signedOut");
  });
});

describe("withToken", () => {
  class Unauthorized extends Error {}

  it("refreshes once after a 401 and retries once", async () => {
    api.startSession("ann@acme.example");
    const { store: s } = store();
    await s.restore();
    const seen: string[] = [];
    const result = await withToken(
      (o) => s.getToken(o),
      async (token) => {
        seen.push(token);
        if (seen.length === 1) throw new Unauthorized();
        return "ok";
      },
      (e) => e instanceof Unauthorized,
      () => new Unauthorized(),
    );
    expect(result).toBe("ok");
    expect(seen).toHaveLength(2);
    expect(seen[0]).not.toBe(seen[1]);
  });

  it("gives up after the second 401", async () => {
    api.startSession("ann@acme.example");
    const { store: s } = store();
    await s.restore();
    let calls = 0;
    await expect(
      withToken(
        (o) => s.getToken(o),
        async () => {
          calls += 1;
          throw new Unauthorized();
        },
        (e) => e instanceof Unauthorized,
        () => new Unauthorized(),
      ),
    ).rejects.toBeInstanceOf(Unauthorized);
    expect(calls).toBe(2);
  });
});

it("sends the CSRF header and credentials on every call", async () => {
  const fetchSpy = vi.spyOn(globalThis, "fetch");
  const client = createAuthClient("http://auth.test");
  await client.requestCode("ann@acme.example", "en");
  await client.logout();
  const inits = fetchSpy.mock.calls.map(([, init]) => init);
  expect(inits.map((i) => (i?.headers as Record<string, string>)["X-Requested-With"])).toEqual(["fetch", "fetch"]);
  expect(inits.map((i) => i?.credentials)).toEqual(["include", "include"]);
  fetchSpy.mockRestore();
});
