// Seam 5 (edge Worker): routing, SigV4 signing, raw body passthrough, CORS,
// rate limiting. Runs in workerd (Miniflare) with a recording upstream.

import { describe, expect, it } from "vitest";

import fixture from "../../backend/features/billing/tests/fixtures/paddle_webhooks/subscription_created_pro_monthly.json?raw";
import paddleFixture from "../../backend/features/billing/tests/fixtures/paddle_webhooks/subscription_created_pro_monthly.json?raw";
import { handle } from "../src/proxy.js";
import {
  APP_ORIGIN,
  BILLING_URL,
  FAKE_CREDENTIALS,
  EXAMPLE_URL,
  WORKSPACE_URL,
  hubSignature,
  paddleSignature,
  recordingDeps,
  sha256,
  sigV4Signature,
  testEnv,
} from "./helpers.js";

/** Fake HMAC secret of a hub-signed webhook. */
const APP_SECRET = "fake-app-secret-for-tests";
/** Test webhook secret of the billing Seam-1 tests (backend/features/billing/tests/common). */
const PADDLE_SECRET = "pdl_ntfset_fake_secret";
const API = "https://api.example.test";

describe("routing", () => {
  it.each([
    ["/webhooks/example/conn-1", `${EXAMPLE_URL}/webhooks/example/conn-1`],
    ["/workspace", `${WORKSPACE_URL}/workspace`],
    ["/workspace/me", `${WORKSPACE_URL}/workspace/me`],
    ["/workspace/email-check", `${WORKSPACE_URL}/workspace/email-check`],
    ["/workspace//me?x=1&y=%20", `${WORKSPACE_URL}/workspace/me?x=1&y=%20`],
    ["/%77orkspace/m%65", `${WORKSPACE_URL}/workspace/me`],
    ["/workspace/a%20b", `${WORKSPACE_URL}/workspace/a%20b`],
    ["/billing", `${BILLING_URL}/billing`],
    ["/billing/checkout", `${BILLING_URL}/billing/checkout`],
    ["/billing/admin/workspaces/ws_1/overrides", `${BILLING_URL}/billing/admin/workspaces/ws_1/overrides`],
    ["/billing/webhooks/paddle", `${BILLING_URL}/billing/webhooks/paddle`],
  ])("%s -> %s", async (path, target) => {
    const deps = recordingDeps();
    const res = await handle(new Request(`${API}${path}`), testEnv(), deps);
    expect(res.status).toBe(200);
    expect(deps.calls.map((c) => c.request.url)).toEqual([target]);
  });

  it.each(["/", "/workspaces", "/webhooks/example", "/webhook", "/admin/x", "/Workspace"])(
    "unknown path %s -> 404, nothing forwarded",
    async (path) => {
      const deps = recordingDeps();
      const res = await handle(new Request(`${API}${path}`), testEnv(), deps);
      expect(res.status).toBe(404);
      expect(await res.json()).toEqual({ code: "not_found" });
      expect(deps.calls).toHaveLength(0);
    },
  );

  it.each(["/workspace%2Fme", "/workspace/me.", "/workspace/%00"])(
    "path trick %s -> 400 bad_path, nothing forwarded",
    async (path) => {
      const deps = recordingDeps();
      const res = await handle(new Request(`${API}${path}`), testEnv(), deps);
      expect(res.status).toBe(400);
      expect(await res.json()).toEqual({ code: "bad_path" });
      expect(deps.calls).toHaveLength(0);
    },
  );

  it("passes the upstream status, headers and body back", async () => {
    const deps = recordingDeps(
      () =>
        new Response('{"code":"unauthorized"}', {
          status: 401,
          headers: { "content-type": "application/json", "www-authenticate": "Bearer" },
        }),
    );
    const res = await handle(new Request(`${API}/workspace`), testEnv(), deps);
    expect(res.status).toBe(401);
    expect(res.headers.get("www-authenticate")).toBe("Bearer");
    expect(await res.text()).toBe('{"code":"unauthorized"}');
  });

  it("passes the refresh cookie and the client's Cookie/Origin/X-Requested-With through", async () => {
    const cookie = "saas_template_refresh=abc; Path=/auth; Max-Age=60; HttpOnly; Secure; SameSite=Strict";
    const deps = recordingDeps(() => new Response("{}", { status: 200, headers: { "set-cookie": cookie } }));
    const req = new Request(`${API}/workspace`, {
      method: "POST",
      headers: {
        cookie: "saas_template_refresh=old",
        origin: "http://localhost:3000",
        "x-requested-with": "fetch",
      },
    });
    const res = await handle(req, testEnv(), deps);
    expect(res.headers.getSetCookie()).toEqual([cookie]);
    const sent = deps.calls[0].request.headers;
    expect(sent.get("cookie")).toBe("saas_template_refresh=old");
    expect(sent.get("origin")).toBe("http://localhost:3000");
    expect(sent.get("x-requested-with")).toBe("fetch");
  });

  it("passes the Google sign-in redirect (302, Location, both cookies) to the browser", async () => {
    // GET /auth/oidc/google/callback: a top-level navigation (no Origin, no CSRF header).
    const env = testEnv({
      ROUTES: [{ prefix: "/auth/", domain: "auth", origin: WORKSPACE_URL, rateLimit: true }],
    });
    const cookies = [
      "saas_template_refresh=abc; Path=/auth; Max-Age=60; HttpOnly; Secure; SameSite=Strict",
      "saas_template_oidc=; Path=/auth/oidc; Max-Age=0; HttpOnly; Secure; SameSite=Lax",
    ];
    const deps = recordingDeps(() => {
      const headers = new Headers({ location: `${APP_ORIGIN}/en/sign-in` });
      for (const c of cookies) headers.append("set-cookie", c);
      return new Response(null, { status: 302, headers });
    });
    const query = "?code=c&state=s";
    const req = new Request(`${API}/auth/oidc/google/callback${query}`, {
      headers: { cookie: "saas_template_oidc=s" },
    });
    const res = await handle(req, env, deps);
    expect(res.status).toBe(302);
    expect(res.headers.get("location")).toBe(`${APP_ORIGIN}/en/sign-in`);
    expect(res.headers.getSetCookie()).toEqual(cookies);
    const sent = deps.calls[0].request;
    expect(new URL(sent.url).search).toBe(query);
    expect(sent.method).toBe("GET");
    expect(sent.headers.get("cookie")).toBe("saas_template_oidc=s");
    expect(sent.redirect).toBe("manual");
  });

  it("does not follow upstream redirects", async () => {
    const deps = recordingDeps();
    await handle(new Request(`${API}/workspace`), testEnv(), deps);
    expect(deps.calls[0].request.redirect).toBe("manual");
  });

  it("answers 502 when the upstream is unreachable", async () => {
    const deps = recordingDeps();
    deps.fetch = async () => {
      throw new TypeError("connection refused");
    };
    const res = await handle(new Request(`${API}/workspace`), testEnv(), deps);
    expect(res.status).toBe(502);
    expect(await res.json()).toEqual({ code: "bad_gateway" });
  });

  it("refuses a malformed route table", async () => {
    await expect(
      handle(new Request(`${API}/x`), testEnv({ ROUTES: [{ prefix: "x" }] }), recordingDeps()),
    ).rejects.toThrow(/ROUTES\[0\]/);
  });
});

