// The edge (ADR-0004): a Cloudflare Worker on `*.workers.dev` (and
// `api.<domain>` once a zone exists) that routes path prefixes to the
// domain Function URLs and signs them SigV4 with an IAM user that may only
// invoke those URLs. Route table: `routes` in the domain list.

import * as aws from "@pulumi/aws";
import * as cloudflare from "@pulumi/cloudflare";
import * as pulumi from "@pulumi/pulumi";

import type { DomainSpec } from "./domains.js";

/** Worker binding names; edge/src/proxy.ts `Env` reads the same. */
export const EDGE_BINDINGS = {
  routes: "ROUTES",
  corsOrigins: "CORS_ALLOWED_ORIGINS",
  accessKeyId: "AWS_ACCESS_KEY_ID",
  secretAccessKey: "AWS_SECRET_ACCESS_KEY",
  rateLimiter: "AUTH_RATE_LIMITER",
  accessTeamDomain: "ACCESS_TEAM_DOMAIN",
  accessAud: "ACCESS_AUD",
} as const;

export interface EdgeArgs {
  /** Physical name prefix, e.g. `waba-watchdog-dev`. Worker script = `<prefix>-edge`. */
  prefix: string;
  stack: string;
  cloudflareAccountId: string;
  domains: DomainSpec[];
  functionUrls: Record<string, pulumi.Input<string>>;
  functionArns: Record<string, pulumi.Input<string>>;
  /** Comma separated app/admin origins (CORS at the edge). */
  corsAllowedOrigins: pulumi.Input<string>;
  /** Bundled ES module (edge/dist/index.js). */
  script: string;
  compatibilityDate: string;
  rateLimit: { namespaceId: string; limit: number; period: number };
  /** `api.<domain>` on a Cloudflare zone; omitted = workers.dev only. */
  customDomain?: { hostname: string; zoneId: string };
  /**
   * Cloudflare Access app of the admin API paths (`access` routes): team
   * domain + audience tag, for the Worker's JWT check. Omitted = those
   * routes answer 500 (fail closed).
   */
  access?: { teamDomain: pulumi.Input<string>; aud: pulumi.Input<string> };
}

export interface EdgeOutputs {
  scriptName: pulumi.Output<string>;
  invokerUserArn: pulumi.Output<string>;
  /** `https://api.<domain>` when a custom domain is set. */
  customUrl?: pulumi.Output<string>;
}

export interface RouteEntry {
  prefix: string;
  domain: string;
  origin: string;
  rateLimit?: boolean;
  access?: boolean;
}

/** Route table for the Worker from the domain list and the Function URLs. */
export function edgeRoutes(
  domains: DomainSpec[],
  functionUrls: Record<string, string>,
): RouteEntry[] {
  const seen = new Set<string>();
  const out: RouteEntry[] = [];
  for (const d of domains) {
    for (const r of d.routes ?? []) {
      if (!r.prefix.startsWith("/")) throw new Error(`route prefix must start with /: ${d.name} ${r.prefix}`);
      if (seen.has(r.prefix)) throw new Error(`duplicate route prefix: ${r.prefix}`);
      seen.add(r.prefix);
      const url = functionUrls[d.name];
      if (!url) throw new Error(`no Function URL for ${d.name}`);
      out.push({
        prefix: r.prefix,
        domain: d.name,
        origin: new URL(url).origin,
        ...(r.rateLimit ? { rateLimit: true } : {}),
        ...(r.access ? { access: true } : {}),
      });
    }
  }
  return out;
}

/**
 * Public API base URL, known before anything is created (Lambda env and
 * frontend builds need it, and the Worker itself depends on the Lambdas):
 * `https://<edgeHostname>`, else `https://<prefix>-edge.<account
 * subdomain>.workers.dev`, else undefined.
 */
export function edgeApiUrl(o: {
  prefix: string;
  edgeHostname?: string;
  workersSubdomain?: string;
}): string | undefined {
  if (o.edgeHostname) return `https://${o.edgeHostname}`;
  if (o.workersSubdomain) {
    const sub = o.workersSubdomain.replace(/\.workers\.dev$/, "");
    return `https://${o.prefix}-edge.${sub}.workers.dev`;
  }
  return undefined;
}

