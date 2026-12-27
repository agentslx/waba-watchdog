// The backend stack: one DynamoDB table, one Lambda per domain (Function URL
// with AWS_IAM auth), the SNS event bus with per-domain filtered
// subscriptions + DLQs, EventBridge Scheduler, SSM secrets, log retention
// and the budget alarm.
//
// $0 fixed cost (docs/design.md section 1): no customer-managed KMS key, no
// NAT, no API Gateway, no Secrets Manager. SQS is used only as an SNS/Lambda
// dead-letter target with no pollers, so an idle queue makes no requests.

import * as aws from "@pulumi/aws";
import * as pulumi from "@pulumi/pulumi";

import type { DomainContext, DomainSpec, SecretName, TableAccess } from "./domains.js";
import { secrets as secretSpecs } from "./domains.js";

export const LOG_RETENTION_DAYS = 14;

/** GSI slots of infra-db's DynamoDB impl (`MAX_INDEXES` = 2). */
const GSI_SLOTS = [1, 2];
/** TTL attribute of infra-db's DynamoDB impl. */
const TTL_ATTRIBUTE = "_ttl";

export interface BackendArgs {
  /** Physical name prefix, e.g. `saas-template-dev`. */
  prefix: string;
  /** SSM path prefix, e.g. `/saas-template/dev` (no trailing slash). */
  ssmPrefix: string;
  ctx: DomainContext;
  domains: DomainSpec[];
  /** Zipped `bootstrap` of a domain. */
  artifact: (domain: string) => pulumi.asset.Archive;
  /** SSM values by secret name; required secrets must be present. */
  secretValues: Partial<Record<SecretName, pulumi.Input<string>>>;
  /** Deletion protection also sets Pulumi `protect` (no destroy or replace). */
  table: { deletionProtection: boolean; pointInTimeRecovery: boolean };
  /**
   * Reserved concurrency per domain (`"*"` = every domain without its own
   * value). Caps a function (flood, spend) and keeps that much for it in
   * the shared account pool. Free. Omitted = no reservation (needs an
   * account limit of at least 100 + the sum: deployment/README.md).
   */
  reservedConcurrency?: Record<string, number>;
  /**
   * Email for operational alarms (one per DLQ: a message there is a lost
   * event). Omitted = no alarms. CloudWatch: 10 alarms free per account.
   */
  alarmEmail?: string;
  /**
   * Create the SES domain identity (Easy DKIM) of `sesFromAddress`. One per
   * account and domain: the stack that owns it sets this (dev), the other
   * reuses it. DNS records stay a human step (output `sesDkimRecords`).
   */
  sesIdentity?: boolean;
  /** Account-wide monthly cost budget; omitted = no budget in this stack. */
  budget?: { email: string; limitUsd: number };
  /**
   * Sentry for every Lambda (`infra-observability`): `SENTRY_DSN`,
   * `SENTRY_ENVIRONMENT` (= `APP_ENV`), `SENTRY_RELEASE`. Omitted = off.
   */
  sentry?: { dsn: string; release?: string };
}

export interface BackendOutputs {
  tableName: pulumi.Output<string>;
  topicArn: pulumi.Output<string>;
  functionNames: Record<string, pulumi.Output<string>>;
  functionArns: Record<string, pulumi.Output<string>>;
  functionUrls: Record<string, pulumi.Output<string>>;
  dlqUrls: Record<string, pulumi.Output<string>>;
  schedulerGroup: pulumi.Output<string>;
  schedulerRoleArn: pulumi.Output<string>;
  /** CNAME records to add at the DNS host (only with `sesIdentity`). */
  sesDkimRecords?: pulumi.Output<{ name: string; type: "CNAME"; value: string }[]>;
}