describe("SigV4 signing", () => {
  const amzDate = "20261227T101112Z";

  it("signs host, x-amz-date and the payload hash for service lambda (known clock)", async () => {
    const body = '{"email":"a@example.com"}';
    const deps = recordingDeps();
    await handle(
      new Request(`${API}/workspace/email-check`, {
        method: "POST",
        headers: { "content-type": "application/json", "accept-encoding": "gzip" },
        body,
      }),
      testEnv(),
      deps,
    );
    const h = deps.calls[0].request.headers;
    const payloadHash = await sha256(body);
    expect(h.get("x-amz-date")).toBe(amzDate);
    expect(h.get("x-amz-content-sha256")).toBe(payloadHash);

    const host = new URL(WORKSPACE_URL).host;
    const canonicalRequest = [
      "POST",
      "/workspace/email-check",
      "",
      `host:${host}`,
      `x-amz-content-sha256:${payloadHash}`,
      `x-amz-date:${amzDate}`,
      "",
      "host;x-amz-content-sha256;x-amz-date",
      payloadHash,
    ].join("\n");
    const signature = await sigV4Signature({
      canonicalRequest,
      amzDate,
      region: "us-east-1",
      service: "lambda",
      secretAccessKey: FAKE_CREDENTIALS.secretAccessKey,
    });
    expect(h.get("authorization")).toBe(
      `AWS4-HMAC-SHA256 Credential=${FAKE_CREDENTIALS.accessKeyId}/20261227/us-east-1/lambda/aws4_request, ` +
        `SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature=${signature}`,
    );
  });

  it("canonicalizes the query string (sorted, RFC 3986) on a webhook verify GET", async () => {
    const deps = recordingDeps();
    const query = "hub.verify_token=t%2Bk&hub.mode=subscribe&hub.challenge=1158201444";
    await handle(new Request(`${API}/webhooks/example/conn-1?${query}`), testEnv(), deps);
    const req = deps.calls[0].request;
    expect(new URL(req.url).search).toBe(`?${query}`);
    const emptyHash = await sha256("");
    const canonicalRequest = [
      "GET",
      "/webhooks/example/conn-1",
      "hub.challenge=1158201444&hub.mode=subscribe&hub.verify_token=t%2Bk",
      `host:${new URL(EXAMPLE_URL).host}`,
      `x-amz-content-sha256:${emptyHash}`,
      `x-amz-date:${amzDate}`,
      "",
      "host;x-amz-content-sha256;x-amz-date",
      emptyHash,
    ].join("\n");
    const signature = await sigV4Signature({
      canonicalRequest,
      amzDate,
      region: "us-east-1",
      service: "lambda",
      secretAccessKey: FAKE_CREDENTIALS.secretAccessKey,
    });
    expect(req.headers.get("authorization")).toContain(`Signature=${signature}`);
  });

  it("takes the region from the Function URL host", async () => {
    const deps = recordingDeps();
    const env = testEnv({
      ROUTES: [{ prefix: "/workspace", domain: "workspace", origin: "https://abc.lambda-url.eu-west-1.on.aws" }],
    });
    await handle(new Request(`${API}/workspace`), env, deps);
    expect(deps.calls[0].request.headers.get("authorization")).toContain("/eu-west-1/lambda/aws4_request");
  });

  it("does not sign for a non-Function-URL origin (local backend)", async () => {
    const deps = recordingDeps();
    const env = testEnv({
      ROUTES: [{ prefix: "/workspace", domain: "workspace", origin: "http://localhost:8082" }],
      AWS_ACCESS_KEY_ID: undefined,
      AWS_SECRET_ACCESS_KEY: undefined,
    });
    const res = await handle(new Request(`${API}/workspace`), env, deps);
    expect(res.status).toBe(200);
    const h = deps.calls[0].request.headers;
    expect(deps.calls[0].request.url).toBe("http://localhost:8082/workspace");
    expect(h.has("x-amz-date")).toBe(false);
    expect(h.has("authorization")).toBe(false);
  });

  it("fails closed when the credentials are missing", async () => {
    const deps = recordingDeps();
    const env = testEnv({ AWS_SECRET_ACCESS_KEY: undefined });
    const res = await handle(new Request(`${API}/workspace`), env, deps);
    expect(res.status).toBe(500);
    expect(deps.calls).toHaveLength(0);
  });

  it("moves the client's bearer token to X-Client-Authorization", async () => {
    const deps = recordingDeps();
    await handle(
      new Request(`${API}/workspace`, {
        headers: { authorization: "Bearer user-token", "x-client-authorization": "Bearer forged" },
      }),
      testEnv(),
      deps,
    );
    const h = deps.calls[0].request.headers;
    expect(h.get("x-client-authorization")).toBe("Bearer user-token");
    expect(h.get("authorization")).toMatch(/^AWS4-HMAC-SHA256 /);
  });

  it("drops a client-sent X-Client-Authorization when there is no Authorization", async () => {
    const deps = recordingDeps();
    await handle(
      new Request(`${API}/workspace`, { headers: { "x-client-authorization": "Bearer forged" } }),
      testEnv(),
      deps,
    );
    expect(deps.calls[0].request.headers.has("x-client-authorization")).toBe(false);
  });
});

