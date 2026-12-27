// Pulumi mock tests for the edge Worker resources (Cloudflare + the IAM
// invoker user). No AWS or Cloudflare calls.

import * as pulumi from "@pulumi/pulumi";
import { beforeAll, describe, expect, it } from "vitest";

import type { EdgeArgs } from "../src/edge.js";
import type { DomainSpec } from "../src/domains.js";

interface Recorded {
  type: string;
  name: string;
  inputs: Record<string, any>;
}

const recorded: Recorded[] = [];

pulumi.runtime.setMocks(
  {
    newResource(args) {
      recorded.push({ type: args.type, name: args.name, inputs: args.inputs });
      const name = args.inputs.name ?? args.name;
      return {
        id: `${args.name}-id`,
        state: {
          ...args.inputs,
          name,
          arn: `arn:aws:iam::123456789012:user/${name}`,
          secret: "fake-secret-from-mock",
        },
      };
    },
    call(args) {
      return args.inputs;
    },
  },
  "saas-template",
  "dev",
  false,
);

const testDomains: DomainSpec[] = [
  {
    name: "example",
    routes: [{ prefix: "/webhooks/example/" }],
    smoke: { method: "GET", path: "/x", expectStatus: 404 },
  },
  {
    name: "workspace",
    routes: [{ prefix: "/workspace" }, { prefix: "/workspace/email-check", rateLimit: true }],
    smoke: { method: "GET", path: "/x", expectStatus: 401 },
  },
  // Internal only (no routes): not reachable through the edge.
  { name: "billing", smoke: { method: "GET", path: "/x", expectStatus: 200 } },
];

const arn = (d: string) => `arn:aws:lambda:us-east-1:123456789012:function:saas-template-dev-${d}`;

function edgeArgs(over: Partial<EdgeArgs> = {}): EdgeArgs {
  return {
    prefix: "saas-template-dev",
    stack: "dev",
    cloudflareAccountId: "cf-account-fake",
    domains: testDomains,
    functionUrls: Object.fromEntries(
      testDomains.map((d) => [d.name, `https://${d.name}0id.lambda-url.us-east-1.on.aws/`]),
    ),
    functionArns: Object.fromEntries(testDomains.map((d) => [d.name, arn(d.name)])),
    corsAllowedOrigins: "http://localhost:3000",
    script: "export default {}",
    compatibilityDate: "2026-12-01",
    rateLimit: { namespaceId: "1001", limit: 20, period: 60 },
    ...over,
  };
}

async function settle(): Promise<void> {
  let last = -1;
  let stable = 0;
  while (stable < 5) {
    await new Promise((r) => setTimeout(r, 10));
    if (recorded.length === last) stable++;
    else {
      stable = 0;
      last = recorded.length;
    }
  }
}

const one = (type: string, name: string) => {
  const r = recorded.find((x) => x.type === type && x.name === name);
  if (!r) throw new Error(`no ${type} ${name}`);
  return r;
};
const binding = (name: string) =>
  one("cloudflare:index/workersScript:WorkersScript", "edge").inputs.bindings.find(
    (b: any) => b.name === name,
  );

beforeAll(async () => {
  const { createEdge } = await import("../src/edge.js");
  createEdge(edgeArgs({ access: { teamDomain: "saas-template-test.cloudflareaccess.com", aud: "fake-aud-tag" } }));
  await settle();
});

