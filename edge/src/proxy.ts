// The edge proxy: route by path prefix, answer CORS preflights, verify the
// Cloudflare Access JWT on admin routes, rate limit auth-like routes per IP, forward the request with the raw body
// byte-for-byte, sign it SigV4 for Function URLs, and pass the response back.

import { ACCESS_RETURN_PATH, accessReturn, verifyAccess, type AccessEnv } from "./access.js";
import { applyCors, isPreflight, parseOrigins, preflight } from "./cors.js";
import { canonicalPath, routeFor, validateRoutes, type RouteSpec } from "./routes.js";
import { functionUrlRegion, signFunctionUrlRequest } from "./sign.js";

export interface Env extends AccessEnv {
  /** Route table (JSON binding). */
  ROUTES: unknown;
  /** Comma separated app/admin origins allowed by CORS. */
  CORS_ALLOWED_ORIGINS?: string;
  /** IAM user allowed only to invoke the Function URLs (Worker secrets). */
  AWS_ACCESS_KEY_ID?: string;
  AWS_SECRET_ACCESS_KEY?: string;
  /** Workers Rate Limiting binding, used on routes with `rateLimit`. */
  AUTH_RATE_LIMITER?: RateLimit;
}

export interface Deps {
  fetch: (request: Request) => Promise<Response>;
  now: () => Date;
}

/**
 * The client's `Authorization` (Bearer token) moves here, because SigV4
 * needs `Authorization`. The backend reads it first when present.
 */
export const CLIENT_AUTHORIZATION = "x-client-authorization";

/**
 * The client IP for the Lambdas' rate limits: `CF-Connecting-IP`, set only
 * by the edge (a client-sent value is dropped). The Lambdas read only this
 * header, never `X-Forwarded-For`, whose first entry depends on what the
 * Function URL front end does with it.
 */
export const CLIENT_IP = "x-edge-client-ip";

/** Lambda Function URL request payload limit (6 MB). */
const MAX_BODY_BYTES = 6 * 1024 * 1024;

/** RFC 9110 hop-by-hop headers; never forwarded either way. */
const HOP_BY_HOP = new Set([
  "connection",
  "keep-alive",
  "proxy-authenticate",
  "proxy-authorization",
  "proxy-connection",
  "te",
  "trailer",
  "transfer-encoding",
  "upgrade",
]);

/** Request headers the client must not set: the edge owns them. */
const DROP_REQUEST = new Set([
  "host",
  "content-length",
  "authorization",
  CLIENT_AUTHORIZATION,
  CLIENT_IP,
  "x-forwarded-for",
  "x-forwarded-host",
  "x-forwarded-proto",
  "x-real-ip",
  "forwarded",
]);

export async function handle(request: Request, env: Env, deps: Deps): Promise<Response> {
  const routes = validateRoutes(env.ROUTES);
  const allowed = parseOrigins(env.CORS_ALLOWED_ORIGINS);
  const origin = request.headers.get("Origin");
  const url = new URL(request.url);

  const reply = (status: number, code: string, extra?: Record<string, string>) => {
    const headers = new Headers({ "Content-Type": "application/json", ...extra });
    applyCors(headers, origin, allowed);
    return new Response(JSON.stringify({ code }), { status, headers });
  };

  // One canonical path for routing, Access, rate limit and upstream (IN-01).
  const path = canonicalPath(url.pathname);
  if (path === null) return reply(400, "bad_path");
  const route = routeFor(routes, path);

  if (!route) return reply(404, "not_found");
  if (isPreflight(request)) return preflight(request, allowed);

  // Admin API: Cloudflare Access JWT first (preflights carry no cookies).
  if (route.access) {
    const access = await verifyAccess(request, env, deps);
    if (!access.ok) return reply(access.status, access.code);
    if (path === ACCESS_RETURN_PATH && request.method === "GET") return accessReturn(url, allowed);
  }

  const clientIp = request.headers.get("CF-Connecting-IP") ?? "unknown";
  if (route.rateLimit && env.AUTH_RATE_LIMITER) {
    const { success } = await env.AUTH_RATE_LIMITER.limit({ key: `${route.prefix}|${clientIp}` });
    if (!success) return reply(429, "rate_limited", { "Retry-After": "60" });
  }

  const hasBody = request.method !== "GET" && request.method !== "HEAD";
  // Refuse a declared oversize body before reading it; chunked bodies are checked after.
  const declared = Number(request.headers.get("Content-Length") ?? "0");
  if (hasBody && declared > MAX_BODY_BYTES) return reply(413, "payload_too_large");
  const body = hasBody ? await request.arrayBuffer() : null;
  if (body && body.byteLength > MAX_BODY_BYTES) return reply(413, "payload_too_large");

  const target = upstreamUrl(route, path, url.search);
  const headers = forwardHeaders(request.headers, { clientIp, host: url.host, proto: url.protocol });

  const region = functionUrlRegion(target);
  if (region) {
    if (!env.AWS_ACCESS_KEY_ID || !env.AWS_SECRET_ACCESS_KEY) {
      console.error("edge: AWS_ACCESS_KEY_ID / AWS_SECRET_ACCESS_KEY not set");
      return reply(500, "edge_misconfigured");
    }
    const signed = await signFunctionUrlRequest({
      method: request.method,
      url: target,
      body,
      region,
      credentials: {
        accessKeyId: env.AWS_ACCESS_KEY_ID,
        secretAccessKey: env.AWS_SECRET_ACCESS_KEY,
      },
      now: deps.now(),
    });
    signed.forEach((value, name) => headers.set(name, value));
  }

  let upstream: Response;
  try {
    upstream = await deps.fetch(
      new Request(target.toString(), {
        method: request.method,
        headers,
        body,
        redirect: "manual",
      }),
    );
  } catch (e) {
    // No URL or query in the log: query strings may carry tokens.
    console.error(`edge: upstream ${route.domain} failed: ${e instanceof Error ? e.name : "error"}`);
    return reply(502, "bad_gateway");
  }

  const out = new Headers();
  upstream.headers.forEach((value, name) => {
    if (!HOP_BY_HOP.has(name)) out.append(name, value);
  });
  applyCors(out, origin, allowed);
  return new Response(upstream.body, {
    status: upstream.status,
    statusText: upstream.statusText,
    headers: out,
  });
}

/** The canonical path (the one that was routed and checked) and the query, on the route's origin. */
export function upstreamUrl(route: RouteSpec, path: string, search: string): URL {
  const target = new URL(route.origin);
  target.pathname = path;
  target.search = search;
  return target;
}

export function forwardHeaders(
  incoming: Headers,
  client: { clientIp: string; host: string; proto: string },
): Headers {
  const connectionListed = new Set(
    (incoming.get("Connection") ?? "")
      .split(",")
      .map((h) => h.trim().toLowerCase())
      .filter(Boolean),
  );
  const out = new Headers();
  incoming.forEach((value, name) => {
    if (
      HOP_BY_HOP.has(name) ||
      connectionListed.has(name) ||
      DROP_REQUEST.has(name) ||
      name.startsWith("cf-") ||
      name.startsWith("x-amz-")
    ) {
      return;
    }
    out.append(name, value);
  });
  const auth = incoming.get("Authorization");
  if (auth) out.set(CLIENT_AUTHORIZATION, auth);
  out.set(CLIENT_IP, client.clientIp);
  out.set("X-Forwarded-For", client.clientIp);
  out.set("X-Forwarded-Host", client.host);
  out.set("X-Forwarded-Proto", client.proto.replace(/:$/, ""));
  return out;
}