export function createBackend(args: BackendArgs): BackendOutputs {
  const { prefix, domains } = args;
  const tags = { project: "saas-template", stack: args.ctx.stack };
  assertUniqueNames(domains);
  // Validate before creating anything.
  const usedSecrets = [...new Set(domains.flatMap((d) => d.secrets ?? []))];
  for (const name of usedSecrets) {
    const spec = secretSpecs[name];
    if (args.secretValues[name] === undefined && spec.required) {
      throw new Error(
        `secret ${name} is required: pulumi config set --secret ${spec.config} <value>`,
      );
    }
  }

  const table = new aws.dynamodb.Table("table", {
    name: prefix,
    billingMode: "PAY_PER_REQUEST",
    hashKey: "PK",
    rangeKey: "SK",
    attributes: [
      { name: "PK", type: "S" },
      { name: "SK", type: "S" },
      ...GSI_SLOTS.flatMap((n) => [
        { name: `GSI${n}PK`, type: "S" },
        { name: `GSI${n}SK`, type: "S" },
      ]),
    ],
    globalSecondaryIndexes: GSI_SLOTS.map((n) => ({
      name: `GSI${n}`,
      keySchemas: [
        { attributeName: `GSI${n}PK`, keyType: "HASH" },
        { attributeName: `GSI${n}SK`, keyType: "RANGE" },
      ],
      projectionType: "ALL",
    })),
    ttl: { attributeName: TTL_ATTRIBUTE, enabled: true },
    pointInTimeRecovery: { enabled: args.table.pointInTimeRecovery },
    deletionProtectionEnabled: args.table.deletionProtection,
    // Default encryption: AWS owned key (free). No customer-managed KMS.
    tags,
  }, tableOptions(args.table));

  const topic = new aws.sns.Topic("events", { name: `${prefix}-events`, tags });

  // SSM SecureString, standard tier, AWS-managed key `aws/ssm` (free). Its
  // key policy lets any principal allowed `ssm:GetParameter` decrypt, so the
  // roles need no KMS statement.
  const params = new Map<SecretName, aws.ssm.Parameter>();
  for (const name of usedSecrets) {
    const spec = secretSpecs[name];
    const value = args.secretValues[name];
    params.set(
      name,
      new aws.ssm.Parameter(`secret-${name}`, {
        name: `${args.ssmPrefix}/${name}`,
        type: "SecureString",
        tier: "Standard",
        value: pulumi.secret(value ?? "unset"),
        description: spec.description,
        tags,
      }),
    );
  }

  const alarmTopic = args.alarmEmail
    ? new aws.sns.Topic("alarms", { name: `${prefix}-alarms`, tags })
    : undefined;
  if (alarmTopic) {
    new aws.sns.TopicSubscription("alarms-email", {
      topic: alarmTopic.arn,
      protocol: "email",
      endpoint: args.alarmEmail!,
    });
  }

  let sesDkimRecords: BackendOutputs["sesDkimRecords"];
  if (args.sesIdentity) {
    const domain = sesDomain(args.ctx.sesFromAddress);
    const identity = new aws.sesv2.EmailIdentity("ses-identity", {
      emailIdentity: domain,
      dkimSigningAttributes: { nextSigningKeyLength: "RSA_2048_BIT" },
      tags,
    });
    sesDkimRecords = identity.dkimSigningAttributes.apply((a) =>
      (a.tokens ?? []).map((t) => ({
        name: `${t}._domainkey.${domain}`,
        type: "CNAME" as const,
        value: `${t}.dkim.amazonses.com`,
      })),
    );
  }

  const schedulerGroup = new aws.scheduler.ScheduleGroup("schedules", { name: prefix, tags });
  const schedulerRole = new aws.iam.Role("scheduler-role", {
    name: `${prefix}-scheduler`,
    assumeRolePolicy: assumeRole("scheduler.amazonaws.com"),
    tags,
  });
  const schedulerGrants: { fn: pulumi.Output<string>; dlq: pulumi.Output<string> }[] = [];

  const functionNames: Record<string, pulumi.Output<string>> = {};
  const functionArns: Record<string, pulumi.Output<string>> = {};
  const functionUrls: Record<string, pulumi.Output<string>> = {};
  const dlqUrls: Record<string, pulumi.Output<string>> = {};

  for (const d of domains) {
    const fnName = `${prefix}-${d.name}`;
    const tables = Object.entries(d.tables ?? {});
    const async = (d.subscribes?.length ?? 0) > 0 || (d.schedules?.length ?? 0) > 0;

    const logGroup = new aws.cloudwatch.LogGroup(`${d.name}-logs`, {
      name: `/aws/lambda/${fnName}`,
      retentionInDays: LOG_RETENTION_DAYS,
      tags,
    });

    // Async invocations (SNS, Scheduler) that still fail after retries land
    // here. Only created for domains that receive async events.
    const dlq = async
      ? new aws.sqs.Queue(`${d.name}-dlq`, {
          name: `${fnName}-dlq`,
          messageRetentionSeconds: 14 * 24 * 3600,
          sqsManagedSseEnabled: true,
          tags,
        })
      : undefined;

    const role = new aws.iam.Role(`${d.name}-role`, {
      name: `${fnName}-lambda`,
      assumeRolePolicy: assumeRole("lambda.amazonaws.com"),
      tags,
    });

    const statements: pulumi.Input<aws.iam.PolicyStatement>[] = [
      {
        Effect: "Allow",
        Action: ["logs:CreateLogStream", "logs:PutLogEvents"],
        Resource: pulumi.interpolate`${logGroup.arn}:*`,
      },
    ];
    for (const access of ["read", "readwrite"] as const) {
      const names = tables.filter(([, a]) => a === access).map(([n]) => n).sort();
      if (names.length === 0) continue;
      statements.push({
        Effect: "Allow",
        Action: DYNAMODB_ACTIONS[access],
        Resource: [table.arn, pulumi.interpolate`${table.arn}/index/*`],
        Condition: { "ForAllValues:StringLike": { "dynamodb:LeadingKeys": names.map(leadingKeys) } },
      });
    }
    if (d.publishes) {
      statements.push({ Effect: "Allow", Action: ["sns:Publish"], Resource: topic.arn });
    }
    if (d.secrets?.length) {
      statements.push({
        Effect: "Allow",
        Action: ["ssm:GetParameter"],
        Resource: d.secrets.map((s) => params.get(s)!.arn),
      });
    }
    if (d.sendsEmail) {
      // Identity ARNs depend on the (not yet known) domain; scoped by the From condition.
      statements.push({
        Effect: "Allow",
        Action: ["ses:SendEmail"],
        Resource: "*",
        Condition: { StringEquals: { "ses:FromAddress": fromAddress(args.ctx.sesFromAddress) } },
      });
    }
    if (dlq) {
      statements.push({ Effect: "Allow", Action: ["sqs:SendMessage"], Resource: dlq.arn });
    }
    new aws.iam.RolePolicy(`${d.name}-policy`, {
      role: role.id,
      policy: pulumi.output({ Version: "2012-10-17", Statement: statements }).apply((p) =>
        JSON.stringify(p),
      ),
    });

    const env: Record<string, pulumi.Input<string>> = {
      APP_ENV: args.ctx.appEnv,
      RUST_LOG: "info",
      ...(tables.length > 0 ? { DYNAMODB_TABLE: table.name } : {}),
      ...(d.publishes ? { EVENT_BUS_TOPIC_ARN: topic.arn } : {}),
      ...(d.secrets?.length ? { SSM_PREFIX: args.ssmPrefix } : {}),
      ...(args.sentry
        ? {
            SENTRY_DSN: args.sentry.dsn,
            SENTRY_ENVIRONMENT: args.ctx.appEnv,
            ...(args.sentry.release ? { SENTRY_RELEASE: args.sentry.release } : {}),
          }
        : {}),
      ...(d.sendsEmail ? { SES_FROM_ADDRESS: args.ctx.sesFromAddress } : {}),
      ...(d.env?.(args.ctx) ?? {}),
    };

    const fn = new aws.lambda.Function(
      d.name,
      {
        name: fnName,
        runtime: "provided.al2023",
        architectures: ["arm64"],
        handler: "bootstrap",
        code: args.artifact(d.name),
        memorySize: d.memoryMb ?? 256,
        timeout: d.timeoutSeconds ?? 10,
        role: role.arn,
        environment: { variables: env },
        loggingConfig: { logFormat: "Text", logGroup: logGroup.name },
        deadLetterConfig: dlq ? { targetArn: dlq.arn } : undefined,
        reservedConcurrentExecutions: reserved(args.reservedConcurrency, d.name),
        tags,
      },
      { dependsOn: [logGroup] },
    );

    const url = new aws.lambda.FunctionUrl(`${d.name}-url`, {
      functionName: fn.name,
      authorizationType: "AWS_IAM",
    });

    if (dlq) {
      new aws.lambda.FunctionEventInvokeConfig(`${d.name}-async`, {
        functionName: fn.name,
        maximumRetryAttempts: 2,
      });
      dlqUrls[d.name] = dlq.url;
      if (alarmTopic) {
        new aws.cloudwatch.MetricAlarm(`${d.name}-dlq-alarm`, {
          name: `${fnName}-dlq-not-empty`,
          alarmDescription: `Events for ${d.name} failed after retries and wait in ${fnName}-dlq (kept 14 days). Runbook: docs/runbooks/dlq.md`,
          namespace: "AWS/SQS",
          metricName: "ApproximateNumberOfMessagesVisible",
          dimensions: { QueueName: dlq.name },
          statistic: "Maximum",
          period: 300,
          evaluationPeriods: 1,
          threshold: 0,
          comparisonOperator: "GreaterThanThreshold",
          treatMissingData: "notBreaching",
          alarmActions: [alarmTopic.arn],
          okActions: [alarmTopic.arn],
          tags,
        });
      }
    }

    if (d.subscribes?.length && dlq) {
      new aws.lambda.Permission(`${d.name}-sns-invoke`, {
        function: fn.name,
        action: "lambda:InvokeFunction",
        principal: "sns.amazonaws.com",
        sourceArn: topic.arn,
      });
      new aws.sqs.QueuePolicy(`${d.name}-dlq-policy`, {
        queueUrl: dlq.url,
        policy: pulumi.jsonStringify({
          Version: "2012-10-17",
          Statement: [
            {
              Effect: "Allow",
              Principal: { Service: "sns.amazonaws.com" },
              Action: "sqs:SendMessage",
              Resource: dlq.arn,
              Condition: { ArnEquals: { "aws:SourceArn": topic.arn } },
            },
          ],
        }),
      });
      new aws.sns.TopicSubscription(`${d.name}-sub`, {
        topic: topic.arn,
        protocol: "lambda",
        endpoint: fn.arn,
        filterPolicyScope: "MessageAttributes",
        filterPolicy: JSON.stringify({ event_type: [...d.subscribes].sort() }),
        redrivePolicy: pulumi.jsonStringify({ deadLetterTargetArn: dlq.arn }),
      });
    }

    for (const s of d.schedules ?? []) {
      new aws.scheduler.Schedule(`${d.name}-${s.name}`, {
        name: `${d.name}-${s.name}`,
        groupName: schedulerGroup.name,
        scheduleExpression: s.expression,
        scheduleExpressionTimezone: s.timezone ?? "UTC",
        flexibleTimeWindow: { mode: "OFF" },
        target: {
          arn: fn.arn,
          roleArn: schedulerRole.arn,
          input: JSON.stringify({ schedule: s.name, ...(s.input ?? {}) }),
          retryPolicy: { maximumRetryAttempts: 2 },
          deadLetterConfig: { arn: dlq!.arn },
        },
      });
    }
    if (d.schedules?.length && dlq) {
      schedulerGrants.push({ fn: fn.arn, dlq: dlq.arn });
    }

    functionNames[d.name] = fn.name;
    functionArns[d.name] = fn.arn;
    functionUrls[d.name] = url.functionUrl;
  }

  // The scheduler role is always there; it gets permissions only once a
  // domain declares schedules.
  if (schedulerGrants.length > 0) {
    new aws.iam.RolePolicy("scheduler-policy", {
      role: schedulerRole.id,
      policy: pulumi.jsonStringify({
        Version: "2012-10-17",
        Statement: [
          {
            Effect: "Allow",
            Action: "lambda:InvokeFunction",
            Resource: schedulerGrants.map((g) => g.fn),
          },
          { Effect: "Allow", Action: "sqs:SendMessage", Resource: schedulerGrants.map((g) => g.dlq) },
        ],
      }),
    });
  }

  if (args.budget) {
    new aws.budgets.Budget("budget", {
      name: `${prefix}-monthly`,
      budgetType: "COST",
      limitAmount: args.budget.limitUsd.toFixed(2),
      limitUnit: "USD",
      timeUnit: "MONTHLY",
      notifications: (["ACTUAL", "FORECASTED"] as const).map((notificationType) => ({
        comparisonOperator: "GREATER_THAN",
        threshold: 100,
        thresholdType: "PERCENTAGE",
        notificationType,
        subscriberEmailAddresses: [args.budget!.email],
      })),
    });
  }

  return {
    tableName: table.name,
    topicArn: topic.arn,
    functionNames,
    functionArns,
    functionUrls,
    dlqUrls,
    schedulerGroup: schedulerGroup.name,
    schedulerRoleArn: schedulerRole.arn,
    sesDkimRecords,
  };
}

