#!/usr/bin/env node
// Fails when a CSS file uses physical-direction properties.
// Usage: node check-logical-css.mjs <dir> [<dir> ...]
// Logical replacements: margin-inline-start/end, padding-inline-start/end,
// inset-inline-start/end, border-inline-start/end, text-align: start/end.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const PHYSICAL = [
  /\b(margin|padding|border|scroll-margin|scroll-padding)-(left|right)\b/,
  /(^|[\s;{])(left|right)\s*:/,
  /\btext-align\s*:\s*(left|right)\b/,
  /\bfloat\s*:\s*(left|right)\b/,
  /\bborder-(top|bottom)-(left|right)-radius\b/,
];
const SKIP = new Set(["node_modules", ".next", "out", "dist"]);

function* cssFiles(dir) {
  for (const name of readdirSync(dir)) {
    if (SKIP.has(name)) continue;
    const path = join(dir, name);
    if (statSync(path).isDirectory()) yield* cssFiles(path);
    else if (name.endsWith(".css")) yield path;
  }
}

let failures = 0;
for (const dir of process.argv.slice(2)) {
  for (const file of cssFiles(dir)) {
    readFileSync(file, "utf8")
      .split("\n")
      .forEach((line, i) => {
        if (PHYSICAL.some((re) => re.test(line))) {
          failures++;
          console.error(`${file}:${i + 1}: physical CSS property, use a logical one: ${line.trim()}`);
        }
      });
  }
}
if (failures > 0) process.exit(1);
console.log("logical CSS check passed");
