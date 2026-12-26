// Frontend hosting (docs/design.md section 2): three Cloudflare Pages
// projects (app, admin, landing) on `*.pages.dev`, and Cloudflare Access
// (email one-time PIN, allowed admin emails) in front of the admin project
// only. Free plan only: Pages direct upload (no Cloudflare builds), Access
// free tier (<= 50 users).
//
// Pulumi creates the projects with no Git source. Content is uploaded by
// `scripts/deploy-pages.ts` (`make deploy-pages`), which builds each site
// locally with the env from `pagesBuildEnv` (stack output `pages`) and runs
// `wrangler pages deploy`. Build env is public (inlined into JS bundles):
// never put a secret there.

import * as cloudflare from "@pulumi/cloudflare";
import * as pulumi from "@pulumi/pulumi";

export type SiteName = "app" | "admin" | "landing";
export const SITE_NAMES: SiteName[] = ["app", "admin", "landing"];

/** Where each site is built (relative to the repo root). */
export const SITES: Record<SiteName, { package: string; outputDir: string }> = {
  app: { package: "@waba/app", outputDir: "frontend/app/out" }, // Next.js static export
  admin: { package: "@waba/admin", outputDir: "frontend/admin/dist" }, // Vite SPA
  landing: { package: "@waba/landing", outputDir: "frontend/landing/dist" }, // Astro
};

export const PRODUCTION_BRANCH = "main";

/**
 * Default project names. A Pages project name is the `<name>.pages.dev`
 * subdomain (Cloudflare adds a suffix if it is taken; the real subdomain is
 * read back from the project). prod gets the names the frontends default to.
 */
export function defaultProjectNames(stack: string): Record<SiteName, string> {
  const base = stack === "prod" ? "waba-watchdog" : `waba-watchdog-${stack}`;
  return { app: `${base}-app`, admin: `${base}-admin`, landing: base };
}

export interface PagesArgs {
  stack: string;
  cloudflareAccountId: string;
  projectNames: Record<SiteName, string>;
  access: {
    /** Emails allowed through Access to the admin portal (one-time PIN). */
    adminEmails: string[];
    /**
     * Create the account's one-time PIN login method. One per Cloudflare
     * account: only one stack (dev) creates it, the other reuses it.
     */
    createOtpLogin: boolean;
    sessionDuration?: string;
  };
}

export interface PagesOutputs {
  projectNames: Record<SiteName, pulumi.Output<string>>;
  /** `https://<subdomain>.pages.dev` per site. */
  urls: Record<SiteName, pulumi.Output<string>>;
  accessApplicationId: pulumi.Output<string>;
}

export function createPages(args: PagesArgs): PagesOutputs {
  const emails = [...new Set(args.access.adminEmails.map((e) => e.trim().toLowerCase()).filter(Boolean))];
  if (emails.length === 0) {
    throw new Error("adminEmails is empty: pulumi config set adminEmails '<you@example.com>'");
  }
  for (const e of emails) if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(e)) throw new Error(`bad admin email: ${e}`);

  const projectNames = {} as Record<SiteName, pulumi.Output<string>>;
  const urls = {} as Record<SiteName, pulumi.Output<string>>;
  const subdomains = {} as Record<SiteName, pulumi.Output<string>>;
  for (const site of SITE_NAMES) {
    // Direct upload project: no `source`, no `buildConfig` (built locally).
    const project = new cloudflare.PagesProject(`pages-${site}`, {
      accountId: args.cloudflareAccountId,
      name: args.projectNames[site],
      productionBranch: PRODUCTION_BRANCH,
    });
    projectNames[site] = project.name;
    subdomains[site] = project.subdomain;
    urls[site] = pulumi.interpolate`https://${project.subdomain}`;
  }

  // ---- Cloudflare Access in front of the admin portal only. The admin API
  // (`/admin/*` on the Worker) is not behind Access: the browser calls it
  // cross-origin, and the `admin` Lambda checks `role=admin` itself.
  const sessionDuration = args.access.sessionDuration ?? "24h";
  const otp = args.access.createOtpLogin
    ? new cloudflare.ZeroTrustAccessIdentityProvider("access-otp", {
        accountId: args.cloudflareAccountId,
        name: "One-time PIN",
        type: "onetimepin",
        config: {},
      })
    : undefined;

  const policy = new cloudflare.ZeroTrustAccessPolicy("admin-access-policy", {
    accountId: args.cloudflareAccountId,
    name: `waba-watchdog-${args.stack} admins`,
    decision: "allow",
    includes: emails.map((email) => ({ email: { email } })),
    sessionDuration,
  });

  const app = new cloudflare.ZeroTrustAccessApplication("admin-access", {
    accountId: args.cloudflareAccountId,
    name: `waba-watchdog-${args.stack} admin`,
    type: "self_hosted",
    // Production `<project>.pages.dev` and every preview `<hash>.<project>.pages.dev`.
    destinations: [
      { type: "public", uri: subdomains.admin },
      { type: "public", uri: pulumi.interpolate`*.${subdomains.admin}` },
    ],
    policies: [{ id: policy.id, precedence: 1 }],
    sessionDuration,
    appLauncherVisible: false,
    ...(otp ? { allowedIdps: [otp.id], autoRedirectToIdentity: true } : {}),
    httpOnlyCookieAttribute: true,
    sameSiteCookieAttribute: "lax",
  });

  return { projectNames, urls, accessApplicationId: app.id };
}

