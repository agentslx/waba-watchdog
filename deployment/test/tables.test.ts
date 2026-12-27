// IN-02: each Lambda's DynamoDB grant (`tables` in src/domains.ts) must
// name exactly the entity tables its crate can reach: the `Entity::TABLE`
// names in the feature crate, in the feature crates it depends on (read
// models) and in the infra modules it depends on. A new entity without a
// grant would fail in AWS with AccessDenied; this fails first.

import * as fs from "node:fs";
import * as path from "node:path";

import { describe, expect, it } from "vitest";

import { domains } from "../src/domains.js";

const BACKEND = path.resolve(__dirname, "../../backend");

function rustFiles(dir: string): string[] {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) return rustFiles(p);
    return e.name.endsWith(".rs") ? [p] : [];
  });
}

/** `const TABLE: &'static str = "<name>";` in the crate's `src/` (doc comments excluded). */
function entityTables(crateDir: string): string[] {
  return rustFiles(path.join(crateDir, "src")).flatMap((f) =>
    [...fs.readFileSync(f, "utf8").matchAll(/^\s*const TABLE: &'static str = "([a-z0-9_]+)";/gm)].map((m) => m[1]),
  );
}

/** Crate names in the `[dependencies]` table only (not dev-dependencies). */
function dependencies(crateDir: string): string[] {
  const toml = fs.readFileSync(path.join(crateDir, "Cargo.toml"), "utf8");
  const section = /^\[dependencies\]\n([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(toml)?.[1] ?? "";
  return [...section.matchAll(/^([a-z0-9-]+)\s*(?:\.|=)/gm)].map((m) => m[1]);
}

function reachableTables(feature: string): Set<string> {
  const dir = path.join(BACKEND, "features", feature);
  const out = new Set(entityTables(dir));
  for (const dep of dependencies(dir)) {
    const featureDir = path.join(BACKEND, "features", dep);
    const moduleDir = path.join(BACKEND, "shared/modules", dep.replace(/^infra-/, ""));
    const depDir = fs.existsSync(featureDir) ? featureDir : dep.startsWith("infra-") ? moduleDir : undefined;
    if (depDir) for (const t of entityTables(depDir)) out.add(t);
  }
  return out;
}

describe("DynamoDB grants per Lambda", () => {
  it.each(domains.map((d) => [d.name, d] as const))(
    "%s is granted exactly the entity tables its crate reaches",
    (name, d) => {
      const reachable = [...reachableTables(name)].sort();
      expect(reachable.length).toBeGreaterThan(0);
      expect(Object.keys(d.tables ?? {}).sort()).toEqual(reachable);
    },
  );

  it("never lets ingest (public, untrusted webhooks) touch auth or billing rows", () => {
    const ingest = domains.find((d) => d.name === "ingest")!;
    for (const t of Object.keys(ingest.tables ?? {})) expect(t).not.toMatch(/^(auth_|billing_)/);
  });
});
