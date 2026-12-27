#!/usr/bin/env node
// CI check: every locale catalog has exactly the en keys, no empty values,
// the same ICU arguments, and keeps never-translated glossary terms.
// Usage: node scripts/check-catalogs.ts   (checks every folder under messages/)
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { type Catalog, checkCatalogs } from "../src/catalog-check.ts";
import { NEVER_TRANSLATED_TERMS } from "../src/glossary.ts";
import { ADMIN_LOCALES, APP_LOCALES } from "../src/locales.ts";

// Expected locales per catalog set.
const SETS: Record<string, readonly string[]> = {
  app: APP_LOCALES,
  // Public landing site: same launch locales as the app.
  landing: APP_LOCALES,
  // Landing legal documents (ticket 14), kept apart from the landing copy.
  legal: APP_LOCALES,
  // Admin portal (operators): en + vi only.
  admin: ADMIN_LOCALES,
};

const messagesDir = join(import.meta.dirname, "..", "messages");
const read = (path: string) => JSON.parse(readFileSync(path, "utf8")) as Catalog;

let failed = false;
for (const [set, locales] of Object.entries(SETS)) {
  const dir = join(messagesDir, set);
  const present = readdirSync(dir).filter((f) => f.endsWith(".json")).map((f) => f.slice(0, -5));
  for (const locale of locales) {
    if (!existsSync(join(dir, `${locale}.json`))) {
      console.error(`[${set}] missing catalog file ${locale}.json`);
      failed = true;
    }
  }
  for (const locale of present) {
    if (!locales.includes(locale)) {
      console.error(`[${set}] unexpected catalog file ${locale}.json (add the locale to the list first)`);
      failed = true;
    }
  }
  const base = read(join(dir, "en.json"));
  const others = Object.fromEntries(
    locales.filter((l) => l !== "en" && present.includes(l)).map((l) => [l, read(join(dir, `${l}.json`))]),
  );
  const issues = checkCatalogs({ base, locales: others, glossary: NEVER_TRANSLATED_TERMS });
  for (const issue of issues) {
    console.error(`[${set}] ${issue.locale}: ${issue.problem} ${issue.key}${issue.detail ? ` (${issue.detail})` : ""}`);
  }
  if (issues.length > 0) failed = true;
}

if (failed) process.exit(1);
console.log(`i18n catalogs OK: ${Object.keys(SETS).join(", ")}`);
