// Cloudflare Access in front of the admin API paths (routes with `access`).
// Access itself sits in front of the Worker on those paths (Pulumi:
// deployment/src/pages.ts); the Worker still checks the signed
// `Cf-Access-Jwt-Assertion` so a request that did not pass Access (wrong app
// paths, workers.dev without Access, a direct call) never reaches the Lambda:
// RS256 signature against the team's JWKS
// (`https://<team>.cloudflareaccess.com/cdn-cgi/access/certs`), `aud` = the
// application's audience tag, `iss` = the team domain, `exp`/`nbf`.
// The Lambdas' own role check (`AdminUser`) stays.

export interface AccessEnv {
  /** `<team>.cloudflareaccess.com` (with or without `https://`). */
  ACCESS_TEAM_DOMAIN?: string;
  /** Audience (AUD) tag of the Access application for the admin API. */
  ACCESS_AUD?: string;
  /** `"true"`: skip the check (local dev, tests). Never set by Pulumi. */
  ACCESS_DISABLED?: string;
}

export const ACCESS_JWT_HEADER = "Cf-Access-Jwt-Assertion";
/** Edge-handled path: after the Access login, back to the admin portal. */
export const ACCESS_RETURN_PATH = "/admin/access-return";

/** JWKS cache per team (keys rotate every 6 weeks, old ones overlap 7 days). */
const JWKS_TTL_MS = 60 * 60 * 1000;
const CLOCK_SKEW_SECS = 60;
/** At most one forced JWKS refetch (unknown `kid`) per team in this window. */
const FORCED_REFETCH_MIN_MS = 60 * 1000;

type Jwks = { keys: (JsonWebKey & { kid?: string })[] };
const jwksCache = new Map<string, { at: number; keys: Map<string, CryptoKey> }>();
const lastForcedFetch = new Map<string, number>();

/** For tests: forget cached keys. */
export function clearJwksCache(): void {
  jwksCache.clear();
  lastForcedFetch.clear();
}

export type AccessResult = { ok: true } | { ok: false; status: number; code: string };

function teamOrigin(domain: string): string {
  const host = domain.trim().replace(/^https?:\/\//, "").replace(/\/+$/, "");
  return `https://${host}`;
}

function b64urlBytes(s: string): Uint8Array {
  const b64 = s.replace(/-/g, "+").replace(/_/g, "/").padEnd(Math.ceil(s.length / 4) * 4, "=");
  return Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
}

function b64urlJson(s: string): Record<string, unknown> | null {
  try {
    const value: unknown = JSON.parse(new TextDecoder().decode(b64urlBytes(s)));
    return typeof value === "object" && value !== null ? (value as Record<string, unknown>) : null;
  } catch {
    return null;
  }
}

async function loadKeys(
  team: string,
  fetcher: (r: Request) => Promise<Response>,
  nowMs: number,
  force: boolean,
): Promise<Map<string, CryptoKey>> {
  const cached = jwksCache.get(team);
  if (cached && !force && nowMs - cached.at < JWKS_TTL_MS) return cached.keys;
  const res = await fetcher(new Request(`${team}/cdn-cgi/access/certs`));
  if (!res.ok) throw new Error(`JWKS ${res.status}`);
  const jwks = (await res.json()) as Jwks;
  const keys = new Map<string, CryptoKey>();
  for (const jwk of jwks.keys ?? []) {
    if (jwk.kty !== "RSA" || !jwk.kid) continue;
    const { kid, ...material } = jwk;
    keys.set(
      kid,
      await crypto.subtle.importKey("jwk", material, { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, [
        "verify",
      ]),
    );
  }
  jwksCache.set(team, { at: nowMs, keys });
  return keys;
}

/** Checks the Access JWT of `request`; never throws. */
export async function verifyAccess(
  request: Request,
  env: AccessEnv,
  deps: { fetch: (r: Request) => Promise<Response>; now: () => Date },
): Promise<AccessResult> {
  if (env.ACCESS_DISABLED === "true") return { ok: true };
  if (!env.ACCESS_TEAM_DOMAIN || !env.ACCESS_AUD) {
    console.error("edge: ACCESS_TEAM_DOMAIN / ACCESS_AUD not set");
    return { ok: false, status: 500, code: "edge_misconfigured" };
  }
  const denied: AccessResult = { ok: false, status: 401, code: "access_required" };
  const token = request.headers.get(ACCESS_JWT_HEADER);
  const parts = token?.split(".");
  if (!parts || parts.length !== 3) return denied;
  const [h, p, s] = parts as [string, string, string];
  const header = b64urlJson(h);
  const claims = b64urlJson(p);
  if (!header || !claims || header.alg !== "RS256" || typeof header.kid !== "string") return denied;

  const team = teamOrigin(env.ACCESS_TEAM_DOMAIN);
  const now = deps.now();
  let key: CryptoKey | undefined;
  try {
    key = (await loadKeys(team, deps.fetch, now.getTime(), false)).get(header.kid);
    // Unknown kid: keys may have rotated since the cache was filled. Refetch
    // at most once a minute, so random `kid`s cannot make a JWKS call each.
    const last = lastForcedFetch.get(team);
    if (!key && (last === undefined || now.getTime() - last >= FORCED_REFETCH_MIN_MS)) {
      lastForcedFetch.set(team, now.getTime());
      key = (await loadKeys(team, deps.fetch, now.getTime(), true)).get(header.kid);
    }
  } catch (e) {
    console.error(`edge: Access JWKS unavailable: ${e instanceof Error ? e.message : "error"}`);
    return { ok: false, status: 503, code: "access_unavailable" };
  }
  if (!key) return denied;

  let valid = false;
  try {
    valid = await crypto.subtle.verify(
      "RSASSA-PKCS1-v1_5",
      key,
      b64urlBytes(s),
      new TextEncoder().encode(`${h}.${p}`),
    );
  } catch {
    valid = false;
  }
  if (!valid) return denied;

  const secs = Math.floor(now.getTime() / 1000);
  const aud = Array.isArray(claims.aud) ? claims.aud : [claims.aud];
  if (!aud.includes(env.ACCESS_AUD)) return denied;
  if (claims.iss !== team) return denied;
  if (typeof claims.exp !== "number" || claims.exp + CLOCK_SKEW_SECS <= secs) return denied;
  if (typeof claims.nbf === "number" && claims.nbf - CLOCK_SKEW_SECS > secs) return denied;
  return { ok: true };
}

/**
 * `GET /admin/access-return?to=<admin portal URL>`: the admin portal sends the
 * browser here (top-level) when its API calls are blocked for lack of an Access
 * session on the API host; Access logs the user in, then this sends them back.
 * Only to an allowed (CORS) origin, never an open redirect.
 */
export function accessReturn(url: URL, allowed: Set<string>): Response {
  const to = url.searchParams.get("to") ?? "";
  let target: URL | null = null;
  try {
    target = new URL(to);
  } catch {
    target = null;
  }
  if (!target || !allowed.has(target.origin)) {
    return new Response(JSON.stringify({ code: "invalid_return_url" }), {
      status: 400,
      headers: { "Content-Type": "application/json" },
    });
  }
  return new Response(null, { status: 302, headers: { Location: target.toString(), "Cache-Control": "no-store" } });
}