describe("edge Worker stack", () => {
  it("creates an IAM user that may only invoke the routed Function URLs", () => {
    const policy = JSON.parse(one("aws:iam/userPolicy:UserPolicy", "edge-invoker-policy").inputs.policy);
    expect(policy.Statement).toEqual([
      {
        Effect: "Allow",
        Action: "lambda:InvokeFunctionUrl",
        Resource: [arn("example"), arn("workspace")],
        Condition: { StringEquals: { "lambda:FunctionUrlAuthType": "AWS_IAM" } },
      },
      {
        Effect: "Allow",
        Action: "lambda:InvokeFunction",
        Resource: [arn("example"), arn("workspace")],
        Condition: { Bool: { "lambda:InvokedViaFunctionUrl": "true" } },
      },
    ]);
    expect(one("aws:iam/user:User", "edge-invoker").inputs.name).toBe("saas-template-dev-edge-invoker");
    expect(one("aws:iam/accessKey:AccessKey", "edge-invoker-key").inputs.user).toBe(
      "saas-template-dev-edge-invoker",
    );
  });

  it("uploads the bundle as an ES module with the route table from the domain list", () => {
    const s = one("cloudflare:index/workersScript:WorkersScript", "edge").inputs;
    expect(s.scriptName).toBe("saas-template-dev-edge");
    expect(s.accountId).toBe("cf-account-fake");
    expect(s.mainModule).toBe("index.js");
    expect(s.content).toBe("export default {}");
    expect(s.compatibilityDate).toBe("2026-12-01");
    // No platform log of request URLs (query strings can carry tokens).
    expect(s.observability).toEqual({
      enabled: true,
      redactQueryString: true,
      logs: { enabled: true, invocationLogs: false },
    });
    expect(binding("ROUTES").type).toBe("json");
    expect(JSON.parse(binding("ROUTES").json)).toEqual([
      { prefix: "/webhooks/example/", domain: "example", origin: "https://example0id.lambda-url.us-east-1.on.aws" },
      { prefix: "/workspace", domain: "workspace", origin: "https://workspace0id.lambda-url.us-east-1.on.aws" },
      {
        prefix: "/workspace/email-check",
        domain: "workspace",
        origin: "https://workspace0id.lambda-url.us-east-1.on.aws",
        rateLimit: true,
      },
    ]);
  });

  it("passes the invoker key as Worker secrets and the CORS origins as text", () => {
    expect(binding("AWS_ACCESS_KEY_ID")).toMatchObject({ type: "secret_text", text: "edge-invoker-key-id" });
    expect(binding("AWS_SECRET_ACCESS_KEY")).toMatchObject({
      type: "secret_text",
      text: "fake-secret-from-mock",
    });
    expect(binding("CORS_ALLOWED_ORIGINS")).toMatchObject({
      type: "plain_text",
      text: "http://localhost:3000",
    });
  });

  it("binds the per-IP rate limiter", () => {
    expect(binding("AUTH_RATE_LIMITER")).toMatchObject({
      type: "ratelimit",
      namespaceId: "1001",
      simple: { limit: 20, period: 60 },
    });
  });

  it("binds the Cloudflare Access team domain and audience for the admin routes", () => {
    expect(binding("ACCESS_TEAM_DOMAIN")).toMatchObject({ type: "plain_text", text: "saas-template-test.cloudflareaccess.com" });
    expect(binding("ACCESS_AUD")).toMatchObject({ type: "plain_text", text: "fake-aud-tag" });
    expect(binding("ACCESS_DISABLED")).toBeUndefined();
  });

  it("serves on workers.dev; no custom domain until one is configured", () => {
    const sub = one("cloudflare:index/workersScriptSubdomain:WorkersScriptSubdomain", "edge-workers-dev");
    expect(sub.inputs).toMatchObject({ enabled: true, scriptName: "saas-template-dev-edge" });
    expect(recorded.some((r) => r.type.includes("workersCustomDomain"))).toBe(false);
  });
});

describe("edge route table", () => {
  it("rejects duplicate prefixes and prefixes without a leading slash", async () => {
    const { edgeRoutes } = await import("../src/edge.js");
    const urls = { a: "https://a.lambda-url.us-east-1.on.aws/", b: "https://b.lambda-url.us-east-1.on.aws/" };
    const smoke = { method: "GET", path: "/", expectStatus: 200 } as const;
    expect(() =>
      edgeRoutes(
        [
          { name: "a", routes: [{ prefix: "/x" }], smoke },
          { name: "b", routes: [{ prefix: "/x" }], smoke },
        ],
        urls,
      ),
    ).toThrow(/duplicate/);
    expect(() => edgeRoutes([{ name: "a", routes: [{ prefix: "x" }], smoke }], urls)).toThrow(/start with/);
  });

  it("marks Access routes in the table", async () => {
    const { edgeRoutes } = await import("../src/edge.js");
    const smoke = { method: "GET", path: "/", expectStatus: 200 } as const;
    expect(
      edgeRoutes([{ name: "a", routes: [{ prefix: "/admin", access: true }], smoke }], {
        a: "https://a.lambda-url.us-east-1.on.aws/",
      }),
    ).toEqual([{ prefix: "/admin", domain: "a", origin: "https://a.lambda-url.us-east-1.on.aws", access: true }]);
  });

  it("edge/wrangler.jsonc (local dev) routes the same prefixes as the domain list", async () => {
    const { domains } = await import("../src/domains.js");
    const { readWranglerConfig } = await import("../src/edge-bundle.js");
    const flags = (r: { rateLimit?: boolean; access?: boolean }) => [r.rateLimit === true, r.access === true];
    const local = readWranglerConfig().vars.ROUTES.map((r) => [r.prefix, r.domain, ...flags(r)]);
    const deployed = domains.flatMap((d) => (d.routes ?? []).map((r) => [r.prefix, d.name, ...flags(r)]));
    expect(local.sort()).toEqual(deployed.sort());
  });

  it("wrangler.jsonc declares the rate limiter binding Pulumi reads", async () => {
    const { readWranglerConfig } = await import("../src/edge-bundle.js");
    const r = readWranglerConfig().ratelimits.find((x) => x.name === "AUTH_RATE_LIMITER");
    expect(r?.simple.period === 10 || r?.simple.period === 60).toBe(true);
  });
});