/** Comma separated CORS origins: configured ones plus the given (Pages) origins, deduplicated. */
export function mergeOrigins(configured: string, extra: string[]): string {
  const all = [...configured.split(","), ...extra].map((o) => o.trim().replace(/\/+$/, "")).filter(Boolean);
  return [...new Set(all)].join(",");
}

export function createEdge(args: EdgeArgs): EdgeOutputs {
  const tags = { project: "waba-watchdog", stack: args.stack };
  const routed = args.domains.filter((d) => (d.routes?.length ?? 0) > 0);
  const scriptName = `${args.prefix}-edge`;

  // IAM user for the Worker: may only call the routed Function URLs.
  // `lambda:InvokeFunction` is also needed for Function URLs created since
  // Oct 2025; the condition keeps it to calls that come through the URL.
  const user = new aws.iam.User("edge-invoker", { name: `${args.prefix}-edge-invoker`, tags });
  const arns = routed.map((d) => args.functionArns[d.name]);
  new aws.iam.UserPolicy("edge-invoker-policy", {
    user: user.name,
    policy: pulumi.jsonStringify({
      Version: "2012-10-17",
      Statement: [
        {
          Effect: "Allow",
          Action: "lambda:InvokeFunctionUrl",
          Resource: arns,
          Condition: { StringEquals: { "lambda:FunctionUrlAuthType": "AWS_IAM" } },
        },
        {
          Effect: "Allow",
          Action: "lambda:InvokeFunction",
          Resource: arns,
          Condition: { Bool: { "lambda:InvokedViaFunctionUrl": "true" } },
        },
      ],
    }),
  });
  // The secret lands in the Pulumi state (encrypted with the stack
  // passphrase) and in the Worker secret. Rotate: replace this resource.
  const key = new aws.iam.AccessKey("edge-invoker-key", { user: user.name });

  const urls = pulumi.all(Object.fromEntries(routed.map((d) => [d.name, args.functionUrls[d.name]])));
  const routesJson = urls.apply((u) => JSON.stringify(edgeRoutes(routed, u)));

  const script = new cloudflare.WorkersScript("edge", {
    accountId: args.cloudflareAccountId,
    scriptName,
    content: args.script,
    mainModule: "index.js",
    compatibilityDate: args.compatibilityDate,
    bindings: [
      { name: EDGE_BINDINGS.routes, type: "json", json: routesJson },
      { name: EDGE_BINDINGS.corsOrigins, type: "plain_text", text: args.corsAllowedOrigins },
      { name: EDGE_BINDINGS.accessKeyId, type: "secret_text", text: key.id },
      { name: EDGE_BINDINGS.secretAccessKey, type: "secret_text", text: key.secret },
      {
        name: EDGE_BINDINGS.rateLimiter,
        type: "ratelimit",
        namespaceId: args.rateLimit.namespaceId,
        simple: { limit: args.rateLimit.limit, period: args.rateLimit.period },
      },
      ...(args.access
        ? [
            { name: EDGE_BINDINGS.accessTeamDomain, type: "plain_text", text: args.access.teamDomain },
            { name: EDGE_BINDINGS.accessAud, type: "plain_text", text: args.access.aud },
          ]
        : []),
    ],
    // console.* logs only. Invocation logs record the request URL, and some
    // routes carry secrets in the query (Meta `hub.verify_token`, OIDC
    // `code`/`state`): off, and query strings redacted anyway (IN-08).
    observability: {
      enabled: true,
      redactQueryString: true,
      logs: { enabled: true, invocationLogs: false },
    },
  });

  // `https://<script>.<account subdomain>.workers.dev` until a domain exists.
  new cloudflare.WorkersScriptSubdomain("edge-workers-dev", {
    accountId: args.cloudflareAccountId,
    scriptName: script.scriptName,
    enabled: true,
    previewsEnabled: false,
  });

  let customUrl: pulumi.Output<string> | undefined;
  if (args.customDomain) {
    const domain = new cloudflare.WorkersCustomDomain("edge-domain", {
      accountId: args.cloudflareAccountId,
      hostname: args.customDomain.hostname,
      service: script.scriptName,
      zoneId: args.customDomain.zoneId,
    });
    customUrl = pulumi.interpolate`https://${domain.hostname}`;
  }

  return { scriptName: script.scriptName, invokerUserArn: user.arn, customUrl };
}
