// The edge Worker (edge/): its bundle (`pnpm build` there -> edge/dist/index.js)
// and the settings Pulumi takes from edge/wrangler.jsonc, so local dev and
// the deployed Worker share one compatibility date and rate limit.

import * as fs from "node:fs";
import * as path from "node:path";

import { DEPLOYMENT_DIR } from "./artifacts.js";

export const EDGE_DIR = path.resolve(DEPLOYMENT_DIR, "../edge");

/** `EDGE_BUNDLE` overrides the default `edge/dist/index.js`. */
export function edgeBundlePath(): string {
  return path.resolve(process.env.EDGE_BUNDLE ?? path.join(EDGE_DIR, "dist", "index.js"));
}

export interface WranglerConfig {
  compatibility_date: string;
  vars: { ROUTES: { prefix: string; domain: string; origin: string; rateLimit?: boolean; access?: boolean }[] };
  ratelimits: { name: string; namespace_id: string; simple: { limit: number; period: number } }[];
}

/** Reads edge/wrangler.jsonc. Only whole-line `//` comments are allowed there. */
export function readWranglerConfig(file = path.join(EDGE_DIR, "wrangler.jsonc")): WranglerConfig {
  const text = fs
    .readFileSync(file, "utf8")
    .split("\n")
    .filter((line) => !line.trim().startsWith("//"))
    .join("\n");
  return JSON.parse(text) as WranglerConfig;
}
