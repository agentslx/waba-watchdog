// Test helpers: a recording upstream, and an independent SigV4 / HMAC
// implementation (WebCrypto only) to check the Worker's output against.

import type { Deps, Env } from "../src/proxy.js";

export const FAKE_CREDENTIALS = {
  // Clearly fake (AWS docs example shape).
  accessKeyId: "AKIAEDGETESTFAKE0000",
  secretAccessKey: "edge-test-fake-secret-access-key-0000000",
};

export const EXAMPLE_URL = "https://example0fake0id.lambda-url.us-east-1.on.aws";
export const WORKSPACE_URL = "https://workspace0fake0id.lambda-url.us-east-1.on.aws";
export const BILLING_URL = "https://billing0fake0id.lambda-url.us-east-1.on.aws";

export const APP_ORIGIN = "https://app.example.test";

export function testEnv(overrides: Partial<Env> = {}): Env {
  return {
    ROUTES: [
      { prefix: "/webhooks/example/", domain: "example", origin: EXAMPLE_URL },
      { prefix: "/workspace", domain: "workspace", origin: `${WORKSPACE_URL}/` },
      { prefix: "/workspace/email-check", domain: "workspace", origin: WORKSPACE_URL, rateLimit: true },
      { prefix: "/billing", domain: "billing", origin: BILLING_URL },
      { prefix: "/billing/admin/", domain: "billing", origin: BILLING_URL },
      { prefix: "/billing/webhooks/paddle", domain: "billing", origin: BILLING_URL },
    ],
    CORS_ALLOWED_ORIGINS: `${APP_ORIGIN}, http://localhost:3000/`,
    AWS_ACCESS_KEY_ID: FAKE_CREDENTIALS.accessKeyId,
    AWS_SECRET_ACCESS_KEY: FAKE_CREDENTIALS.secretAccessKey,
    ...overrides,
  };
}

export interface Captured {
  request: Request;
  body: Uint8Array;
}

/** Deps whose fetch records the upstream request and answers with `respond`. */
export function recordingDeps(
  respond: (r: Request) => Response = () => new Response("ok"),
  now = new Date("2026-12-27T10:11:12.345Z"),
): Deps & { calls: Captured[] } {
  const calls: Captured[] = [];
  return {
    calls,
    now: () => now,
    async fetch(request) {
      const body = new Uint8Array(await request.clone().arrayBuffer());
      calls.push({ request, body });
      return respond(request);
    },
  };
}

const enc = new TextEncoder();

export function hex(buf: ArrayBuffer): string {
  return [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export async function sha256(data: string | Uint8Array): Promise<string> {
  return hex(await crypto.subtle.digest("SHA-256", typeof data === "string" ? enc.encode(data) : data));
}

async function hmacRaw(key: string | ArrayBuffer, data: string | Uint8Array): Promise<ArrayBuffer> {
  const k = await crypto.subtle.importKey(
    "raw",
    typeof key === "string" ? enc.encode(key) : key,
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  return crypto.subtle.sign("HMAC", k, typeof data === "string" ? enc.encode(data) : data);
}

/** `X-Hub-Signature-256` style HMAC header value for a body (common webhook scheme). */
export async function hubSignature(appSecret: string, body: Uint8Array): Promise<string> {
  return `sha256=${hex(await hmacRaw(appSecret, body))}`;
}

/** Paddle's `Paddle-Signature` value: `ts=<ts>;h1=<HMAC-SHA256(secret, "<ts>:<body>")>`. */
export async function paddleSignature(secret: string, ts: number, body: Uint8Array): Promise<string> {
  const signed = new Uint8Array([...enc.encode(`${ts}:`), ...body]);
  return `ts=${ts};h1=${hex(await hmacRaw(secret, signed))}`;
}

/** SigV4 signature of a hand-written canonical request (AWS docs algorithm). */
export async function sigV4Signature(args: {
  canonicalRequest: string;
  amzDate: string;
  region: string;
  service: string;
  secretAccessKey: string;
}): Promise<string> {
  const day = args.amzDate.slice(0, 8);
  const scope = `${day}/${args.region}/${args.service}/aws4_request`;
  const stringToSign = ["AWS4-HMAC-SHA256", args.amzDate, scope, await sha256(args.canonicalRequest)].join(
    "\n",
  );
  const kDate = await hmacRaw(`AWS4${args.secretAccessKey}`, day);
  const kRegion = await hmacRaw(kDate, args.region);
  const kService = await hmacRaw(kRegion, args.service);
  const kSigning = await hmacRaw(kService, "aws4_request");
  return hex(await hmacRaw(kSigning, stringToSign));
}
