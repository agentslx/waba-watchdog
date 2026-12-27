// Compares every locale catalog against the en (base) catalog.
// Used by scripts/check-catalogs.ts in CI.

export type Catalog = { [key: string]: string | Catalog };

export type CatalogProblem = "missing" | "extra" | "empty" | "placeholders" | "glossary";

export interface CatalogIssue {
  locale: string;
  key: string;
  problem: CatalogProblem;
  detail?: string;
}

export interface CheckInput {
  base: Catalog;
  locales: Record<string, Catalog>;
  /** Never-translated terms: if en uses one (case-sensitive, whole word), the translation must too. */
  glossary?: readonly string[];
}

const escapeRegExp = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

function glossaryTermsIn(source: string, glossary: readonly string[]): string[] {
  return glossary.filter((term) => new RegExp(`(^|[^\\p{L}\\p{N}])${escapeRegExp(term)}($|[^\\p{L}\\p{N}])`, "u").test(source));
}

/** Flattens a nested catalog to dotted keys -> string values. */
function flatten(catalog: Catalog, prefix = "", out = new Map<string, string>()): Map<string, string> {
  for (const [key, value] of Object.entries(catalog)) {
    const path = prefix ? `${prefix}.${key}` : key;
    if (typeof value === "string") out.set(path, value);
    else flatten(value, path, out);
  }
  return out;
}

const PLURAL_TYPES = new Set(["plural", "select", "selectordinal"]);

/**
 * Names of ICU arguments in a message: "{n, plural, one {# {name}} other {...}}" -> {n, account}.
 * Branch text of plural/select is message text again; it is scanned, not taken as a name.
 */
function icuArguments(message: string): Set<string> {
  const names = new Set<string>();
  let i = 0;
  const skipSpace = () => {
    while (i < message.length && /\s/.test(message[i]!)) i++;
  };
  const readToken = () => {
    const start = i;
    while (i < message.length && /[^\s,{}]/.test(message[i]!)) i++;
    return message.slice(start, i);
  };
  // Reads message text until an unmatched "}" (consumed) or the end.
  const text = () => {
    while (i < message.length) {
      const c = message[i++];
      if (c === "}") return;
      if (c === "{") argument();
    }
  };
  // Called just after "{".
  const argument = () => {
    skipSpace();
    names.add(readToken());
    skipSpace();
    if (message[i] === "}") {
      i++;
      return;
    }
    i++; // ","
    skipSpace();
    const type = readToken();
    if (!PLURAL_TYPES.has(type)) {
      // {amount, number, ::currency/USD} — skip the style up to the matching "}".
      let depth = 1;
      while (i < message.length && depth > 0) {
        const c = message[i++];
        if (c === "{") depth++;
        else if (c === "}") depth--;
      }
      return;
    }
    // Selectors (optionally "offset:1") each followed by a {branch}, until "}".
    while (i < message.length) {
      skipSpace();
      if (message[i] === ",") i++;
      skipSpace();
      if (message[i] === "}") {
        i++;
        return;
      }
      if (message[i] === "{") {
        i++;
        text();
      } else {
        readToken();
      }
    }
  };
  text();
  return names;
}

const sameSet = (a: Set<string>, b: Set<string>) => a.size === b.size && [...a].every((x) => b.has(x));
const show = (s: Set<string>) => [...s].sort().map((x) => `{${x}}`).join(" ") || "none";

export function checkCatalogs({ base, locales, glossary = [] }: CheckInput): CatalogIssue[] {
  const baseKeys = flatten(base);
  const issues: CatalogIssue[] = [];
  for (const [locale, catalog] of Object.entries(locales)) {
    const keys = flatten(catalog);
    for (const [key, source] of baseKeys) {
      const value = keys.get(key);
      if (value === undefined) {
        issues.push({ locale, key, problem: "missing" });
        continue;
      }
      if (value.trim() === "") {
        issues.push({ locale, key, problem: "empty" });
        continue;
      }
      const expected = icuArguments(source);
      const found = icuArguments(value);
      if (!sameSet(expected, found)) {
        issues.push({
          locale,
          key,
          problem: "placeholders",
          detail: `expected ${show(expected)}, found ${show(found)}`,
        });
      }
      for (const term of glossaryTermsIn(source, glossary)) {
        if (!value.includes(term)) issues.push({ locale, key, problem: "glossary", detail: term });
      }
    }
    for (const key of keys.keys()) {
      if (!baseKeys.has(key)) issues.push({ locale, key, problem: "extra" });
    }
  }
  return issues;
}
