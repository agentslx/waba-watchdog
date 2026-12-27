// Route table: path prefix -> domain Lambda Function URL. Built by Pulumi
// from the domain list (deployment/src/domains.ts, `routes`); locally from
// `vars.ROUTES` in wrangler.jsonc.

export interface RouteSpec {
  /** Path prefix, e.g. `/workspace` or `/webhooks/example/`. Matches on a segment boundary. */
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

/** Unreserved characters (RFC 3986): decoding them never changes meaning. */
const UNRESERVED = /^[A-Za-z0-9\-._~]$/;

/**
 * The one path the Worker routes, checks (Access, rate limit) and forwards.
 * Built once, so a trick that a later layer (Function URL, Lambda router)
 * would undo cannot pick a weaker route:
 * - `.`/`..`/`%2e` segments and `\` are already resolved by the URL parser;
 * - percent-encoded unreserved characters are decoded (`%61dmin` = `admin`);
 * - encoded `/`, `\`, `%` and control characters are refused;
 * - repeated slashes are merged (`//admin` = `/admin`);
 * - a segment that ends in `.` (`admin.`) is refused.
 * null = refused: answer 400, forward nothing.
 */
export function canonicalPath(pathname: string): string | null {
  let bad = false;
  const decoded = pathname.replace(/%([0-9A-Fa-f]{2})/g, (escape, hex: string) => {
    const code = Number.parseInt(hex, 16);
    const ch = String.fromCharCode(code);
    if (UNRESERVED.test(ch)) return ch;
    if (code < 0x20 || code === 0x7f || ch === "/" || ch === "\\" || ch === "%") bad = true;
    return escape.toUpperCase();
  });
  if (bad || /%(?![0-9A-F]{2})/.test(decoded) || decoded.includes("\\")) return null;
  const path = decoded.replace(/\/{2,}/g, "/");
  if (!path.startsWith("/")) return null;
  if (path.split("/").some((segment) => segment.endsWith("."))) return null;
  return path;
}

/**
 * Route for a canonical path. A case variant that would pick another route
 * than its lowercase form (`/billing/ADMIN/x` vs `/billing/admin/`) gets
 * none, so a case-folding layer behind the edge cannot reach a route that
 * skipped its checks here.
 */
export function routeFor(routes: readonly RouteSpec[], path: string): RouteSpec | undefined {
  const route = matchRoute(routes, path);
  return matchRoute(routes, path.toLowerCase()) === route ? route : undefined;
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
