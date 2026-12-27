// SigV4 (service `lambda`) for Lambda Function URLs with `AWS_IAM` auth
// (ADR-0004), via aws4fetch.
//
// Only `host`, `x-amz-date` and `x-amz-content-sha256` are signed. The
// forwarded client headers are added after signing: SigV4 checks only the
// signed headers, and Cloudflare may rewrite some headers on the way out
// (e.g. `accept-encoding`), which would break a signature over them. The
// payload hash still binds the exact body bytes.

import { AwsV4Signer } from "aws4fetch";

export interface AwsCredentials {
  accessKeyId: string;
  secretAccessKey: string;
}

const FUNCTION_URL_HOST = /^[a-z0-9]{1,63}\.lambda-url\.([a-z0-9-]{1,63})\.on\.aws$/;

/** Region of a Function URL host, or undefined when the host is not one (local server). */
export function functionUrlRegion(url: URL): string | undefined {
  return FUNCTION_URL_HOST.exec(url.hostname)?.[1];
}

/** `2026-12-27T10:11:12.345Z` -> `20261227T101112Z`. */
export function amzDate(now: Date): string {
  return now.toISOString().replace(/[:-]|\.\d{3}/g, "");
}

export async function sha256Hex(data: ArrayBuffer | Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", data);
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * Headers to add to the upstream request: `Authorization`, `X-Amz-Date`,
 * `X-Amz-Content-Sha256`. The request goes to `url` with exactly `body`.
 */
export async function signFunctionUrlRequest(args: {
  method: string;
  url: URL;
  body: ArrayBuffer | null;
  region: string;
  credentials: AwsCredentials;
  now: Date;
}): Promise<Headers> {
  const payloadHash = await sha256Hex(args.body ?? new ArrayBuffer(0));
  const signer = new AwsV4Signer({
    method: args.method,
    url: args.url.toString(),
    headers: { "X-Amz-Content-Sha256": payloadHash },
    body: args.body,
    accessKeyId: args.credentials.accessKeyId,
    secretAccessKey: args.credentials.secretAccessKey,
    service: "lambda",
    region: args.region,
    datetime: amzDate(args.now),
  });
  const signed = await signer.sign();
  return signed.headers;
}
