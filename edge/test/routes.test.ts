import { describe, expect, it } from "vitest";

import { canonicalPath, matchRoute, routeFor, validateRoutes, type RouteSpec } from "../src/routes.js";

const routes: RouteSpec[] = [
  { prefix: "/webhooks/example/", domain: "example", origin: "https://i" },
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
    ["/webhooks/example/abc", "/webhooks/example/"],
  ])("%s -> %s (longest prefix on a segment boundary)", (path, prefix) => {
    expect(matchRoute(routes, path)?.prefix).toBe(prefix);
  });

  it.each(["/workspaces", "/webhooks/example", "/webhooks/examplex/a", "/", ""])("%s -> none", (path) => {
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

describe("canonicalPath", () => {
  it.each([
    ["/workspace", "/workspace"],
    ["//workspace//me", "/workspace/me"],
    ["/%77orkspace/%7Eme", "/workspace/~me"],
    ["/workspace/a%20b", "/workspace/a%20b"],
    ["/workspace/a%c3%a9", "/workspace/a%C3%A9"],
    ["/workspace/", "/workspace/"],
  ])("%s -> %s", (input, out) => {
    expect(canonicalPath(input)).toBe(out);
  });

  it.each([
    "/billing%2Fadmin/x",
    "/billing%2fadmin/x",
    "/billing%5Cadmin",
    "/billing/%25%36%31dmin",
    "/billing/admin%00",
    "/billing/admin%0A",
    "/billing/%zz",
    "/billing/admin./x",
    "/billing/admin%2E/x",
    "/billing/x/.",
    "/billing\\admin",
  ])("%s -> refused", (input) => {
    expect(canonicalPath(input)).toBeNull();
  });
});

describe("routeFor", () => {
  const withAdmin: RouteSpec[] = [
    ...routes,
    { prefix: "/billing", domain: "billing", origin: "https://b" },
    { prefix: "/billing/admin/", domain: "billing", origin: "https://b", access: true },
  ];

  it("keeps ids in any case on the same route", () => {
    expect(routeFor(withAdmin, "/billing/admin/workspaces/WS_Ab")?.prefix).toBe("/billing/admin/");
  });

  it.each(["/billing/ADMIN/x", "/Billing/admin/x", "/workspace/Email-Check"])(
    "%s (case variant of another route) -> none",
    (path) => {
      expect(routeFor(withAdmin, path)).toBeUndefined();
    },
  );
});
