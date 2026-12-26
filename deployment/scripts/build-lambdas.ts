// Builds every domain in src/domains.ts as an arm64 Lambda and writes
// `<artifacts>/<domain>/bootstrap.zip` (src/artifacts.ts), which the Pulumi
// program uploads.
//
//   pnpm build:lambdas [domain ...]
//
// Env:
// - CARGO_LAMBDA_FLAGS: extra flags, e.g. `--compiler cross` (Docker) when
//   zig is not installed. Default: cargo-lambda's zig cross-compiler.
// - LAMBDA_ARTIFACTS_DIR: output dir (default deployment/dist).

import { spawnSync } from "node:child_process";
import * as fs from "node:fs";

import { artifactPath, artifactsDir, BACKEND_DIR } from "../src/artifacts.js";
import { domains } from "../src/domains.js";

const wanted = process.argv.slice(2);
const unknown = wanted.filter((w) => !domains.some((d) => d.name === w));
if (unknown.length > 0) {
  console.error(`unknown domain(s): ${unknown.join(", ")}`);
  process.exit(2);
}
const selected = domains.filter((d) => wanted.length === 0 || wanted.includes(d.name));
const extra = (process.env.CARGO_LAMBDA_FLAGS ?? "").split(/\s+/).filter(Boolean);
const outDir = artifactsDir();

for (const d of selected) {
  // `--bin <domain>`: only the Lambda binary, not dev tools in the same crate.
  const args = [
    "lambda", "build", "--release", "--arm64",
    "-p", d.name, "--bin", d.name,
    "--output-format", "zip", "--lambda-dir", outDir,
    ...extra,
  ];
  console.log(`$ cargo ${args.join(" ")}`);
  const r = spawnSync("cargo", args, { cwd: BACKEND_DIR, stdio: "inherit" });
  if (r.status !== 0) {
    console.error(
      `build of ${d.name} failed. Needs cargo-lambda plus zig (\`brew install zig\`), ` +
        "or CARGO_LAMBDA_FLAGS='--compiler cross' with Docker running.",
    );
    process.exit(r.status ?? 1);
  }
  const zip = artifactPath(d.name, outDir);
  if (!fs.existsSync(zip)) {
    console.error(`expected ${zip} after the build`);
    process.exit(1);
  }
  console.log(`-> ${zip}`);
}
