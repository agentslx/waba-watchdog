// Pulumi mock tests: build the stack in memory and assert on the resource
// inputs. No AWS calls.

import * as pulumi from "@pulumi/pulumi";
import { beforeAll, describe, expect, it } from "vitest";

import type { BackendArgs } from "../src/backend.js";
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
          arn: `arn:aws:mock:us-east-1:123456789012:${args.type}/${name}`,
          url: `https://sqs.mock/${name}`,
          functionUrl: `https://${args.name}.lambda-url.us-east-1.on.aws/`,
        },
      };
    },
    call(args) {
      return args.inputs;
    },
  },
  "waba-watchdog",
  "dev",
  false,
);

/** Every domain feature at once, so all code paths register resources. */
const testDomains: DomainSpec[] = [
  {
    name: "ingest",
    publishes: true,
    secrets: ["cipher_master_keys"],
    tables: { webhook_payload: "readwrite", meta_app_connection: "readwrite" },
    smoke: { method: "GET", path: "/x", expectStatus: 404 },
  },
  {
    name: "workspace",
    secrets: ["auth_verification_keys"],
    env: (ctx) => ({ AUTH_ISSUER: ctx.authIssuer, AUTH_AUDIENCE: ctx.authAudience }),
    smoke: { method: "GET", path: "/x", expectStatus: 401 },
  },
  {
    name: "billing",
    subscribes: ["observation.message_status", "observation.phone_quality_update"],
    schedules: [{ name: "trial-expiry", expression: "rate(1 hour)" }],
    tables: { billing_plan: "readwrite" },
    smoke: { method: "GET", path: "/x", expectStatus: 200 },
  },
  {
    name: "auth",
    secrets: ["auth_signing_key", "auth_code_key"],
    sendsEmail: true,
    tables: { auth_user: "readwrite" },
    smoke: { method: "POST", path: "/auth/refresh", expectStatus: 403 },
  },
  {
    name: "reader",
    tables: { workspace: "read", feature_flag: "readwrite" },
    smoke: { method: "GET", path: "/x", expectStatus: 200 },
  },
];

function baseArgs(): BackendArgs {
  return {
    prefix: "waba-watchdog-dev",
    ssmPrefix: "/waba-watchdog/dev",
    ctx: {
      stack: "dev",
      appEnv: "dev",
      authIssuer: "https://api.example.invalid",
      authAudience: "waba-watchdog",
      authCookieSameSite: "Strict",
      sesFromAddress: "WABA Watchdog <login@example.invalid>",
      corsAllowedOrigins: "http://localhost:3000",
      paddle: { environment: "sandbox", priceIds: "starter_monthly=pri_1" },
    },
    domains: testDomains,
    artifact: () => new pulumi.asset.AssetArchive({}),
    secretValues: {
      cipher_master_keys: "1:ZmFrZS1rZXk=",
      auth_signing_key: "k1:ZmFrZS1zaWduaW5n",
      auth_verification_keys: "k1:ZmFrZS1wdWJsaWM=",
      auth_code_key: "ZmFrZS1jb2RlLWtleQ==",
    },
    table: { deletionProtection: true, pointInTimeRecovery: false },
    reservedConcurrency: { "*": 5, ingest: 20 },
    alarmEmail: "ops@example.invalid",
    sesIdentity: true,
    budget: { email: "ops@example.invalid", limitUsd: 1 },
    sentry: { dsn: "https://fakekey@o1.ingest.sentry.io/1", release: "waba-watchdog@abc123" },
  };
}

/** Waits until no new resource is registered for a few event-loop turns. */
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
const policyOf = (domain: string) =>
  JSON.parse(one("aws:iam/rolePolicy:RolePolicy", `${domain}-policy`).inputs.policy);
const actionsOf = (domain: string): string[] =>
  policyOf(domain).Statement.flatMap((s: any) => [s.Action].flat());

beforeAll(async () => {
  const { createBackend } = await import("../src/backend.js");
  createBackend(baseArgs());
  await settle();
});