const DYNAMODB_ACTIONS: Record<TableAccess, string[]> = {
  read: ["dynamodb:GetItem", "dynamodb:Query"],
  readwrite: [
    "dynamodb:GetItem",
    "dynamodb:Query",
    "dynamodb:PutItem",
    "dynamodb:UpdateItem",
    "dynamodb:DeleteItem",
    "dynamodb:ConditionCheckItem",
  ],
};

/**
 * `dynamodb:LeadingKeys` pattern for an entity's items. infra-db's DynamoDB
 * impl starts every partition key, table and index, with `<table>#`
 * (`backend/shared/modules/db/src/dynamodb.rs`); keep the two in step
 * (ADR-0002). Entity names are `[a-z0-9_]`, so `<table>#*` matches only
 * that entity.
 */
export function leadingKeys(entityTable: string): string {
  if (!/^[a-z0-9_]+$/.test(entityTable)) throw new Error(`bad entity table name: ${entityTable}`);
  return `${entityTable}#*`;
}

/** Pulumi options of the table: `protect` follows deletion protection (IN-09). */
export function tableOptions(table: BackendArgs["table"]): pulumi.CustomResourceOptions {
  return { protect: table.deletionProtection };
}

function reserved(config: Record<string, number> | undefined, domain: string): number | undefined {
  const n = config?.[domain] ?? config?.["*"];
  if (n !== undefined && (!Number.isInteger(n) || n < 0)) {
    throw new Error(`reserved concurrency for ${domain} must be a whole number >= 0`);
  }
  return n;
}

