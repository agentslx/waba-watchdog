// Pulumi entry point: reads stack config, checks the prebuilt Lambda
// artifacts, builds the backend stack. Resource logic: src/backend.ts.
// Domain list: src/domains.ts.

import * as fs from "node:fs";

import * as pulumi from "@pulumi/pulumi";

import { artifactPath } from "./src/artifacts.js";
import { createBackend } from "./src/backend.js";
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
    clerkIssuer: config.require("clerkIssuer"),
    clerkAuthorizedParties: config.require("clerkAuthorizedParties"),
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
export const functionUrls = backend.functionUrls;
export const dlqUrls = backend.dlqUrls;
export const schedulerGroup = backend.schedulerGroup;
export const schedulerRoleArn = backend.schedulerRoleArn;
