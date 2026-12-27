// Cloudflare Access on the admin API routes: the Worker verifies the signed
// `Cf-Access-Jwt-Assertion` (team JWKS, audience tag) before proxying.

import { beforeAll, beforeEach, describe, expect, it } from "vitest";

import { clearJwksCache } from "../src/access.js";
import { handle } from "../src/proxy.js";
import { APP_ORIGIN, BILLING_URL, recordingDeps, testEnv } from "./helpers.js";

const API = "https://api.example.test";
const ADMIN_URL = "https://admin0fake0id.lambda-url.us-east-1.on.aws";
const TEAM = "https://saas-template-test.cloudflareaccess.com";
const AUD = "fake-access-aud-tag-0000";
const NOW = new Date("2026-12-27T10:11:12.345Z");
const SECS = Math.floor(NOW.getTime() / 1000);

let keys: CryptoKeyPair;
let otherKeys: CryptoKeyPair;
let jwk: JsonWebKey;

const RSA = { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" };

beforeAll(async () => {
  keys = (await crypto.subtle.generateKey(RSA, true, ["sign", "verify"])) as CryptoKeyPair;
  otherKeys = (await crypto.subtle.generateKey(RSA, true, ["sign", "verify"])) as CryptoKeyPair;
  jwk = (await crypto.subtle.exportKey("jwk", keys.publicKey)) as JsonWebKey;
});
beforeEach(() => clearJwksCache());

const b64url = (bytes: Uint8Array) =>
  btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const enc = (v: unknown) => b64url(new TextEncoder().encode(JSON.stringify(v)));

async function jwt(claims: Record<string, unknown>, opts: { kid?: string; key?: CryptoKey; alg?: string } = {}) {
  const head = enc({ alg: opts.alg ?? "RS256", kid: opts.kid ?? "kid-1", typ: "JWT" });
  const body = enc({ aud: [AUD], iss: TEAM, exp: SECS + 600, iat: SECS, email: "op@watchdog.example", ...claims });
  const sig = await crypto.subtle.sign("RSASSA-PKCS1-v1_5", opts.key ?? keys.privateKey, new TextEncoder().encode(`${head}.${body}`));
  return `${head}.${body}.${b64url(new Uint8Array(sig))}`;
}

const env = (over = {}) =>
  testEnv({
    ROUTES: [
      { prefix: "/billing", domain: "billing", origin: BILLING_URL },
      { prefix: "/billing/admin/", domain: "billing", origin: BILLING_URL, access: true },
      { prefix: "/admin", domain: "admin", origin: ADMIN_URL, access: true },
    ],
    ACCESS_TEAM_DOMAIN: "saas-template-test.cloudflareaccess.com",
    ACCESS_AUD: AUD,
    ...over,
  });

/** Upstream + the team's JWKS endpoint. */
function deps() {
  let jwksCalls = 0;
  const d = recordingDeps((r) => {
    if (r.url === `${TEAM}/cdn-cgi/access/certs`) {
      jwksCalls += 1;
      return Response.json({ keys: [{ ...jwk, kid: "kid-1", alg: "RS256", use: "sig" }] });
    }
    return new Response("{}");
  }, NOW);
  return Object.assign(d, { jwksCalls: () => jwksCalls, upstream: () => d.calls.filter((c) => !c.request.url.startsWith(TEAM)) });
}

const get = (path: string, token?: string) =>
  new Request(`${API}${path}`, token ? { headers: { "Cf-Access-Jwt-Assertion": token } } : {});

describe("Cloudflare Access on admin routes", () => {
  it("a valid Access JWT passes to the Lambda (cached keys)", async () => {
    const d = deps();
    const token = await jwt({});
    expect((await handle(get("/admin/me", token), env(), d)).status).toBe(200);
    expect((await handle(get("/billing/admin/founding", token), env(), d)).status).toBe(200);
    expect(d.upstream().map((c) => c.request.url)).toEqual([
      `${ADMIN_URL}/admin/me`,
      `${BILLING_URL}/billing/admin/founding`,
    ]);
    // The Access header is not forwarded (cf-* headers are the edge's).
    expect(d.upstream()[0]!.request.headers.has("cf-access-jwt-assertion")).toBe(false);
    expect(d.jwksCalls()).toBe(1);
  });

  it.each([
    ["no token", async () => undefined],
    ["garbage", async () => "not.a.jwt"],
    ["wrong audience", () => jwt({ aud: ["other-app"] })],
    ["wrong issuer", () => jwt({ iss: "https://evil.cloudflareaccess.com" })],
    ["expired", () => jwt({ exp: SECS - 120 })],
    ["not yet valid", () => jwt({ nbf: SECS + 600 })],
    ["unknown key", () => jwt({}, { kid: "kid-9" })],
    ["bad signature", () => jwt({}, { key: otherKeys.privateKey })],
    ["alg none", () => jwt({}, { alg: "none" })],
  ])("%s -> 401 access_required, nothing forwarded", async (_, token) => {
    const d = deps();
    const res = await handle(get("/admin/workspaces", await token()), env(), d);
    expect(res.status).toBe(401);
    expect(await res.json()).toEqual({ code: "access_required" });
    expect(d.upstream()).toHaveLength(0);
  });

  it("other routes need no Access token", async () => {
    const d = deps();
    expect((await handle(get("/billing"), env(), d)).status).toBe(200);
    expect(d.jwksCalls()).toBe(0);
  });

  it("fails closed when the Access config is missing; ACCESS_DISABLED skips the check", async () => {
    const d = deps();
    const res = await handle(get("/admin/me"), env({ ACCESS_TEAM_DOMAIN: undefined }), d);
    expect(res.status).toBe(500);
    expect(await res.json()).toEqual({ code: "edge_misconfigured" });
    expect(d.upstream()).toHaveLength(0);

    const local = await handle(get("/admin/me"), env({ ACCESS_TEAM_DOMAIN: undefined, ACCESS_DISABLED: "true" }), d);
    expect(local.status).toBe(200);
  });

  it("JWKS down -> 503, not forwarded", async () => {
    const d = recordingDeps(() => new Response("down", { status: 500 }), NOW);
    const res = await handle(get("/admin/me", await jwt({})), env(), d);
    expect(res.status).toBe(503);
    expect(d.calls.filter((c) => !c.request.url.startsWith(TEAM))).toHaveLength(0);
  });

  it("access-return sends the browser back to an allowed origin only", async () => {
    const d = deps();
    const token = await jwt({});
    const back = await handle(
      get(`/admin/access-return?to=${encodeURIComponent(`${APP_ORIGIN}/workspaces?q=x`)}`, token),
      env(),
      d,
    );
    expect(back.status).toBe(302);
    expect(back.headers.get("location")).toBe(`${APP_ORIGIN}/workspaces?q=x`);

    const open = await handle(get(`/admin/access-return?to=${encodeURIComponent("https://evil.example/")}`, token), env(), d);
    expect(open.status).toBe(400);
    expect(d.upstream()).toHaveLength(0);
  });

  // IN-01: a path trick must not pick the open `/billing` route and still
  // reach the admin handlers behind it.
  it.each([
    "/billing//admin/workspaces/ws_1",
    "//billing/admin/workspaces/ws_1",
    "/billing/./admin/workspaces/ws_1",
    "/billing/x/../admin/workspaces/ws_1",
    "/billing/%2e/admin/workspaces/ws_1",
    "/billing/%61dmin/workspaces/ws_1",
    "/billing/admin%2Fworkspaces/ws_1",
    "/billing/ADMIN/workspaces/ws_1",
    "/billing/Admin/workspaces/ws_1",
    "/billing/admin./workspaces/ws_1",
    "/billing/admin%2e/workspaces/ws_1",
    "/billing/admin%5Cworkspaces/ws_1",
    "/billing\\admin/workspaces/ws_1",
    "//admin/me",
    "/./admin/me",
    "/%2Fadmin/me",
    "/%61dmin/me",
    "/ADMIN/me",
    "/admin./me",
    "/admin%00/me",
  ])("%s without an Access JWT -> refused, nothing forwarded", async (path) => {
    const d = deps();
    const res = await handle(get(path), env(), d);
    expect([400, 401, 404]).toContain(res.status);
    expect(d.upstream()).toHaveLength(0);
  });

  it.each([
    ["/billing//admin/workspaces/ws_1", `${BILLING_URL}/billing/admin/workspaces/ws_1`],
    ["/billing/%61dmin/workspaces/ws_1", `${BILLING_URL}/billing/admin/workspaces/ws_1`],
    ["//admin/me", `${ADMIN_URL}/admin/me`],
    ["/./admin/me", `${ADMIN_URL}/admin/me`],
  ])("%s with a valid Access JWT -> forwarded as the checked path %s", async (path, target) => {
    const d = deps();
    const res = await handle(get(path, await jwt({})), env(), d);
    expect(res.status).toBe(200);
    expect(d.upstream().map((c) => c.request.url)).toEqual([target]);
  });

  it("an unknown kid refetches the JWKS at most once a minute", async () => {
    const d = deps();
    await handle(get("/admin/me", await jwt({})), env(), d);
    expect(d.jwksCalls()).toBe(1);
    for (let i = 0; i < 5; i++) {
      const res = await handle(get("/admin/me", await jwt({}, { kid: `kid-random-${i}` })), env(), d);
      expect(res.status).toBe(401);
    }
    expect(d.jwksCalls()).toBe(2);
    expect(d.upstream()).toHaveLength(1);
  });

  it("preflights are answered without a token", async () => {
    const d = deps();
    const res = await handle(
      new Request(`${API}/admin/me`, {
        method: "OPTIONS",
        headers: { Origin: APP_ORIGIN, "Access-Control-Request-Method": "GET" },
      }),
      env(),
      d,
    );
    expect(res.status).toBe(204);
  });
});
