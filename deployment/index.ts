// Pulumi entry point: reads stack config, checks the prebuilt Lambda
// artifacts, builds the backend stack, the edge Worker, the Pages projects
// and Cloudflare Access. Resource logic: src/backend.ts, src/edge.ts,
// src/pages.ts. Domain list: src/domains.ts.

import { execSync } from "node:child_process";
import * as fs from "node:fs";

import * as pulumi from "@pulumi/pulumi";

import { artifactPath } from "./src/artifacts.js";
import { createBackend } from "./src/backend.js";
import { edgeBundlePath, readWranglerConfig } from "./src/edge-bundle.js";
import { createEdge, EDGE_BINDINGS, edgeApiUrl, mergeOrigins } from "./src/edge.js";
import { accessPrefixes, DEFAULT_LLM_MODEL, domains, PADDLE_ENVIRONMENTS, type PaddleEnvironment, secrets, type SecretName } from "./src/domains.js";
import {
  createPages,
  defaultProjectNames,
  pagesBuildEnv,
  PRODUCTION_BRANCH,
  SITE_NAMES,
  SITES,
  type SiteName,
} from "./src/pages.js";

const stack = pulumi.getStack();
const config = new pulumi.Config();

const missing = domains.map((d) => artifactPath(d.name)).filter((p) => !fs.existsSync(p));
if (missing.length > 0) {
  throw new Error(
    `missing Lambda artifacts (run \`make deploy-build\` first):\n  ${missing.join("\n  ")}`,
  );
}

const secretValues: Partial<Record<SecretName, pulumi.Output<string>>> = {};
for (const [name, spec] of Object.entries(secrets) as [SecretName, (typeof secrets)[SecretName]][]) {
  const value = config.getSecret(spec.config);
  if (value !== undefined) secretValues[name] = value;
}

const budgetEnabled = config.getBoolean("budgetEnabled") ?? true;
const prefix = `waba-watchdog-${stack}`;
const appEnv = config.get("appEnv") ?? stack;
const cloudflareAccountId = config.get("cloudflareAccountId");
const edgeHostname = config.get("edgeHostname");

// Public API base URL = the edge Worker (computed from config, so the
// Lambdas and the frontend builds can use it without a dependency cycle).
const apiUrl =
  config.get("apiUrl") ??
  (cloudflareAccountId
    ? edgeApiUrl({ prefix, edgeHostname, workersSubdomain: config.get("cloudflareWorkersSubdomain") })
    : undefined);
if (cloudflareAccountId && !apiUrl) {
  pulumi.log.warn(
    "API URL unknown: set cloudflareWorkersSubdomain (or edgeHostname / apiUrl); billing and the frontends need it",
  );
}

// Same release tag for Lambdas and frontends: `waba-watchdog@<git sha>`.
const release = process.env.SENTRY_RELEASE ?? gitRelease();

const sentryDsnBackend = config.get("sentryDsnBackend");

// Extra origins beyond the app and admin Pages origins (added below). Unset
// in deployed stacks: a localhost origin there would trust any local web app
// on that port with credentials. Local dev uses `make edge-dev`.
const extraOrigins = config.get("corsAllowedOrigins") ?? "";

// DLQ alarms (docs/runbooks/dlq.md).
const alarmEmail = config.get("alarmEmail") ?? config.get("budgetEmail");
if (!alarmEmail) pulumi.log.warn("no alarmEmail / budgetEmail: DLQ alarms not created (docs/runbooks/dlq.md)");

// ---- Pages projects + Cloudflare Access (admin). Created once
// `cloudflareAccountId` is set; the Cloudflare provider reads
// CLOUDFLARE_API_TOKEN (or `cloudflare:apiToken`). Content: `make deploy-pages`.
let pagesOutputs: ReturnType<typeof createPages> | undefined;
if (cloudflareAccountId) {
  pagesOutputs = createPages({
    stack,
    cloudflareAccountId,
    projectNames: {
      ...defaultProjectNames(stack),
      ...(config.getObject<Partial<Record<SiteName, string>>>("pagesProjectNames") ?? {}),
    },
    access: {
      adminEmails: config.require("adminEmails").split(","),
      createOtpLogin: config.getBoolean("accessCreateOtpLogin") ?? false,
      // Admin API paths on the edge (routes with `access`).
      api: apiUrl ? { host: new URL(apiUrl).host, paths: accessPrefixes(domains) } : undefined,
    },
  });
}

const paddleEnvironment = config.get("paddleEnvironment") ?? "sandbox";
if (!(PADDLE_ENVIRONMENTS as readonly string[]).includes(paddleEnvironment)) {
  throw new Error(`paddleEnvironment must be one of ${PADDLE_ENVIRONMENTS.join(", ")}`);
}

