// Pulumi entry point: reads stack config, checks the prebuilt Lambda
// artifacts, builds the backend stack. Resource logic: src/backend.ts.
// Domain list: src/domains.ts.

import * as fs from "node:fs";

import * as pulumi from "@pulumi/pulumi";

import { artifactPath } from "./src/artifacts.js";
import { createBackend } from "./src/backend.js";
import { edgeBundlePath, readWranglerConfig } from "./src/edge-bundle.js";
import { createEdge, EDGE_BINDINGS } from "./src/edge.js";
import { domains, secrets, type SecretName } from "./src/domains.js";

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

const backend = createBackend({
  prefix: `waba-watchdog-${stack}`,
  ssmPrefix: `/waba-watchdog/${stack}`,
  ctx: {
    stack,
    appEnv: config.get("appEnv") ?? stack,
    authIssuer: config.require("authIssuer"),
    authAudience: config.get("authAudience") ?? "waba-watchdog",
    authCookieSameSite: config.get("authCookieSameSite") ?? "Strict",
    sesFromAddress: config.require("sesFromAddress"),
    corsAllowedOrigins: config.require("corsAllowedOrigins"),
  },
  domains,
  artifact: (domain) => new pulumi.asset.FileArchive(artifactPath(domain)),
  secretValues,
  table: {
    deletionProtection: config.getBoolean("tableDeletionProtection") ?? false,
    pointInTimeRecovery: config.getBoolean("tablePointInTimeRecovery") ?? false,
  },
  budget: budgetEnabled
    ? {
        email: config.require("budgetEmail"),
        limitUsd: config.getNumber("budgetLimitUsd") ?? 1,
      }
    : undefined,
});

export const tableName = backend.tableName;
export const topicArn = backend.topicArn;
export const functionNames = backend.functionNames;
export const functionArns = backend.functionArns;
export const functionUrls = backend.functionUrls;
export const dlqUrls = backend.dlqUrls;
export const schedulerGroup = backend.schedulerGroup;
export const schedulerRoleArn = backend.schedulerRoleArn;

// ---- Edge Worker (ADR-0004). Created once `cloudflareAccountId` is set;
// the Cloudflare provider reads CLOUDFLARE_API_TOKEN (or `cloudflare:apiToken`).
const cloudflareAccountId = config.get("cloudflareAccountId");
let edgeOutputs: ReturnType<typeof createEdge> | undefined;
if (cloudflareAccountId) {
  const bundle = edgeBundlePath();
  if (!fs.existsSync(bundle)) {
    throw new Error(`missing edge Worker bundle ${bundle} (run \`make deploy-build\` first)`);
  }
  const wrangler = readWranglerConfig();
  const limiter = wrangler.ratelimits.find((r) => r.name === EDGE_BINDINGS.rateLimiter);
  if (!limiter) throw new Error(`edge/wrangler.jsonc has no ${EDGE_BINDINGS.rateLimiter}`);
  const edgeHostname = config.get("edgeHostname");
  edgeOutputs = createEdge({
    prefix: `waba-watchdog-${stack}`,
    stack,
    cloudflareAccountId,
    domains,
    functionUrls: backend.functionUrls,
    functionArns: backend.functionArns,
    corsAllowedOrigins: config.require("corsAllowedOrigins"),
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
  });
} else {
  pulumi.log.warn("cloudflareAccountId not set: edge Worker not deployed (deployment/README.md)");
}

export const edgeScriptName = edgeOutputs?.scriptName;
export const edgeInvokerUserArn = edgeOutputs?.invokerUserArn;
export const edgeUrl = edgeOutputs?.customUrl;
