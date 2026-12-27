#!/usr/bin/env node
// Writes catalog.json (the Plan catalog for the backend) from src/catalog.ts.
// Usage: pnpm --filter @saas-template/plans export:catalog
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { catalogJson } from "../src/catalog-json.ts";

const file = join(import.meta.dirname, "..", "catalog.json");
writeFileSync(file, catalogJson());
console.log(`wrote ${file}`);