describe("backend stack", () => {
  it("exposes every Lambda only through a Function URL with AWS_IAM auth", () => {
    const urls = ofType("aws:lambda/functionUrl:FunctionUrl");
    expect(urls).toHaveLength(testDomains.length);
    for (const u of urls) expect(u.inputs.authorizationType).toBe("AWS_IAM");
  });

  it("keeps logs 14 days and routes each Lambda to its own log group", () => {
    const groups = ofType("aws:cloudwatch/logGroup:LogGroup");
    expect(groups).toHaveLength(testDomains.length);
    for (const g of groups) expect(g.inputs.retentionInDays).toBe(14);
    const fn = one("aws:lambda/function:Function", "ingest");
    expect(fn.inputs.loggingConfig.logGroup).toBe("/aws/lambda/waba-watchdog-dev-ingest");
  });

  it("creates nothing with a fixed monthly cost", () => {
    const types = recorded.map((r) => r.type);
    const forbidden = [/^aws:kms\//, /^aws:apigateway/, /^aws:apigatewayv2/, /^aws:secretsmanager/, /^aws:ec2\/natGateway/, /^aws:ec2\/eip/];
    for (const t of types) for (const f of forbidden) expect(t).not.toMatch(f);
    for (const p of ofType("aws:ssm/parameter:Parameter")) {
      expect(p.inputs.type).toBe("SecureString");
      expect(p.inputs.tier).toBe("Standard");
      expect(p.inputs.keyId).toBeUndefined(); // AWS-managed aws/ssm key
    }
  });

  it("has one on-demand table with the infra-db key layout and TTL", () => {
    const tables = ofType("aws:dynamodb/table:Table");
    expect(tables).toHaveLength(1);
    const t = tables[0].inputs;
    expect(t.billingMode).toBe("PAY_PER_REQUEST");
    expect([t.hashKey, t.rangeKey]).toEqual(["PK", "SK"]);
    expect(
      t.globalSecondaryIndexes.map((g: any) => [
        g.name,
        ...g.keySchemas.map((k: any) => `${k.keyType}:${k.attributeName}`),
        g.projectionType,
      ]),
    ).toEqual([
      ["GSI1", "HASH:GSI1PK", "RANGE:GSI1SK", "ALL"],
      ["GSI2", "HASH:GSI2PK", "RANGE:GSI2SK", "ALL"],
    ]);
    expect(t.ttl).toEqual({ attributeName: "_ttl", enabled: true });
    expect(t.serverSideEncryption?.kmsKeyArn).toBeUndefined();
  });

  it("runs Lambdas on arm64 provided.al2023 with the env the crates read", () => {
    const ingest = one("aws:lambda/function:Function", "ingest").inputs;
    expect(ingest.architectures).toEqual(["arm64"]);
    expect(ingest.runtime).toBe("provided.al2023");
    expect(ingest.handler).toBe("bootstrap");
    const env = ingest.environment.variables;
    expect(env.DYNAMODB_TABLE).toBe("waba-watchdog-dev");
    expect(env.SSM_PREFIX).toBe("/waba-watchdog/dev");
    expect(env.EVENT_BUS_TOPIC_ARN).toContain("waba-watchdog-dev-events");
    expect(env.APP_ENV).toBe("dev");
    expect(env.SENTRY_DSN).toBe("https://fakekey@o1.ingest.sentry.io/1");
    expect(env.SENTRY_ENVIRONMENT).toBe("dev");
    expect(env.SENTRY_RELEASE).toBe("waba-watchdog@abc123");

    const ws = one("aws:lambda/function:Function", "workspace").inputs.environment.variables;
    expect(ws.AUTH_ISSUER).toBe("https://api.example.invalid");
    expect(ws.AUTH_AUDIENCE).toBe("waba-watchdog");
    expect(ws.SSM_PREFIX).toBe("/waba-watchdog/dev");
    expect(ws.SES_FROM_ADDRESS).toBeUndefined();
    expect(Object.keys(ws).some((k) => k.startsWith("CLERK"))).toBe(false);

    const auth = one("aws:lambda/function:Function", "auth").inputs.environment.variables;
    expect(auth.SES_FROM_ADDRESS).toBe("WABA Watchdog <login@example.invalid>");
    expect(auth.SSM_PREFIX).toBe("/waba-watchdog/dev");
    expect(ws.EVENT_BUS_TOPIC_ARN).toBeUndefined();
  });

  it("gives each Lambda its own least-privilege role", () => {
    expect(ofType("aws:iam/role:Role").filter((r) => r.name !== "scheduler-role")).toHaveLength(
      testDomains.length,
    );
    expect(actionsOf("ingest")).toContain("sns:Publish");
    expect(actionsOf("ingest")).toContain("ssm:GetParameter");
    expect(actionsOf("workspace")).not.toContain("sns:Publish");
    expect(actionsOf("workspace")).not.toContain("ses:SendEmail");
    expect(actionsOf("auth")).toContain("ses:SendEmail");
    const ses = policyOf("auth").Statement.find((s: any) => s.Action.includes("ses:SendEmail"));
    expect(ses.Condition).toEqual({ StringEquals: { "ses:FromAddress": "login@example.invalid" } });
    // Private keys only where they are used: verifiers get the public keys.
    const ssmOf = (d: string) =>
      policyOf(d).Statement.find((s: any) => s.Action.includes("ssm:GetParameter")).Resource;
    expect(ssmOf("workspace")).toEqual([expect.stringContaining("/auth_verification_keys")]);
    expect(ssmOf("auth")).toEqual([
      expect.stringContaining("/auth_signing_key"),
      expect.stringContaining("/auth_code_key"),
    ]);
    // DynamoDB: only the items of the domain's own entities (LeadingKeys).
    const dynamoOf = (d: string) =>
      policyOf(d).Statement.filter((st: any) => [st.Action].flat().some((a: string) => a.startsWith("dynamodb:")));
    const ingestDb = dynamoOf("ingest");
    expect(ingestDb).toHaveLength(1);
    expect(ingestDb[0].Condition).toEqual({
      "ForAllValues:StringLike": { "dynamodb:LeadingKeys": ["meta_app_connection#*", "webhook_payload#*"] },
    });
    expect(ingestDb[0].Action).toContain("dynamodb:PutItem");
    const readerDb = dynamoOf("reader");
    const readOnly = readerDb.find((st: any) => !st.Action.includes("dynamodb:PutItem"));
    expect(readOnly.Action).toEqual(["dynamodb:GetItem", "dynamodb:Query"]);
    expect(readOnly.Condition["ForAllValues:StringLike"]["dynamodb:LeadingKeys"]).toEqual(["workspace#*"]);
    const writes = readerDb.find((st: any) => st.Action.includes("dynamodb:PutItem"));
    expect(writes.Condition["ForAllValues:StringLike"]["dynamodb:LeadingKeys"]).toEqual(["feature_flag#*"]);
    // No unconditioned DynamoDB grant anywhere; no tables = no access.
    for (const d of testDomains) for (const st of dynamoOf(d.name)) expect(st.Condition).toBeDefined();
    expect(dynamoOf("workspace")).toEqual([]);
    expect(one("aws:lambda/function:Function", "workspace").inputs.environment.variables.DYNAMODB_TABLE).toBeUndefined();
    for (const d of testDomains) expect(actionsOf(d.name)).not.toContain("*");
    const ssm = policyOf("ingest").Statement.find((s: any) => s.Action.includes("ssm:GetParameter"));
    expect(ssm.Resource).toEqual([expect.stringContaining("/waba-watchdog/dev/cipher_master_keys")]);
  });

  it("protects the table from destroy and replace when deletion protection is on", () => {
    const t = one("aws:dynamodb/table:Table", "table");
    expect(t.inputs.deletionProtectionEnabled).toBe(true);
  });

  it("sets Pulumi protect exactly when deletion protection is on", async () => {
    const { tableOptions } = await import("../src/backend.js");
    expect(tableOptions({ deletionProtection: true, pointInTimeRecovery: true }).protect).toBe(true);
    expect(tableOptions({ deletionProtection: false, pointInTimeRecovery: false }).protect).toBe(false);
  });

  it("creates the SES domain identity of the From address with Easy DKIM", async () => {
    const id = one("aws:sesv2/emailIdentity:EmailIdentity", "ses-identity").inputs;
    expect(id.emailIdentity).toBe("example.invalid");
    expect(id.dkimSigningAttributes).toEqual({ nextSigningKeyLength: "RSA_2048_BIT" });
    const { sesDomain } = await import("../src/backend.js");
    expect(sesDomain("WABA Watchdog <login@Mail.Example.com>")).toBe("mail.example.com");
    expect(() => sesDomain("no-domain")).toThrow(/no domain/);
  });

  it("reserves concurrency per domain with a default", () => {
    expect(one("aws:lambda/function:Function", "ingest").inputs.reservedConcurrentExecutions).toBe(20);
    expect(one("aws:lambda/function:Function", "auth").inputs.reservedConcurrentExecutions).toBe(5);
  });

  it("alarms by email when a DLQ holds a message", () => {
    const alarms = ofType("aws:cloudwatch/metricAlarm:MetricAlarm");
    expect(alarms.map((a) => a.name)).toEqual(["billing-dlq-alarm"]);
    const a = alarms[0].inputs;
    expect(a.namespace).toBe("AWS/SQS");
    expect(a.metricName).toBe("ApproximateNumberOfMessagesVisible");
    expect(a.dimensions.QueueName).toBe("waba-watchdog-dev-billing-dlq");
    expect([a.comparisonOperator, a.threshold]).toEqual(["GreaterThanThreshold", 0]);
    expect(a.alarmActions).toEqual([expect.stringContaining("waba-watchdog-dev-alarms")]);
    const sub = one("aws:sns/topicSubscription:TopicSubscription", "alarms-email").inputs;
    expect([sub.protocol, sub.endpoint]).toEqual(["email", "ops@example.invalid"]);
  });

  it("subscribes a domain to its event types with a DLQ", () => {
    const subs = ofType("aws:sns/topicSubscription:TopicSubscription").filter((x) => x.name !== "alarms-email");
    expect(subs.map((s) => s.name)).toEqual(["billing-sub"]);
    const sub = subs[0].inputs;
    expect(JSON.parse(sub.filterPolicy)).toEqual({
      event_type: ["observation.message_status", "observation.phone_quality_update"],
    });
    expect(sub.filterPolicyScope).toBe("MessageAttributes");
    expect(JSON.parse(sub.redrivePolicy).deadLetterTargetArn).toContain("waba-watchdog-dev-billing-dlq");
    const fn = one("aws:lambda/function:Function", "billing").inputs;
    expect(fn.deadLetterConfig.targetArn).toContain("waba-watchdog-dev-billing-dlq");
    // DLQs only where async events arrive.
    expect(ofType("aws:sqs/queue:Queue").map((q) => q.name)).toEqual(["billing-dlq"]);
  });

  it("registers schedules in the group with the scheduler role", () => {
    const s = one("aws:scheduler/schedule:Schedule", "billing-trial-expiry").inputs;
    expect(s.groupName).toBe("waba-watchdog-dev");
    expect(s.scheduleExpression).toBe("rate(1 hour)");
    expect(s.target.roleArn).toContain("waba-watchdog-dev-scheduler");
    const policy = JSON.parse(one("aws:iam/rolePolicy:RolePolicy", "scheduler-policy").inputs.policy);
    expect(policy.Statement[0].Resource).toEqual([expect.stringContaining("waba-watchdog-dev-billing")]);
  });

  it("alarms on a $1 monthly budget", () => {
    const b = one("aws:budgets/budget:Budget", "budget").inputs;
    expect(b.budgetType).toBe("COST");
    expect(Number(b.limitAmount)).toBe(1);
    expect(b.limitUnit).toBe("USD");
    expect(b.timeUnit).toBe("MONTHLY");
    expect(b.notifications[0].subscriberEmailAddresses).toEqual(["ops@example.invalid"]);
  });
});

describe("domain list", () => {
  it("has unique names and a smoke check per domain", async () => {
    const { domains } = await import("../src/domains.js");
    expect(new Set(domains.map((d) => d.name)).size).toBe(domains.length);
    for (const d of domains) expect(d.smoke.path.startsWith("/")).toBe(true);
  });

  it("wires billing (09, 10, 12) and admin (08, 12) as their crates expect", async () => {
    const { domains } = await import("../src/domains.js");
    const ctx = {
      stack: "dev",
      appEnv: "dev",
      authIssuer: "https://i",
      authAudience: "waba-watchdog",
      authCookieSameSite: "Strict",
      sesFromAddress: "login@example.invalid",
      corsAllowedOrigins: "https://c",
      apiUrl: "https://api.example",
      appUrl: "https://app.example",
      paddle: { environment: "sandbox" as const, priceIds: "starter_monthly=pri_1" },
    };
    const by = (n: string) => domains.find((d) => d.name === n)!;
    // workspace announces `workspace.created`, billing starts the trial from it.
    expect(by("workspace").publishes).toBe(true);
    const billing = by("billing");
    expect(billing.publishes).toBe(true);
    // + AI Lints counted by templates (36) for the usage view, + monitored
    // Phone Number countries from ingest for the Regional Band (34).
    expect(billing.subscribes).toEqual(["workspace.created", "lint.ai_usage", "regional_band.countries"]);
    expect(billing.secrets).toEqual([
      "checkout_binding_key",
      "auth_verification_keys",
      "paddle_api_key",
      "paddle_webhook_secret",
    ]);
    // Template polling (22): daily + every 6 h on days 24-31 (the Lambda
    // keeps only the last 5 days of the month).
    const ingest = domains.find((d) => d.name === "ingest")!;
    expect(ingest.schedules).toEqual([
      { name: "poll-templates", expression: "cron(0 3 * * ? *)" },
      { name: "poll-templates-month-end", expression: "cron(0 0/6 24-31 * ? *)" },
      // Quality Rating (27): hourly; the 04:00 UTC run is the Safety Poll.
      { name: "poll-quality", expression: "cron(0 * * * ? *)" },
    ]);
    // Its own quality webhook Observations: re-read the rating at once.
    expect(ingest.subscribes).toEqual(["observation.phone_quality_update"]);
    // Trial expiry (09) and override expiry (12).
    expect(billing.schedules).toEqual([
      { name: "end-expired-trials", expression: "rate(1 hour)" },
      { name: "end-expired-overrides", expression: "rate(1 hour)" },
    ]);
    expect(billing.env!(ctx)).toMatchObject({
      WORKSPACE_API_URL: "https://api.example",
      AUTH_ISSUER: "https://i",
      APP_URL: "https://app.example",
      PAYMENTS_PROVIDER: "paddle",
      PADDLE_ENV: "sandbox",
      PADDLE_PRICE_IDS: "starter_monthly=pri_1",
    });
    expect(billing.env!({ ...ctx, paddle: { ...ctx.paddle, environment: "production" } }).PADDLE_ENV).toBe(
      "production",
    );
    expect(billing.env!({ ...ctx, apiUrl: undefined }).WORKSPACE_API_URL).toBeUndefined();
    expect(billing.env!({ ...ctx, appUrl: undefined }).APP_URL).toBeUndefined();
    // Webhook (no token, signature = auth) and admin overrides go to billing;
    // checkout (Discount Code checks, 11) is rate limited at the edge.
    expect(billing.routes).toEqual([
      { prefix: "/billing" },
      { prefix: "/billing/checkout", rateLimit: true },
      { prefix: "/billing/admin/", access: true },
      { prefix: "/billing/webhooks/paddle" },
    ]);
    const admin = by("admin");
    // Reads the workspace read model; writes feature flags and the audit log (12).
    expect(admin.tables).toMatchObject({ workspace: "read", feature_flag: "readwrite", audit_entry: "readwrite" });
    expect(admin.publishes).toBeFalsy();
    expect(admin.routes).toEqual([{ prefix: "/admin", access: true }]);
    expect(admin.secrets).toEqual(["auth_verification_keys"]);
    expect(admin.env!(ctx)).toMatchObject({ AUTH_MODE: "jwt", AUTH_ISSUER: "https://i", AUTH_AUDIENCE: "waba-watchdog" });
    // Estimated Spend (29) + Rate Card admin routes (28): product-only, so in `spend`, not in the generic admin.
    const spend = by("spend");
    expect(spend.routes).toEqual([{ prefix: "/spend" }, { prefix: "/spend/admin/", access: true }]);
    expect(spend.subscribes).toEqual(["observation.message_status"]);
    expect(spend.publishes).toBe(true);
    expect(spend.secrets).toEqual(["auth_verification_keys", "cipher_master_keys"]);
    expect(spend.schedules).toEqual([
      { name: "update-fx", expression: "cron(0 16 * * ? *)" },
      { name: "poll-pricing-analytics", expression: "rate(30 minutes)" },
    ]);
    expect(spend.tables).toEqual({
      rate_card_version: "readwrite",
      message_billing: "readwrite",
      service_month: "readwrite",
      spend_day: "readwrite",
      frequency_cap_failure: "readwrite",
      frequency_cap_window_count: "readwrite",
      fx_rate: "readwrite",
      meta_app_connection: "read",
      connected_waba: "read",
      coverage_watermark: "readwrite",
      meta_reported_spend: "readwrite",
      bsp_invoice: "readwrite",
      budget: "readwrite",
      budget_fired: "readwrite",
      alert_threshold_default: "read",
      alert_threshold_override: "read",
      feature_flag: "read",
      workspace: "read",
      user_profile: "read",
      member: "read",
      audit_entry: "readwrite",
    });
    // CORS lives only at the edge: no Lambda gets CORS env.
    for (const d of domains) expect(d.env?.(ctx) ?? {}).not.toHaveProperty("CORS_ALLOWED_ORIGINS");
    // Every token verifier gets the public keys.
    for (const d of domains.filter((x) => x.env?.(ctx).AUTH_MODE === "jwt"))
      expect(d.secrets).toContain("auth_verification_keys");
  });

  it("wires Continue with Google (44) only when a client id is configured", async () => {
    const { domains, secrets } = await import("../src/domains.js");
    const ctx = {
      stack: "dev",
      appEnv: "dev",
      authIssuer: "https://i",
      authAudience: "waba-watchdog",
      authCookieSameSite: "Strict",
      sesFromAddress: "login@example.invalid",
      corsAllowedOrigins: "https://app.example,https://admin.example",
      apiUrl: "https://api.example",
      paddle: { environment: "sandbox" as const, priceIds: "starter_monthly=pri_1" },
    };
    const auth = domains.find((d) => d.name === "auth")!;
    expect(auth.secrets).toContain("oidc_google_client_secret");
    // TOTP: own access tokens on the settings routes, sealed TOTP secrets.
    expect(auth.secrets).toEqual(expect.arrayContaining(["auth_verification_keys", "cipher_master_keys"]));
    expect(secrets.oidc_google_client_secret.required).toBe(false);
    // Edge: /auth/ covers GET /auth/oidc/google/{start,callback}.
    expect(auth.routes).toEqual([{ prefix: "/auth/", rateLimit: true }]);
    const off = auth.env!(ctx);
    expect(off.AUTH_OIDC_PROVIDERS).toBeUndefined();
    expect(off.AUTH_PUBLIC_URL).toBe("https://api.example");
    const on = auth.env!({ ...ctx, googleClientId: "123.apps.googleusercontent.com" });
    expect(on).toMatchObject({
      AUTH_OIDC_PROVIDERS: "google",
      AUTH_OIDC_GOOGLE_CLIENT_ID: "123.apps.googleusercontent.com",
      AUTH_PUBLIC_URL: "https://api.example",
      AUTH_ALLOWED_ORIGINS: "https://app.example,https://admin.example",
    });
  });

  it("wires Tech Provider (41) into ingest only when the product Meta app is configured", async () => {
    const { domains, secrets } = await import("../src/domains.js");
    const ctx = {
      stack: "dev",
      appEnv: "dev",
      authIssuer: "https://i",
      authAudience: "waba-watchdog",
      authCookieSameSite: "Strict",
      sesFromAddress: "login@example.invalid",
      corsAllowedOrigins: "https://c",
      paddle: { environment: "sandbox" as const, priceIds: "starter_monthly=pri_1" },
    };
    const ingest = domains.find((d) => d.name === "ingest")!;
    expect(secrets.meta_app_secret).toMatchObject({ config: "metaAppSecret", required: false });
    expect(secrets.meta_webhook_verify_token).toMatchObject({ config: "metaWebhookVerifyToken", required: false });
    for (const name of ["meta_app_secret", "meta_webhook_verify_token"] as const) {
      expect(domains.filter((d) => d.secrets?.includes(name)).map((d) => d.name)).toEqual(["ingest"]);
    }
    // Its app webhooks arrive under the existing /webhooks/meta/ prefix.
    expect(ingest.routes).toContainEqual({ prefix: "/webhooks/meta/" });
    const off = ingest.env!(ctx);
    expect(off.META_APP_ID).toBeUndefined();
    expect(off.AUTH_MODE).toBe("jwt");
    expect(ingest.env!({ ...ctx, metaAppId: "1234567890" })).toMatchObject({ META_APP_ID: "1234567890", AUTH_MODE: "jwt" });
  });

  it("wires the AI Lint model (36) into templates only when configured", async () => {
    const { domains, secrets, DEFAULT_LLM_MODEL } = await import("../src/domains.js");
    const ctx = {
      stack: "dev",
      appEnv: "dev",
      authIssuer: "https://i",
      authAudience: "waba-watchdog",
      authCookieSameSite: "Strict",
      sesFromAddress: "login@example.invalid",
      corsAllowedOrigins: "https://c",
      paddle: { environment: "sandbox" as const, priceIds: "starter_monthly=pri_1" },
    };
    const templates = domains.find((d) => d.name === "templates")!;
    expect(secrets.llm_api_key).toMatchObject({ config: "llmApiKey", required: false });
    expect(domains.filter((d) => d.secrets?.includes("llm_api_key")).map((d) => d.name)).toEqual(["templates"]);
    // The review and appeal text jobs: own events, run on the same Lambda, room for the model call.
    expect(templates.publishes).toBe(true);
    expect(templates.subscribes).toEqual([
      "entitlements.changed",
      "lint.review_requested",
      "appeal_pack.draft_requested",
      "observation.template_state",
      "observation.template_category_update",
      "observation.message_status",
    ]);
    expect(templates.timeoutSeconds).toBe(60);
    expect(templates.secrets).toEqual(["auth_verification_keys", "cipher_master_keys", "llm_api_key"]);
    expect(templates.schedules).toEqual([{ name: "poll-template-analytics", expression: "cron(0 2 * * ? *)" }]);
    expect(templates.tables).toMatchObject({
      ai_lint_usage: "readwrite",
      lint_review: "readwrite",
      appeal_draft: "readwrite",
      template_analytics_consent: "readwrite",
      template_analytics_daily: "readwrite",
      template_webhook_volume_daily: "readwrite",
      template_webhook_volume_seen: "readwrite",
      coverage_watermark: "readwrite",
      meta_app_connection: "read",
      connected_waba: "read",
      rate_card_version: "read",
      fx_rate: "read",
      audit_entry: "readwrite",
    });
    const off = templates.env!(ctx);
    expect(off.LLM_BASE_URL).toBeUndefined();
    expect(off.AUTH_MODE).toBe("jwt");
    const on = templates.env!({
      ...ctx,
      llm: { baseUrl: "https://llm.example/v1", model: DEFAULT_LLM_MODEL, jsonSchema: false },
    });
    expect(on).toMatchObject({
      LLM_BASE_URL: "https://llm.example/v1",
      LLM_MODEL: "gemini-2.5-flash-lite",
      LLM_JSON_SCHEMA: "false",
    });
    // The key comes from SSM, never from env.
    expect(on).not.toHaveProperty("LLM_API_KEY");
  });

  it("wires alerts (23): signals in, email out, outbox schedule, app deep links", async () => {
    const { domains } = await import("../src/domains.js");
    const alerts = domains.find((d) => d.name === "alerts")!;
    expect(alerts.subscribes).toEqual([
      "reclassification.detected",
      "phone_quality.changed",
      "budget.threshold_reached",
      "frequency_cap.counted",
    ]);
    expect(alerts.publishes).toBeUndefined();
    expect(alerts.sendsEmail).toBe(true);
    expect(alerts.schedules).toEqual([{ name: "deliver-alerts", expression: "rate(5 minutes)" }]);
    expect(alerts.routes).toEqual([{ prefix: "/alerts" }, { prefix: "/alerts/admin/", access: true }]);
    const ctx = {
      stack: "dev",
      appEnv: "dev",
      authIssuer: "https://i",
      authAudience: "waba-watchdog",
      authCookieSameSite: "Strict",
      sesFromAddress: "login@example.invalid",
      corsAllowedOrigins: "https://c",
      paddle: { environment: "sandbox" as const, priceIds: "starter_monthly=pri_1" },
    };
    expect(alerts.env!({ ...ctx, appUrl: "https://app.example" })).toMatchObject({
      APP_URL: "https://app.example",
      AUTH_MODE: "jwt",
    });
    // The templates Lambda publishes the signal alerts consumes.
    expect(domains.find((d) => d.name === "templates")!.publishes).toBe(true);
  });

  it("wires alert Channels (25): sealed webhook URLs, the Telegram bot only when configured", async () => {
    const { domains, secrets } = await import("../src/domains.js");
    const alerts = domains.find((d) => d.name === "alerts")!;
    expect(alerts.secrets).toEqual(["auth_verification_keys", "cipher_master_keys", "telegram_bot_token"]);
    expect(secrets.telegram_bot_token).toMatchObject({ config: "telegramBotToken", required: false });
    expect(domains.filter((d) => d.secrets?.includes("telegram_bot_token")).map((d) => d.name)).toEqual(["alerts"]);
    expect(alerts.tables).toMatchObject({
      alert_channel: "readwrite",
      alert_channel_test: "readwrite",
      alert_telegram_link: "readwrite",
      alert_telegram_offset: "readwrite",
      // Frequency-Cap spike cooldown per WABA (ticket 33).
      alert_frequency_cap_cooldown: "readwrite",
    });
    const ctx = {
      stack: "dev",
      appEnv: "dev",
      authIssuer: "https://i",
      authAudience: "waba-watchdog",
      authCookieSameSite: "Strict",
      sesFromAddress: "login@example.invalid",
      corsAllowedOrigins: "https://c",
      paddle: { environment: "sandbox" as const, priceIds: "starter_monthly=pri_1" },
    };
    expect(alerts.env!(ctx).TELEGRAM_BOT_USERNAME).toBeUndefined();
    const on = alerts.env!({ ...ctx, telegramBotUsername: "WabaWatchdogBot" });
    expect(on).toMatchObject({ TELEGRAM_BOT_USERNAME: "WabaWatchdogBot", AUTH_MODE: "jwt" });
    // The token comes from SSM, never from env.
    expect(on).not.toHaveProperty("TELEGRAM_BOT_TOKEN");
  });

  it("gives only ingest the required Recipient Hash key", async () => {
    const { domains, secrets } = await import("../src/domains.js");
    expect(secrets.phone_hash_key).toMatchObject({ config: "phoneHashKey", required: true });
    const users = domains.filter((d) => d.secrets?.includes("phone_hash_key")).map((d) => d.name);
    expect(users).toEqual(["ingest"]);
  });

  it("requires the checkout binding key (a placeholder would let anyone sign a Workspace)", async () => {
    const { secrets } = await import("../src/domains.js");
    expect(secrets.checkout_binding_key).toMatchObject({ config: "checkoutBindingKey", required: true });
  });

  it("puts only the admin API routes behind Cloudflare Access", async () => {
    const { accessPrefixes, domains } = await import("../src/domains.js");
    expect(accessPrefixes(domains).sort()).toEqual(["/admin", "/alerts/admin/", "/billing/admin/", "/spend/admin/", "/templates/admin/"]);
  });

  it("requires the Paddle secrets (a placeholder webhook secret could sign webhooks)", async () => {
    const { secrets } = await import("../src/domains.js");
    expect(secrets.paddle_webhook_secret).toMatchObject({ config: "paddleWebhookSecret", required: true });
    expect(secrets.paddle_api_key).toMatchObject({ config: "paddleApiKey", required: true });
  });

  it("rejects a missing required secret", async () => {
    const { createBackend } = await import("../src/backend.js");
    expect(() => createBackend({ ...baseArgs(), prefix: "x", secretValues: {} })).toThrow(
      /cipherMasterKeys/,
    );
  });
});
