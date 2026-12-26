// The deployed entry point with the wrangler.jsonc bindings (local route
// table, CORS origins, the real Rate Limiting binding in Miniflare).

import { env } from "cloudflare:workers";
import { afterEach, describe, expect, it, vi } from "vitest";

import worker from "../src/index.js";

const call = (request: Request) =>
  worker.fetch(request as Parameters<typeof worker.fetch>[0], env);

const API = "https://api.example.test";

afterEach(() => vi.restoreAllMocks());

describe("worker entry (wrangler.jsonc bindings)", () => {
  it("routes /workspace to the local workspace server, unsigned", async () => {
    const upstream = vi.spyOn(globalThis, "fetch").mockImplementation(async () => new Response("{}"));
    const res = await call(
      new Request(`${API}/workspace`, { headers: { origin: "http://localhost:3000" } }),
    );
    expect(res.status).toBe(200);
    expect(res.headers.get("access-control-allow-origin")).toBe("http://localhost:3000");
    const sent = upstream.mock.calls[0][0] as Request;
    expect(sent.url).toBe("http://localhost:8082/workspace");
    expect(sent.headers.has("authorization")).toBe(false);
  });

  it("routes billing admin overrides and the Paddle webhook to the local billing server", async () => {
    const upstream = vi.spyOn(globalThis, "fetch").mockImplementation(async () => new Response("{}"));
    await call(new Request(`${API}/billing/admin/workspaces/ws_1`));
    await call(new Request(`${API}/billing/webhooks/paddle`, { method: "POST", body: "{}" }));
    expect(upstream.mock.calls.map((c) => (c[0] as Request).url)).toEqual([
      "http://localhost:8083/billing/admin/workspaces/ws_1",
      "http://localhost:8083/billing/webhooks/paddle",
    ]);
  });

  it("answers preflights without calling a backend", async () => {
    const upstream = vi.spyOn(globalThis, "fetch");
    const res = await call(
      new Request(`${API}/workspace/me`, {
        method: "OPTIONS",
        headers: { origin: "http://localhost:3000", "access-control-request-method": "PATCH" },
      }),
    );
    expect(res.status).toBe(204);
    expect(upstream).not.toHaveBeenCalled();
  });

  it("404s unknown paths", async () => {
    const res = await call(new Request(`${API}/nope`));
    expect(res.status).toBe(404);
  });

  it("rate limits the email check per IP with the Rate Limiting binding", async () => {
    vi.spyOn(globalThis, "fetch").mockImplementation(async () => new Response('{"allowed":true}'));
    const send = () =>
      call(
        new Request(`${API}/workspace/email-check`, {
          method: "POST",
          headers: { "cf-connecting-ip": "192.0.2.10", "content-type": "application/json" },
          body: '{"email":"a@example.com"}',
        }),
      );
    const statuses: number[] = [];
    for (let i = 0; i < 21; i++) statuses.push((await send()).status);
    // wrangler.jsonc: 20 per 60 s.
    expect(statuses.slice(0, 20).every((s) => s === 200)).toBe(true);
    expect(statuses[20]).toBe(429);
  });
});
