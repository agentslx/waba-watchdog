// Where the build step puts each domain's zipped `bootstrap` and where the
// Pulumi program reads it from. Shared by scripts/build-lambdas.ts and
// index.ts so the two never disagree.

import * as path from "node:path";

/** `deployment/` (this file is `deployment/src/artifacts.ts`). */
export const DEPLOYMENT_DIR = path.resolve(__dirname, "..");
export const BACKEND_DIR = path.resolve(DEPLOYMENT_DIR, "../backend");

/** `LAMBDA_ARTIFACTS_DIR` overrides the default `deployment/dist`. */
export function artifactsDir(): string {
  return path.resolve(process.env.LAMBDA_ARTIFACTS_DIR ?? path.join(DEPLOYMENT_DIR, "dist"));
}

/** `cargo lambda build --lambda-dir <dir> --output-format zip` writes `<dir>/<bin>/bootstrap.zip`. */
export function artifactPath(domain: string, dir = artifactsDir()): string {
  return path.join(dir, domain, "bootstrap.zip");
}
