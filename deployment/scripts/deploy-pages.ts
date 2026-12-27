// Uploads the three frontends to their Cloudflare Pages projects (direct
// upload; Pulumi only creates the projects, src/pages.ts).
//
//   pnpm deploy:pages [--stack dev] [--only app,admin]
//
// Per site: reads `pages.sites.<site>` from the stack outputs (project,
// output dir, public build env), builds it with exactly that env (inherited
// NEXT_PUBLIC_* / VITE_* / PUBLIC_* vars from the shell are dropped, so a
// local dev setting such as AUTH_MODE=dev never reaches a deployed build),
// then `wrangler pages deploy <dir> --branch main`.
//
// Needs: `make fe-install edge-install` (wrangler comes from edge/), and
// CLOUDFLARE_API_TOKEN with "Cloudflare Pages: Edit".

import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";

import { DEPLOYMENT_DIR } from "../src/artifacts.js";

const REPO = path.resolve(DEPLOYMENT_DIR, "..");

interface SiteOutput {
  project: string;
  url: string;
  package: string;
  outputDir: string;
  env: Record<string, string>;
}
interface PagesOutput {
  accountId: string;
  branch: string;
  sites: Record<string, SiteOutput>;
}

const arg = (name: string) => {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : undefined;
};
const stack = arg("--stack");
const only = arg("--only")?.split(",");

const PUBLIC_ENV = /^(NEXT_PUBLIC_|VITE_|PUBLIC_)/;

function run(cmd: string, args: string[], cwd: string, env: NodeJS.ProcessEnv): void {
  console.log(`$ ${cmd} ${args.join(" ")}  (in ${path.relative(REPO, cwd) || "."})`);
  const r = spawnSync(cmd, args, { cwd, env, stdio: "inherit" });
  if (r.status !== 0) throw new Error(`${cmd} ${args[0]} failed (exit ${r.status})`);
}

function pagesOutput(): PagesOutput | undefined {
  const args = ["stack", "output", "pages", "--json", ...(stack ? ["--stack", stack] : [])];
  const r = spawnSync("pulumi", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  if (r.status !== 0) throw new Error(`pulumi ${args.join(" ")} failed`);
  const out = r.stdout.trim();
  return out && out !== "null" ? (JSON.parse(out) as PagesOutput) : undefined;
}

function main(): void {
  const pages = pagesOutput();
  if (!pages) {
    console.log("no `pages` stack output (cloudflareAccountId not set): nothing to upload");
    return;
  }
  if (!process.env.CLOUDFLARE_API_TOKEN) throw new Error("CLOUDFLARE_API_TOKEN is not set");
  const wrangler = path.join(REPO, "edge", "node_modules", ".bin", "wrangler");
  if (!fs.existsSync(wrangler)) throw new Error("wrangler missing: run `make edge-install`");

  const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !PUBLIC_ENV.test(k)));
  for (const [site, s] of Object.entries(pages.sites)) {
    if (only && !only.includes(site)) continue;
    console.log(`\n== ${site} -> ${s.project} (${s.url})`);
    run("pnpm", ["--filter", s.package, "build"], path.join(REPO, "frontend"), { ...baseEnv, ...s.env });
    const dir = path.join(REPO, s.outputDir);
    if (!fs.existsSync(path.join(dir, "index.html"))) throw new Error(`${dir}/index.html missing after build`);
    run(
      wrangler,
      ["pages", "deploy", dir, "--project-name", s.project, "--branch", pages.branch, "--commit-dirty=true"],
      REPO,
      { ...baseEnv, CLOUDFLARE_ACCOUNT_ID: pages.accountId },
    );
  }
}

main();
