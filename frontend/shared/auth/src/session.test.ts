import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { AuthError, createAuthClient, isMfaRequired, type Session } from "./client.ts";
import { REFRESH_MARGIN_MS, SessionStore, withToken } from "./session.ts";
import { ACCESS_TOKEN_SECONDS, MOCK_CODE, MOCK_TOTP_CODE, MockAuthApi, mockRecoveryCodes } from "./testing.ts";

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
    const session = (await s.verifyCode("ann@acme.example", MOCK_CODE)) as Session;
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

describe("two-step verification (TOTP)", () => {
  const client = () => createAuthClient("http://auth.test/");

  it("asks for step 2 after the email code, then signs in with a TOTP code", async () => {
    api.seedUser("op@watchdog.example", ["admin"], { totp: true });
    const { store: s } = store();
    await s.restore();
    await s.requestCode("op@watchdog.example", "en");
    const result = await s.verifyCode("op@watchdog.example", MOCK_CODE);
    expect(isMfaRequired(result)).toBe(true);
    expect(s.getSnapshot()).toEqual({ status: "signedOut", user: null, mfaPending: true });
    expect(await s.getToken()).toBeNull();

    await expect(s.verifyMfa("000000")).rejects.toMatchObject({ status: 401, code: "invalid_code" });
    expect(s.getSnapshot().mfaPending).toBe(true);
    await s.verifyMfa(MOCK_TOTP_CODE);
    expect(s.getSnapshot().status).toBe("signedIn");
    expect(api.claims(`Bearer ${await s.getToken()}`)).toMatchObject({ amr: ["email", "otp"] });
  });

  it("goes back to step 1 when the challenge expired", async () => {
    const { store: s } = store();
    await s.restore();
    s.markMfaPending();
    await expect(s.verifyMfa(MOCK_TOTP_CODE)).rejects.toMatchObject({ code: "mfa_expired" });
    expect(s.getSnapshot()).toEqual({ status: "signedOut", user: null });
  });

  it("accepts a recovery code once", async () => {
    api.seedUser("op@watchdog.example", ["admin"], { totp: true });
    const [first] = mockRecoveryCodes(1);
    api.pendingMfaEmail = "op@watchdog.example";
    const { store: s } = store();
    await s.restore();
    s.markMfaPending();
    await s.verifyMfa(first!);
    expect(s.getSnapshot().status).toBe("signedIn");
    api.pendingMfaEmail = "op@watchdog.example";
    await expect(client().verifyMfa(first!)).rejects.toMatchObject({ code: "invalid_code" });
  });

  it("enrolls with a bearer token: status, start, confirm, regenerate, disable", async () => {
    api.startSession("ann@acme.example");
    const c = client();
    const { access_token: token } = await c.refresh();
    expect(await c.totpStatus(token)).toEqual({ enabled: false, recovery_codes_left: 0 });
    const enrollment = await c.startTotpEnrollment(token);
    expect(enrollment.otpauth_uri).toMatch(/^otpauth:\/\/totp\/WABA%20Watchdog:ann%40acme\.example\?/);
    await expect(c.confirmTotp(token, "000000")).rejects.toMatchObject({ status: 422, code: "invalid_code" });
    const codes = await c.confirmTotp(token, MOCK_TOTP_CODE);
    expect(codes).toHaveLength(10);
    await expect(c.startTotpEnrollment(token)).rejects.toMatchObject({ code: "mfa_already_enabled" });
    const fresh = await c.regenerateRecoveryCodes(token, codes[0]!);
    expect(fresh).not.toContain(codes[1]);
    await c.disableTotp(token, MOCK_TOTP_CODE);
    expect(await c.totpStatus(token)).toEqual({ enabled: false, recovery_codes_left: 0 });
    await expect(c.totpStatus("mock.unknown")).rejects.toMatchObject({ status: 401, code: "unauthorized" });
  });
});