function assumeRole(service: string): string {
  return JSON.stringify({
    Version: "2012-10-17",
    Statement: [{ Effect: "Allow", Principal: { Service: service }, Action: "sts:AssumeRole" }],
  });
}

function assertUniqueNames(domains: DomainSpec[]): void {
  const seen = new Set<string>();
  for (const d of domains) {
    if (!/^[a-z][a-z0-9-]*$/.test(d.name)) throw new Error(`bad domain name: ${d.name}`);
    if (seen.has(d.name)) throw new Error(`duplicate domain: ${d.name}`);
    seen.add(d.name);
    for (const s of d.schedules ?? []) {
      if (!/^[a-z0-9-]+$/.test(s.name)) throw new Error(`bad schedule name: ${d.name}/${s.name}`);
    }
  }
}

/** `SaaS Template <login@x.com>` -> `x.com` (the SES domain identity). */
export function sesDomain(from: string): string {
  const address = fromAddress(from);
  const at = address.lastIndexOf("@");
  if (at < 1 || at === address.length - 1) throw new Error(`sesFromAddress has no domain: ${from}`);
  return address.slice(at + 1).toLowerCase();
}

/** `SaaS Template <login@x.com>` -> `login@x.com` (the `ses:FromAddress` condition value). */
export function fromAddress(from: string): string {
  const m = /<([^>]+)>/.exec(from);
  return (m ? m[1] : from).trim();
}