// Continue with Google (ticket 44): client id + secret + public API URL together.
const googleClientId = config.get("googleClientId");
if (googleClientId && !secretValues.oidc_google_client_secret) {
  throw new Error("googleClientId is set: pulumi config set --secret oidcGoogleClientSecret <value>");
}
if (googleClientId && !apiUrl) {
  throw new Error("googleClientId needs the public API URL (edge) for the redirect URI: set apiUrl");
}

// AI Lint model (ticket 36): base URL + model + secret key together. Unset =
// AI Lint unavailable, rule Lint still works.
const llmBaseUrl = config.get("llmBaseUrl");
if (llmBaseUrl && !secretValues.llm_api_key) {
  throw new Error("llmBaseUrl is set: pulumi config set --secret llmApiKey <value>");
}
const llm = llmBaseUrl
  ? {
      baseUrl: llmBaseUrl,
      model: config.get("llmModel") ?? DEFAULT_LLM_MODEL,
      jsonSchema: config.getBoolean("llmJsonSchema") ?? true,
    }
  : undefined;

// Tech Provider Data Mode (ticket 41, docs/runbooks/meta-tech-provider.md): the
// product's Meta app id + Embedded Signup configuration id (both public) and two
// secrets, all together. Unset = the option stays hidden and unavailable.
const metaAppId = config.get("metaAppId");
const metaConfigId = config.get("metaConfigId");
if (metaAppId && !/^\d+$/.test(metaAppId)) throw new Error("metaAppId must be the Meta App ID (digits only)");
if (metaConfigId && !/^\d+$/.test(metaConfigId)) throw new Error("metaConfigId must be the Embedded Signup configuration id (digits only)");
if (metaAppId && !metaConfigId) throw new Error("metaAppId is set: pulumi config set metaConfigId <Embedded Signup configuration id>");
if (metaConfigId && !metaAppId) throw new Error("metaConfigId is set: pulumi config set metaAppId <Meta App ID>");
if (metaAppId && !secretValues.meta_app_secret) {
  throw new Error("metaAppId is set: pulumi config set --secret metaAppSecret <value>");
}
if (metaAppId && !secretValues.meta_webhook_verify_token) {
  throw new Error('metaAppId is set: pulumi config set --secret metaWebhookVerifyToken "$(openssl rand -hex 32)"');
}

// Telegram Channels (ticket 25): the product bot's username (public) + its
// token (secret), together. Unset = Telegram Channels unavailable.
const telegramBotUsername = config.get("telegramBotUsername")?.replace(/^@/, "");
if (telegramBotUsername && !/^[A-Za-z0-9_]{5,32}$/.test(telegramBotUsername)) {
  throw new Error("telegramBotUsername must be the bot's username from @BotFather (5-32 of A-Z a-z 0-9 _)");
}
if (telegramBotUsername && !secretValues.telegram_bot_token) {
  throw new Error("telegramBotUsername is set: pulumi config set --secret telegramBotToken <token from @BotFather>");
}

const backend = createBackend({
  prefix,
  ssmPrefix: `/waba-watchdog/${stack}`,
  ctx: {
    stack,
    appEnv,
    authIssuer: config.require("authIssuer"),
    authAudience: config.get("authAudience") ?? "waba-watchdog",
    authCookieSameSite: config.get("authCookieSameSite") ?? "Strict",
    sesFromAddress: config.require("sesFromAddress"),
    googleClientId,
    // CSRF origin check of `auth`: the same list the edge allows for CORS.
    corsAllowedOrigins: pagesOutputs
      ? pulumi
          .all([pagesOutputs.urls.app, pagesOutputs.urls.admin])
          .apply((pages) => mergeOrigins(extraOrigins, pages))
      : mergeOrigins(extraOrigins, []),
    apiUrl,
    appUrl: config.get("appUrl") ?? pagesOutputs?.urls.app,
    paddle: {
      environment: paddleEnvironment as PaddleEnvironment,
      priceIds: config.require("paddlePriceIds"),
    },
    llm,
    metaAppId,
    telegramBotUsername,
  },
  domains,
  artifact: (domain) => new pulumi.asset.FileArchive(artifactPath(domain)),
  secretValues,
  // Safe by default: a new stack or a lost config line keeps the guard and PITR.
  table: {
    deletionProtection: config.getBoolean("tableDeletionProtection") ?? true,
    pointInTimeRecovery: config.getBoolean("tablePointInTimeRecovery") ?? true,
  },
  reservedConcurrency: config.getObject<Record<string, number>>("lambdaReservedConcurrency"),
  alarmEmail,
  sesIdentity: config.getBoolean("sesCreateIdentity") ?? false,
  budget: budgetEnabled
    ? {
        email: config.require("budgetEmail"),
        limitUsd: config.getNumber("budgetLimitUsd") ?? 1,
      }
    : undefined,
  sentry: sentryDsnBackend ? { dsn: sentryDsnBackend, release } : undefined,
});

