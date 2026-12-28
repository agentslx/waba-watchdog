// Pulumi mock tests for frontend hosting: Pages projects, Cloudflare Access
// on the admin project and the admin API paths, and the build env of each site. No Cloudflare calls.

import * as pulumi from "@pulumi/pulumi";
import { beforeAll, describe, expect, it } from "vitest";

import type { PagesArgs } from "../src/pages.js";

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
      return {
        id: `${args.name}-id`,
        state: {
          ...args.inputs,
          // Cloudflare may suffix a taken name; the program must use `subdomain`.
          ...(args.type.includes("pagesProject") ? { subdomain: `${args.inputs.name}-x1.pages.dev` } : {}),
        },
      };
    },
    call(args) {
      if (args.token === "cloudflare:index/getZeroTrustOrganization:getZeroTrustOrganization") {
        return { ...args.inputs, authDomain: "waba-test.cloudflareaccess.com" };
      }
      return args.inputs;
    },
  },
  "waba-watchdog",
  "dev",
  false,
);

function pagesArgs(over: Partial<PagesArgs["access"]> = {}): PagesArgs {
  return {
    stack: "dev",
    cloudflareAccountId: "cf-account-fake",
    projectNames: { app: "waba-watchdog-dev-app", admin: "waba-watchdog-dev-admin", landing: "waba-watchdog-dev" },
    access: { adminEmails: ["Ops@Example.com", " ops@example.com", "b@example.org"], createOtpLogin: true, ...over },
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

const ofType = (type: string) => recorded.filter((r) => r.type === type);
const one = (type: string, name: string) => {
  const r = recorded.find((x) => x.type === type && x.name === name);
  if (!r) throw new Error(`no ${type} ${name}`);
  return r;
};
const PROJECT = "cloudflare:index/pagesProject:PagesProject";
const ACCESS_APP = "cloudflare:index/zeroTrustAccessApplication:ZeroTrustAccessApplication";
const ACCESS_POLICY = "cloudflare:index/zeroTrustAccessPolicy:ZeroTrustAccessPolicy";
const OTP = "cloudflare:index/zeroTrustAccessIdentityProvider:ZeroTrustAccessIdentityProvider";

const output = <T>(o: pulumi.Output<T>) => new Promise<T>((resolve) => o.apply(resolve));

let urls: Record<string, string>;
let apiAccess: { aud: string; teamDomain: string } | undefined;

beforeAll(async () => {
  const { createPages } = await import("../src/pages.js");
  const out = createPages(
    pagesArgs({ api: { host: "waba-watchdog-dev-edge.acme.workers.dev", paths: ["/billing/admin/", "/admin"] } }),
  );
  urls = {
    app: await output(out.urls.app),
    admin: await output(out.urls.admin),
    landing: await output(out.urls.landing),
  };
  apiAccess = out.apiAccess
    ? { aud: await output(out.apiAccess.aud), teamDomain: await output(out.apiAccess.teamDomain) }
    : undefined;
  await settle();
});

describe("Pages projects", () => {
  it("creates one direct-upload project per site (no Git source, no Cloudflare build)", () => {
    const projects = ofType(PROJECT);
    expect(projects.map((p) => p.inputs.name).sort()).toEqual([
      "waba-watchdog-dev",
      "waba-watchdog-dev-admin",
      "waba-watchdog-dev-app",
    ]);
    for (const p of projects) {
      expect(p.inputs.accountId).toBe("cf-account-fake");
      expect(p.inputs.productionBranch).toBe("main");
      expect(p.inputs.source).toBeUndefined();
      expect(p.inputs.buildConfig).toBeUndefined();
    }
  });

  it("reports the real pages.dev subdomain as the site URL", () => {
    expect(urls).toEqual({
      app: "https://waba-watchdog-dev-app-x1.pages.dev",
      admin: "https://waba-watchdog-dev-admin-x1.pages.dev",
      landing: "https://waba-watchdog-dev-x1.pages.dev",
    });
  });

  it("prod gets the names the frontends default to", async () => {
    const { defaultProjectNames } = await import("../src/pages.js");
    expect(defaultProjectNames("prod")).toEqual({
      app: "waba-watchdog-app",
      admin: "waba-watchdog-admin",
      landing: "waba-watchdog",
    });
  });
});

describe("Cloudflare Access", () => {
  it("protects only the admin project, production and previews", () => {
    expect(ofType(ACCESS_APP).map((a) => a.name).sort()).toEqual(["admin-access", "admin-api-access"]);
    const a = one(ACCESS_APP, "admin-access").inputs;
    expect(a.type).toBe("self_hosted");
    expect(a.destinations).toEqual([
      { type: "public", uri: "waba-watchdog-dev-admin-x1.pages.dev" },
      { type: "public", uri: "*.waba-watchdog-dev-admin-x1.pages.dev" },
    ]);
    const covered = JSON.stringify(a.destinations);
    expect(covered).not.toContain("waba-watchdog-dev-app");
    expect(covered).not.toMatch(/"waba-watchdog-dev-x1/);
    expect(a.policies).toEqual([{ id: "admin-access-policy-id", precedence: 1 }]);
  });

  it("allows only the configured admin emails, by one-time PIN", () => {
    const p = one(ACCESS_POLICY, "admin-access-policy").inputs;
    expect(p.decision).toBe("allow");
    expect(p.includes).toEqual([{ email: { email: "ops@example.com" } }, { email: { email: "b@example.org" } }]);
    const otp = one(OTP, "access-otp").inputs;
    expect(otp.type).toBe("onetimepin");
    const app = one(ACCESS_APP, "admin-access").inputs;
    expect(app.allowedIdps).toEqual(["access-otp-id"]);
    expect(app.autoRedirectToIdentity).toBe(true);
  });

  it("protects the admin API paths on the edge with the same policy (cross-origin cookie)", () => {
    const a = one(ACCESS_APP, "admin-api-access").inputs;
    expect(a.type).toBe("self_hosted");
    expect(a.destinations).toEqual([
      { type: "public", uri: "waba-watchdog-dev-edge.acme.workers.dev/billing/admin/*" },
      { type: "public", uri: "waba-watchdog-dev-edge.acme.workers.dev/admin" },
      { type: "public", uri: "waba-watchdog-dev-edge.acme.workers.dev/admin/*" },
    ]);
    expect(a.policies).toEqual([{ id: "admin-access-policy-id", precedence: 1 }]);
    expect(a.allowedIdps).toEqual(["access-otp-id"]);
    expect(a.sameSiteCookieAttribute).toBe("none");
    expect(a.httpOnlyCookieAttribute).toBe(true);
    expect(a.optionsPreflightBypass).toBe(true);
    // The Worker checks the JWT against this app's audience and the team domain.
    expect(apiAccess?.teamDomain).toBe("waba-test.cloudflareaccess.com");
    expect(apiAccess).toHaveProperty("aud");
  });

  it("lists Access destinations on a segment boundary", async () => {
    const { accessDestinations } = await import("../src/pages.js");
    expect(accessDestinations("https://api.example.com/", ["/admin", "/billing/admin/"])).toEqual([
      "api.example.com/admin",
      "api.example.com/admin/*",
      "api.example.com/billing/admin/*",
    ]);
  });

  it("refuses an empty or malformed admin list", async () => {
    const { createPages } = await import("../src/pages.js");
    expect(() => createPages(pagesArgs({ adminEmails: [" "] }))).toThrow(/adminEmails/);
    expect(() => createPages(pagesArgs({ adminEmails: ["not-an-email"] }))).toThrow(/bad admin email/);
  });

  it("uses only free-plan resource types", () => {
    const allowed = new Set([PROJECT, ACCESS_APP, ACCESS_POLICY, OTP]);
    for (const r of recorded) expect(allowed.has(r.type), r.type).toBe(true);
  });
});

describe("build env", () => {
  it("points each site at the Worker and the other sites, with Sentry tags", async () => {
    const { pagesBuildEnv } = await import("../src/pages.js");
    const env = pagesBuildEnv({
      appEnv: "prod",
      release: "waba-watchdog@abc",
      apiUrl: "https://waba-watchdog-prod-edge.acme.workers.dev",
      authProviders: "google",
      urls: { app: "https://a.pages.dev", admin: "https://ad.pages.dev", landing: "https://l.pages.dev" },
      sentryDsn: { app: "https://k@o1.ingest.sentry.io/2" },
      analytics: { ga4MeasurementId: "G-ABC1234", googleSiteVerification: "tok" },
      paddle: { clientToken: "live_abc", environment: "production" },
      extra: { admin: { VITE_EXTRA: "x" } },
    });
    expect(await output(env.app)).toEqual({
      NEXT_PUBLIC_APP_ENV: "prod",
      NEXT_PUBLIC_API_URL: "https://waba-watchdog-prod-edge.acme.workers.dev",
      NEXT_PUBLIC_SITE_URL: "https://l.pages.dev",
      NEXT_PUBLIC_AUTH_PROVIDERS: "google",
      NEXT_PUBLIC_GA4_MEASUREMENT_ID: "G-ABC1234",
      NEXT_PUBLIC_PADDLE_CLIENT_TOKEN: "live_abc",
      NEXT_PUBLIC_PADDLE_ENV: "production",
      NEXT_PUBLIC_SENTRY_DSN: "https://k@o1.ingest.sentry.io/2",
      NEXT_PUBLIC_SENTRY_ENVIRONMENT: "prod",
      NEXT_PUBLIC_SENTRY_RELEASE: "waba-watchdog@abc",
    });
    expect(await output(env.admin)).toEqual({
      VITE_APP_ENV: "prod",
      VITE_API_URL: "https://waba-watchdog-prod-edge.acme.workers.dev",
      VITE_BILLING_API_URL: "https://waba-watchdog-prod-edge.acme.workers.dev",
      VITE_SPEND_API_URL: "https://waba-watchdog-prod-edge.acme.workers.dev",
      VITE_TEMPLATES_API_URL: "https://waba-watchdog-prod-edge.acme.workers.dev",
      VITE_ALERTS_API_URL: "https://waba-watchdog-prod-edge.acme.workers.dev",
      VITE_AUTH_PROVIDERS: "google",
      VITE_EXTRA: "x",
    });
    const withSignup = pagesBuildEnv({
      appEnv: "prod",
      urls: { app: "https://a.pages.dev", admin: "https://ad.pages.dev", landing: "https://l.pages.dev" },
      sentryDsn: {},
      analytics: {},
      paddle: { environment: "production" },
      metaSignup: { appId: "1234567890", configId: "9876543210" },
      extra: {},
    });
    expect(await output(withSignup.app)).toMatchObject({
      NEXT_PUBLIC_META_APP_ID: "1234567890",
      NEXT_PUBLIC_META_CONFIG_ID: "9876543210",
    });
    expect(await output(withSignup.admin)).not.toHaveProperty("VITE_META_APP_ID");
    const behindAccess = pagesBuildEnv({
      appEnv: "dev",
      release: "r",
      apiUrl: "https://e.workers.dev",
      adminApiAccess: true,
      urls: { app: "https://a.pages.dev", admin: "https://ad.pages.dev", landing: "https://l.pages.dev" },
      sentryDsn: {},
      analytics: {},
      paddle: { environment: "sandbox" },
      extra: {},
    });
    expect(await output(behindAccess.admin)).toMatchObject({ VITE_API_ACCESS: "cloudflare" });
    expect(await output(env.landing)).toEqual({
      PUBLIC_SITE_URL: "https://l.pages.dev",
      PUBLIC_APP_URL: "https://a.pages.dev",
      PUBLIC_GA4_MEASUREMENT_ID: "G-ABC1234",
      PUBLIC_GOOGLE_SITE_VERIFICATION: "tok",
    });
  });
});

describe("edge URL and CORS", () => {
  it("derives the API URL from the custom domain or the workers.dev subdomain", async () => {
    const { edgeApiUrl } = await import("../src/edge.js");
    expect(edgeApiUrl({ prefix: "waba-watchdog-dev", edgeHostname: "api.example.com" })).toBe("https://api.example.com");
    expect(edgeApiUrl({ prefix: "waba-watchdog-dev", workersSubdomain: "acme" })).toBe(
      "https://waba-watchdog-dev-edge.acme.workers.dev",
    );
    expect(edgeApiUrl({ prefix: "waba-watchdog-dev", workersSubdomain: "acme.workers.dev" })).toBe(
      "https://waba-watchdog-dev-edge.acme.workers.dev",
    );
    expect(edgeApiUrl({ prefix: "waba-watchdog-dev" })).toBeUndefined();
  });

  it("adds the Pages origins to the configured CORS origins", async () => {
    const { mergeOrigins } = await import("../src/edge.js");
    expect(mergeOrigins("http://localhost:3000, https://a.pages.dev/", ["https://a.pages.dev", "https://ad.pages.dev"])).toBe(
      "http://localhost:3000,https://a.pages.dev,https://ad.pages.dev",
    );
  });
});