describe("raw body passthrough", () => {
  it("the fixture import is the exact file", async () => {
    expect(await sha256(fixture)).toBe(__FIXTURE_SHA256__);
  });

  it("forwards a hub-signed webhook byte-for-byte, so its HMAC still verifies", async () => {
    const bytes = new TextEncoder().encode(fixture);
    const signature = await hubSignature(APP_SECRET, bytes);
    const deps = recordingDeps(() => new Response(null, { status: 200 }));
    const res = await handle(
      new Request(`${API}/webhooks/example/conn-1`, {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-hub-signature-256": signature,
          "user-agent": "example-webhook-sender",
        },
        body: bytes,
      }),
      testEnv(),
      deps,
    );
    expect(res.status).toBe(200);
    const { request, body } = deps.calls[0];
    expect(body).toEqual(bytes);
    expect(await sha256(body)).toBe(__FIXTURE_SHA256__);
    // What the receiving Lambda does: HMAC over the received bytes with the secret.
    expect(request.headers.get("x-hub-signature-256")).toBe(signature);
    expect(await hubSignature(APP_SECRET, body)).toBe(signature);
    expect(request.headers.get("x-amz-content-sha256")).toBe(__FIXTURE_SHA256__);
    expect(request.headers.get("content-type")).toBe("application/json");
    expect(request.headers.get("user-agent")).toBe("example-webhook-sender");
  });

  it("forwards a signed Paddle webhook byte-for-byte with its Paddle-Signature, so it still verifies", async () => {
    const bytes = new TextEncoder().encode(paddleFixture);
    const signature = await paddleSignature(PADDLE_SECRET, 1_798_761_600, bytes);
    const deps = recordingDeps(() => new Response('{"status":"processed"}', { status: 200 }));
    const res = await handle(
      new Request(`${API}/billing/webhooks/paddle`, {
        method: "POST",
        // Server to server: no Origin, no Authorization.
        headers: { "content-type": "application/json", "paddle-signature": signature },
        body: bytes,
      }),
      testEnv(),
      deps,
    );
    expect(res.status).toBe(200);
    const { request, body } = deps.calls[0];
    expect(request.url).toBe(`${BILLING_URL}/billing/webhooks/paddle`);
    expect(body).toEqual(bytes);
    // What billing does: HMAC over `ts:` + the received bytes with the webhook secret.
    expect(request.headers.get("paddle-signature")).toBe(signature);
    expect(await paddleSignature(PADDLE_SECRET, 1_798_761_600, body)).toBe(signature);
    expect(request.headers.get("x-amz-content-sha256")).toBe(await sha256(bytes));
    expect(request.headers.has("x-client-authorization")).toBe(false);
  });

  it("keeps non-UTF-8 bytes, CRLF and trailing whitespace intact", async () => {
    const bytes = new Uint8Array([0xff, 0xfe, 0x00, 0x7b, 0x0d, 0x0a, 0x20, 0x20, 0x09, 0xc3, 0x28]);
    const deps = recordingDeps();
    await handle(
      new Request(`${API}/webhooks/example/conn-1`, { method: "POST", body: bytes }),
      testEnv(),
      deps,
    );
    expect(deps.calls[0].body).toEqual(bytes);
  });

  it("rejects bodies over the Function URL limit (6 MB)", async () => {
    const deps = recordingDeps();
    const res = await handle(
      new Request(`${API}/webhooks/example/conn-1`, {
        method: "POST",
        body: new Uint8Array(6 * 1024 * 1024 + 1),
      }),
      testEnv(),
      deps,
    );
    expect(res.status).toBe(413);
    expect(deps.calls).toHaveLength(0);
  });
});