export const tableName = backend.tableName;
export const topicArn = backend.topicArn;
export const functionNames = backend.functionNames;
export const functionArns = backend.functionArns;
export const functionUrls = backend.functionUrls;
export const dlqUrls = backend.dlqUrls;
export const schedulerGroup = backend.schedulerGroup;
export const schedulerRoleArn = backend.schedulerRoleArn;
export const sesDkimRecords = backend.sesDkimRecords;

// ---- Edge Worker (ADR-0004), same Cloudflare account.
let edgeOutputs: ReturnType<typeof createEdge> | undefined;
if (cloudflareAccountId) {
  const bundle = edgeBundlePath();
  if (!fs.existsSync(bundle)) {
    throw new Error(`missing edge Worker bundle ${bundle} (run \`make deploy-build\` first)`);
  }
  const wrangler = readWranglerConfig();
  const limiter = wrangler.ratelimits.find((r) => r.name === EDGE_BINDINGS.rateLimiter);
  if (!limiter) throw new Error(`edge/wrangler.jsonc has no ${EDGE_BINDINGS.rateLimiter}`);
  edgeOutputs = createEdge({
    prefix: `waba-watchdog-${stack}`,
    stack,
    cloudflareAccountId,
    domains,
    functionUrls: backend.functionUrls,
    functionArns: backend.functionArns,
    // Configured origins (local dev) + the app and admin Pages origins.
    corsAllowedOrigins: pulumi
      .all([pagesOutputs!.urls.app, pagesOutputs!.urls.admin])
      .apply((pages) => mergeOrigins(extraOrigins, pages)),
    script: fs.readFileSync(bundle, "utf8"),
    compatibilityDate: wrangler.compatibility_date,
    rateLimit: {
      // Unique per Cloudflare account: dev and prod need different ids.
      namespaceId: config.require("edgeRateLimitNamespaceId"),
      limit: limiter.simple.limit,
      period: limiter.simple.period,
    },
    customDomain: edgeHostname
      ? { hostname: edgeHostname, zoneId: config.require("cloudflareZoneId") }
      : undefined,
    access: pagesOutputs?.apiAccess
      ? { teamDomain: pagesOutputs.apiAccess.teamDomain, aud: pagesOutputs.apiAccess.aud }
      : undefined,
  });
} else {
  pulumi.log.warn("cloudflareAccountId not set: edge Worker and Pages not deployed (deployment/README.md)");
}

export const edgeScriptName = edgeOutputs?.scriptName;
export const edgeInvokerUserArn = edgeOutputs?.invokerUserArn;
export const edgeUrl = edgeOutputs?.customUrl;
export const apiBaseUrl = apiUrl;

// ---- Read by scripts/deploy-pages.ts: per site the project, the build
// output dir and the public build env.
const extraEnv = (site: SiteName) => config.getObject<Record<string, string>>(`${site}BuildEnv`);
const buildEnv = pagesOutputs
  ? pagesBuildEnv({
      appEnv,
      release,
      apiUrl,
      authProviders: googleClientId ? "google" : undefined,
      adminApiAccess: pagesOutputs.apiAccess !== undefined,
      urls: pagesOutputs.urls,
      sentryDsn: {
        app: config.get("sentryDsnApp"),
        admin: config.get("sentryDsnAdmin"),
        landing: config.get("sentryDsnLanding"),
      },
      analytics: {
        ga4MeasurementId: config.get("ga4MeasurementId"),
        posthogKey: config.get("posthogKey"),
        posthogHost: config.get("posthogHost"),
        clarityProjectId: config.get("clarityProjectId"),
        googleSiteVerification: config.get("googleSiteVerification"),
      },
      paddle: { clientToken: config.get("paddleClientToken"), environment: paddleEnvironment },
      metaSignup: metaAppId && metaConfigId ? { appId: metaAppId, configId: metaConfigId } : undefined,
      extra: { app: extraEnv("app"), admin: extraEnv("admin"), landing: extraEnv("landing") },
    })
  : undefined;
export const pages =
  pagesOutputs && buildEnv
    ? {
        accountId: cloudflareAccountId,
        branch: PRODUCTION_BRANCH,
        sites: Object.fromEntries(
          SITE_NAMES.map((site) => [
            site,
            {
              project: pagesOutputs!.projectNames[site],
              url: pagesOutputs!.urls[site],
              package: SITES[site].package,
              outputDir: SITES[site].outputDir,
              env: buildEnv[site],
            },
          ]),
        ),
      }
    : undefined;
export const adminAccessApplicationId = pagesOutputs?.accessApplicationId;
export const adminApiAccessApplicationId = pagesOutputs?.apiAccess?.applicationId;

function gitRelease(): string | undefined {
  try {
    const sha = execSync("git rev-parse --short=12 HEAD", { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
    return sha ? `waba-watchdog@${sha}` : undefined;
  } catch {
    return undefined;
  }
}