/** Public build-time values; undefined ones are left out. */
export interface BuildEnvInput {
  appEnv: string;
  release?: string;
  /** Public API base URL (edge Worker). */
  apiUrl?: pulumi.Input<string>;
  /** Sign-in providers shown in app + admin ("google" when `googleClientId` is set). */
  authProviders?: string;
  urls: Record<SiteName, pulumi.Input<string>>;
  sentryDsn: Partial<Record<SiteName, string>>;
  analytics: {
    ga4MeasurementId?: string;
    posthogKey?: string;
    posthogHost?: string;
    clarityProjectId?: string;
    googleSiteVerification?: string;
  };
  /** Paddle.js in the app: client-side token (public, `test_...` / `live_...`) and environment. */
  paddle: { clientToken?: string; environment: string };
  /** Extra public env per site (e.g. the auth client key), applied last. */
  extra: Partial<Record<SiteName, Record<string, string>>>;
}

type EnvSpec = Record<string, pulumi.Input<string> | undefined>;

function resolve(spec: EnvSpec, extra: Record<string, string> | undefined): pulumi.Output<Record<string, string>> {
  const defined = Object.fromEntries(Object.entries(spec).filter(([, v]) => v !== undefined && v !== "")) as Record<
    string,
    pulumi.Input<string>
  >;
  return pulumi.all(defined).apply((env) => ({ ...env, ...(extra ?? {}) }));
}

/** Env each frontend build gets (names from app/admin/landing config files). */
export function pagesBuildEnv(input: BuildEnvInput): Record<SiteName, pulumi.Output<Record<string, string>>> {
  const a = input.analytics;
  const sentry = (prefix: string, site: SiteName): EnvSpec =>
    input.sentryDsn[site]
      ? {
          [`${prefix}SENTRY_DSN`]: input.sentryDsn[site],
          [`${prefix}SENTRY_ENVIRONMENT`]: input.appEnv,
          [`${prefix}SENTRY_RELEASE`]: input.release,
        }
      : {};
  return {
    app: resolve(
      {
        NEXT_PUBLIC_APP_ENV: input.appEnv,
        NEXT_PUBLIC_API_URL: input.apiUrl,
        NEXT_PUBLIC_SITE_URL: input.urls.landing,
        NEXT_PUBLIC_AUTH_PROVIDERS: input.authProviders,
        NEXT_PUBLIC_GA4_MEASUREMENT_ID: a.ga4MeasurementId,
        NEXT_PUBLIC_POSTHOG_KEY: a.posthogKey,
        NEXT_PUBLIC_POSTHOG_HOST: a.posthogHost,
        NEXT_PUBLIC_CLARITY_PROJECT_ID: a.clarityProjectId,
        NEXT_PUBLIC_PADDLE_CLIENT_TOKEN: input.paddle.clientToken,
        NEXT_PUBLIC_PADDLE_ENV: input.paddle.environment,
        ...sentry("NEXT_PUBLIC_", "app"),
      },
      input.extra.app,
    ),
    admin: resolve(
      {
        VITE_APP_ENV: input.appEnv,
        VITE_API_URL: input.apiUrl,
        // Plan overrides are `billing` admin routes, same edge origin.
        VITE_BILLING_API_URL: input.apiUrl,
        VITE_AUTH_PROVIDERS: input.authProviders,
        ...sentry("VITE_", "admin"),
      },
      input.extra.admin,
    ),
    landing: resolve(
      {
        PUBLIC_SITE_URL: input.urls.landing,
        PUBLIC_APP_URL: input.urls.app,
        PUBLIC_GA4_MEASUREMENT_ID: a.ga4MeasurementId,
        PUBLIC_POSTHOG_KEY: a.posthogKey,
        PUBLIC_POSTHOG_HOST: a.posthogHost,
        PUBLIC_CLARITY_PROJECT_ID: a.clarityProjectId,
        PUBLIC_GOOGLE_SITE_VERIFICATION: a.googleSiteVerification,
        ...sentry("PUBLIC_", "landing"),
      },
      input.extra.landing,
    ),
  };
}