describe("declared body size", () => {
  it("refuses a declared oversize body before reading it", async () => {
    const deps = recordingDeps();
    let pulled = 0;
    const stream = new ReadableStream<Uint8Array>({
      pull(c) {
        pulled += 1;
        c.enqueue(new Uint8Array(1024));
        c.close();
      },
    });
    const res = await handle(
      new Request(`${API}/webhooks/example/conn-1`, {
        method: "POST",
        headers: { "content-length": String(6 * 1024 * 1024 + 1) },
        body: stream,
        duplex: "half",
      } as RequestInit),
      testEnv(),
      deps,
    );
    expect(res.status).toBe(413);
    expect(await res.json()).toEqual({ code: "payload_too_large" });
    expect(deps.calls).toHaveLength(0);
    expect(pulled).toBeLessThanOrEqual(1);
  });
});

describe("forwarded headers", () => {
  it("strips hop-by-hop, client X-Forwarded-*, cf-* and x-amz-* headers; sets X-Forwarded-*", async () => {
    const deps = recordingDeps();
    await handle(
      new Request(`${API}/workspace`, {
        headers: {
          connection: "keep-alive, x-secret-hop",
          "keep-alive": "timeout=5",
          "x-secret-hop": "1",
          te: "trailers",
          upgrade: "h2c",
          "proxy-authorization": "Basic x",
          "x-forwarded-for": "6.6.6.6",
          "x-edge-client-ip": "6.6.6.6",
          "x-real-ip": "6.6.6.6",
          forwarded: "for=6.6.6.6",
          "cf-connecting-ip": "203.0.113.7",
          "cf-ray": "abc",
          "x-amz-security-token": "forged",
          "accept-language": "vi",
          "x-request-id": "req-1",
        },
      }),
      testEnv(),
      deps,
    );
    const h = deps.calls[0].request.headers;
    for (const name of [
      "connection",
      "keep-alive",
      "x-secret-hop",
      "te",
      "upgrade",
      "proxy-authorization",
      "x-real-ip",
      "forwarded",
      "cf-connecting-ip",
      "cf-ray",
      "x-amz-security-token",
    ]) {
      expect(h.has(name), name).toBe(false);
    }
    expect(h.get("x-edge-client-ip")).toBe("203.0.113.7");
    expect(h.get("x-forwarded-for")).toBe("203.0.113.7");
    expect(h.get("x-forwarded-host")).toBe("api.example.test");
    expect(h.get("x-forwarded-proto")).toBe("https");
    expect(h.get("accept-language")).toBe("vi");
    expect(h.get("x-request-id")).toBe("req-1");
  });

  it("drops hop-by-hop headers from the upstream response", async () => {
    const deps = recordingDeps(
      () => new Response("ok", { headers: { "keep-alive": "timeout=5", "x-kept": "1" } }),
    );
    const res = await handle(new Request(`${API}/workspace`), testEnv(), deps);
    expect(res.headers.has("keep-alive")).toBe(false);
    expect(res.headers.get("x-kept")).toBe("1");
  });
});

