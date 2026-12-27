// Post-deploy smoke test: sends each domain's `smoke` request
// (src/domains.ts) to its Function URL, signed SigV4 with the deployer's
// AWS credentials, and checks the status the Lambda returns.
//
//   pnpm smoke [--stack dev]
//
// A 403 `Forbidden` from AWS means the signature or IAM failed (the request
// never reached the Lambda); any other wrong status is the Lambda's answer.

import { spawnSync } from "node:child_process";

import { Sha256 } from "@aws-crypto/sha256-js";
import { fromNodeProviderChain } from "@aws-sdk/credential-providers";
import { HttpRequest } from "@smithy/protocol-http";
import { SignatureV4 } from "@smithy/signature-v4";

import { domains } from "../src/domains.js";

const stackFlag = process.argv.indexOf("--stack");
const stack = stackFlag >= 0 ? process.argv[stackFlag + 1] : undefined;

function stackOutputs(): { functionUrls: Record<string, string> } {
  const args = ["stack", "output", "--json", ...(stack ? ["--stack", stack] : [])];
  const r = spawnSync("pulumi", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  if (r.status !== 0) throw new Error(`pulumi ${args.join(" ")} failed`);
  return JSON.parse(r.stdout);
}

/** `https://<id>.lambda-url.<region>.on.aws/` -> region. */
function regionOf(url: URL): string {
  const m = /\.lambda-url\.([a-z0-9-]+)\.on\.aws$/.exec(url.hostname);
  if (!m) throw new Error(`not a Function URL: ${url}`);
  return m[1];
}

async function main(): Promise<void> {
  const { functionUrls } = stackOutputs();
  const credentials = fromNodeProviderChain();
  let failed = 0;
  for (const d of domains) {
    const base = functionUrls[d.name];
    if (!base) {
      console.log(`FAIL ${d.name}: no Function URL in stack outputs (not deployed?)`);
      failed++;
      continue;
    }
    const url = new URL(d.smoke.path, base);
    const body = d.smoke.body === undefined ? undefined : JSON.stringify(d.smoke.body);
    const signer = new SignatureV4({
      service: "lambda",
      region: regionOf(url),
      credentials,
      sha256: Sha256,
    });
    const query: Record<string, string> = {};
    url.searchParams.forEach((v, k) => (query[k] = v));
    const signed = await signer.sign(
      new HttpRequest({
        method: d.smoke.method,
        protocol: url.protocol,
        hostname: url.hostname,
        path: url.pathname,
        query,
        headers: {
          host: url.hostname,
          ...(body ? { "content-type": "application/json" } : {}),
        },
        body,
      }),
    );
    // fetch sets `host` itself (same value that was signed).
    const { host: _host, ...headers } = signed.headers;
    const res = await fetch(url, { method: d.smoke.method, headers, body });
    const ok = res.status === d.smoke.expectStatus;
    const hint = res.status === 403 && !ok ? " (IAM/SigV4 rejected before the Lambda)" : "";
    console.log(
      `${ok ? "ok  " : "FAIL"} ${d.name}: ${d.smoke.method} ${d.smoke.path} -> ${res.status}` +
        ` (want ${d.smoke.expectStatus})${hint}`,
    );
    if (!ok) failed++;
  }
  if (failed > 0) {
    console.error(`${failed} smoke check(s) failed`);
    process.exit(1);
  }
}

main().catch((e) => {
  console.error(e instanceof Error ? e.message : e);
  process.exit(1);
});
