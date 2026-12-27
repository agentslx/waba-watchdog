import { describe, expect, it } from "vitest";

import { matchRoute, validateRoutes, type RouteSpec } from "../src/routes.js";

const routes: RouteSpec[] = [
  { prefix: "/webhooks/meta/", domain: "ingest", origin: "https://i" },
  { prefix: "/workspace", domain: "workspace", origin: "https://w" },
  { prefix: "/workspace/email-check", domain: "workspace", origin: "https://w", rateLimit: true },
];

describe("matchRoute", () => {
  it.each([
    ["/workspace", "/workspace"],
    ["/workspace/", "/workspace"],
    ["/workspace/me", "/workspace"],
    ["/workspace/email-check", "/workspace/email-check"],
    ["/workspace/email-check/x", "/workspace/email-check"],
    ["/workspace/email-checker", "/workspace"],
    ["/webhooks/meta/abc", "/webhooks/meta/"],
  ])("%s -> %s (longest prefix on a segment boundary)", (path, prefix) => {
    expect(matchRoute(routes, path)?.prefix).toBe(prefix);
  });

  it.each(["/workspaces", "/webhooks/meta", "/webhooks/metax/a", "/", ""])("%s -> none", (path) => {
    expect(matchRoute(routes, path)).toBeUndefined();
  });
});

describe("validateRoutes", () => {
  it("normalizes origins and the rateLimit flag", () => {
    expect(
      validateRoutes([{ prefix: "/a", domain: "a", origin: "https://x.lambda-url.us-east-1.on.aws/" }]),
    ).toEqual([
      { prefix: "/a", domain: "a", origin: "https://x.lambda-url.us-east-1.on.aws", rateLimit: false, access: false },
    ]);
  });

  it.each([
    [{}],
    [[{ prefix: "a", domain: "a", origin: "https://x" }]],
    [[{ prefix: "/a", domain: "a" }]],
    [[{ prefix: "/a", domain: "a", origin: "https://x/base" }]],
    [[{ prefix: "/a", domain: "a", origin: "not a url" }]],
  ])("rejects %j", (value) => {
    expect(() => validateRoutes(value)).toThrow();
  });
});