describe("CORS", () => {
  const preflight = (origin: string, path = "/workspace") =>
    new Request(`${API}${path}`, {
      method: "OPTIONS",
      headers: {
        origin,
        "access-control-request-method": "PATCH",
        "access-control-request-headers": "authorization, content-type",
      },
    });

  it("answers the preflight of an allowed origin at the edge", async () => {
    const deps = recordingDeps();
    const res = await handle(preflight(APP_ORIGIN), testEnv(), deps);
    expect(res.status).toBe(204);
    expect(res.headers.get("access-control-allow-origin")).toBe(APP_ORIGIN);
    expect(res.headers.get("access-control-allow-credentials")).toBe("true");
    expect(res.headers.get("access-control-allow-methods")).toContain("PATCH");
    expect(res.headers.get("access-control-allow-headers")).toBe("Authorization, Content-Type, X-Requested-With");
    expect(res.headers.get("access-control-max-age")).toBe("600");
    expect(res.headers.get("vary")).toBe("Origin");
    expect(deps.calls).toHaveLength(0);
  });

  it("accepts configured origins with a trailing slash in config", async () => {
    const res = await handle(preflight("http://localhost:3000"), testEnv(), recordingDeps());
    expect(res.status).toBe(204);
  });

  it("refuses the preflight of another origin", async () => {
    const deps = recordingDeps();
    const res = await handle(preflight("https://evil.example"), testEnv(), deps);
    expect(res.status).toBe(403);
    expect(res.headers.has("access-control-allow-origin")).toBe(false);
    expect(deps.calls).toHaveLength(0);
  });

  it("ignores `*` in the config", async () => {
    const res = await handle(
      preflight("https://evil.example"),
      testEnv({ CORS_ALLOWED_ORIGINS: "*" }),
      recordingDeps(),
    );
    expect(res.status).toBe(403);
  });

  it("forwards a plain OPTIONS (not a preflight) to the Lambda", async () => {
    const deps = recordingDeps();
    await handle(new Request(`${API}/workspace`, { method: "OPTIONS" }), testEnv(), deps);
    expect(deps.calls).toHaveLength(1);
  });

  it("replaces upstream CORS headers with the edge's", async () => {
    const deps = recordingDeps(
      () =>
        new Response("{}", {
          headers: {
            "access-control-allow-origin": "https://stale.example",
            "access-control-allow-methods": "GET",
            vary: "accept-encoding",
          },
        }),
    );
    const res = await handle(
      new Request(`${API}/workspace`, { headers: { origin: APP_ORIGIN } }),
      testEnv(),
      deps,
    );
    expect(res.headers.get("access-control-allow-origin")).toBe(APP_ORIGIN);
    expect(res.headers.get("access-control-allow-credentials")).toBe("true");
    expect(res.headers.has("access-control-allow-methods")).toBe(false);
    expect(res.headers.get("vary")).toBe("accept-encoding, Origin");
  });

  it("sends no CORS headers to another origin", async () => {
    const deps = recordingDeps(
      () => new Response("{}", { headers: { "access-control-allow-origin": "*" } }),
    );
    const res = await handle(
      new Request(`${API}/workspace`, { headers: { origin: "https://evil.example" } }),
      testEnv(),
      deps,
    );
    expect(res.headers.has("access-control-allow-origin")).toBe(false);
  });

  it("adds CORS headers to edge errors (404) for allowed origins", async () => {
    const res = await handle(
      new Request(`${API}/nope`, { headers: { origin: APP_ORIGIN } }),
      testEnv(),
      recordingDeps(),
    );
    expect(res.status).toBe(404);
    expect(res.headers.get("access-control-allow-origin")).toBe(APP_ORIGIN);
  });
});

