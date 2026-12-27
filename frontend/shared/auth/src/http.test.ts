import { afterEach, describe, expect, it, vi } from "vitest";
import { check, createJsonApi, decoder, JsonApiError } from "./http.ts";

const CODES = ["unauthorized", "not_found", "network", "generic"] as const;
type Code = (typeof CODES)[number];
class TestError extends JsonApiError<Code> {}
const api = createJsonApi(CODES, TestError);
const decodeThing = decoder<{ id: string; n: number }>("thing", check.shape({ id: check.string, n: check.number }));

function respond(status: number, body: unknown) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } })),
  );
}

const failure = (p: Promise<unknown>) => p.then(() => null, (e: unknown) => e as TestError);

afterEach(() => vi.unstubAllGlobals());

describe("JSON API client", () => {
  it("returns a body that passes its check", async () => {
    respond(200, { id: "123", n: 1, extra: true });
    await expect(api.request("https://api.test/x", "GET", "t", undefined, decodeThing)).resolves.toMatchObject({ id: "123", n: 1 });
  });

  it("fails a changed or partial body at the client edge as `generic`", async () => {
    respond(200, { id: 123 });
    const e = await failure(api.request("https://api.test/x", "GET", "t", undefined, decodeThing));
    expect(e).toBeInstanceOf(TestError);
    expect(e?.code).toBe("generic");
  });

  it("keeps known error codes, maps unknown ones to `generic`, fetch failures to `network`", async () => {
    respond(404, { code: "not_found" });
    expect((await failure(api.request("https://api.test/x", "GET", null)))?.code).toBe("not_found");
    respond(400, { code: "something_new" });
    expect((await failure(api.request("https://api.test/x", "GET", null)))?.code).toBe("generic");
    vi.stubGlobal("fetch", vi.fn(async () => Promise.reject(new TypeError("offline"))));
    expect((await failure(api.request("https://api.test/x", "GET", null)))?.code).toBe("network");
  });

  it("keeps the error body for codes that carry more fields", async () => {
    respond(400, { code: "not_found", line: 3 });
    expect((await failure(api.request("https://api.test/x", "GET", null)))?.body).toEqual({ code: "not_found", line: 3 });
  });

  it("retries once with a fresh token after a 401", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(new Response(JSON.stringify({ code: "unauthorized" }), { status: 401 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({ id: "1", n: 2 }), { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);
    const getToken = vi.fn(async (o?: { forceRefresh?: boolean }) => (o?.forceRefresh ? "fresh" : "old"));
    const got = await api.authorized({ getToken }, (token) => api.request(`https://api.test/${token}`, "GET", token, undefined, decodeThing));
    expect(got.n).toBe(2);
    expect(fetchMock).toHaveBeenLastCalledWith("https://api.test/fresh", expect.anything());
  });
});
