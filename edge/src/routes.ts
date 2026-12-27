// Route table: path prefix -> domain Lambda Function URL. Built by Pulumi
// from the domain list (deployment/src/domains.ts, `routes`); locally from
// `vars.ROUTES` in wrangler.jsonc.

export interface RouteSpec {
  /** Path prefix, e.g. `/workspace` or `/webhooks/meta/`. Matches on a segment boundary. */
  prefix: string;
  /** Domain name (= Lambda), for logs. */
  domain: string;
  /** Function URL (or local server) origin, e.g. `https://<id>.lambda-url.us-east-1.on.aws`. */
  origin: string;
  /** Per-IP rate limit (auth-like routes). */
  rateLimit?: boolean;
  /** Behind Cloudflare Access: the Worker verifies the Access JWT (access.ts). */
  access?: boolean;
}

/**
 * Longest matching prefix wins. `/workspace` matches `/workspace` and
 * `/workspace/me`, not `/workspaces`. A prefix ending in `/` matches
 * anything below it.
 */
export function matchRoute(routes: readonly RouteSpec[], pathname: string): RouteSpec | undefined {
  let best: RouteSpec | undefined;
  for (const r of routes) {
    const p = r.prefix;
    const hit = p.endsWith("/")
      ? pathname.startsWith(p)
      : pathname === p || pathname.startsWith(`${p}/`);
    if (hit && (!best || p.length > best.prefix.length)) best = r;
  }
  return best;
}

/** Throws on a malformed table so a bad deploy fails on the first request, loudly. */
export function validateRoutes(value: unknown): RouteSpec[] {
  if (!Array.isArray(value)) throw new Error("ROUTES must be a JSON array");
  return value.map((r, i) => {
    if (
      typeof r !== "object" ||
      r === null ||
      typeof r.prefix !== "string" ||
      !r.prefix.startsWith("/") ||
      typeof r.domain !== "string" ||
      typeof r.origin !== "string"
    ) {
      throw new Error(`ROUTES[${i}] needs prefix (starting with /), domain, origin`);
    }
    const origin = new URL(r.origin);
    if (origin.pathname !== "/" || origin.search) {
      throw new Error(`ROUTES[${i}].origin must have no path: ${r.origin}`);
    }
    return {
      prefix: r.prefix,
      domain: r.domain,
      origin: origin.origin,
      rateLimit: r.rateLimit === true,
      access: r.access === true,
    };
  });
}