describe("rate limiting", () => {
  function fakeLimiter(allow: number) {
    const keys: string[] = [];
    const limiter: RateLimit = {
      async limit({ key }) {
        keys.push(key);
        return { success: keys.filter((k) => k === key).length <= allow };
      },
    };
    return { limiter, keys };
  }
  const emailCheck = (ip: string) =>
    new Request(`${API}/workspace/email-check`, {
      method: "POST",
      headers: { "cf-connecting-ip": ip },
      body: "{}",
    });

  it("limits rate-limited routes per client IP with 429", async () => {
    const { limiter, keys } = fakeLimiter(2);
    const env = testEnv({ AUTH_RATE_LIMITER: limiter });
    const deps = recordingDeps();
    const statuses = [];
    for (let i = 0; i < 3; i++) statuses.push((await handle(emailCheck("198.51.100.1"), env, deps)).status);
    const other = await handle(emailCheck("198.51.100.2"), env, deps);
    expect(statuses).toEqual([200, 200, 429]);
    expect(other.status).toBe(200);
    expect(deps.calls).toHaveLength(3);
    expect(keys[0]).toBe("/workspace/email-check|198.51.100.1");
  });

  it("answers 429 with Retry-After and the rate_limited code", async () => {
    const { limiter } = fakeLimiter(0);
    const res = await handle(emailCheck("198.51.100.1"), testEnv({ AUTH_RATE_LIMITER: limiter }), recordingDeps());
    expect(res.status).toBe(429);
    expect(res.headers.get("retry-after")).toBe("60");
    expect(await res.json()).toEqual({ code: "rate_limited" });
  });

  // IN-01: a path trick must not pick the unlimited parent route.
  it.each([
    "/billing//checkout",
    "//billing/checkout",
    "/billing/./checkout",
    "/billing/%63heckout",
    "/billing/checkout/",
    "/workspace//email-check",
    "/workspace/./email-check",
    "/workspace/%65mail-check",
  ])("%s is rate limited like the canonical route", async (path) => {
    const { limiter, keys } = fakeLimiter(0);
    const deps = recordingDeps();
    const res = await handle(
      new Request(`${API}${path}`, { method: "POST", headers: { "cf-connecting-ip": "198.51.100.1" }, body: "{}" }),
      testEnv({
        AUTH_RATE_LIMITER: limiter,
        ROUTES: [...(testEnv().ROUTES as object[]), { prefix: "/billing/checkout", domain: "billing", origin: BILLING_URL, rateLimit: true }],
      }),
      deps,
    );
    expect(res.status).toBe(429);
    expect(keys).toHaveLength(1);
    expect(deps.calls).toHaveLength(0);
  });

  it.each(["/billing/CHECKOUT", "/Workspace/email-check", "/workspace/Email-Check", "/billing/checkout.", "/billing/checkout%2F"])(
    "%s (case or dot variant of a limited route) -> refused, nothing forwarded",
    async (path) => {
      const { limiter } = fakeLimiter(0);
      const deps = recordingDeps();
      const res = await handle(
        new Request(`${API}${path}`, { method: "POST", body: "{}" }),
        testEnv({
          AUTH_RATE_LIMITER: limiter,
          ROUTES: [...(testEnv().ROUTES as object[]), { prefix: "/billing/checkout", domain: "billing", origin: BILLING_URL, rateLimit: true }],
        }),
        deps,
      );
      expect([400, 404, 429]).toContain(res.status);
      expect(deps.calls).toHaveLength(0);
    },
  );

  it("does not limit other routes", async () => {
    const { limiter, keys } = fakeLimiter(0);
    const res = await handle(
      new Request(`${API}/workspace`),
      testEnv({ AUTH_RATE_LIMITER: limiter }),
      recordingDeps(),
    );
    expect(res.status).toBe(200);
    expect(keys).toHaveLength(0);
  });
});
