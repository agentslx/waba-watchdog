// CORS for the app and admin origins. The edge is the only place that sets
// CORS headers: preflights end here, and `Access-Control-*` headers from a
// Lambda are dropped so a response never carries two sets.

const ALLOW_METHODS = "GET, HEAD, POST, PUT, PATCH, DELETE";
// X-Requested-With: CSRF marker the `auth` routes require (ticket 43).
const ALLOW_HEADERS = "Authorization, Content-Type, X-Requested-With";
const MAX_AGE_SECONDS = "600";

/** `"https://app.x, http://localhost:3000/"` -> exact origins. `*` is ignored on purpose. */
export function parseOrigins(value: string | undefined): Set<string> {
  return new Set(
    (value ?? "")
      .split(",")
      .map((o) => o.trim().replace(/\/+$/, ""))
      .filter((o) => o !== "" && o !== "*"),
  );
}

export function isPreflight(request: Request): boolean {
  return request.method === "OPTIONS" && request.headers.has("Access-Control-Request-Method");
}

/** Preflight answer: 204 with CORS headers for an allowed origin, else 403 without. */
export function preflight(request: Request, allowed: Set<string>): Response {
  const origin = request.headers.get("Origin");
  if (!origin || !allowed.has(origin)) {
    return new Response(null, { status: 403, headers: { Vary: "Origin" } });
  }
  const headers = new Headers({
    "Access-Control-Allow-Origin": origin,
    "Access-Control-Allow-Credentials": "true",
    "Access-Control-Allow-Methods": ALLOW_METHODS,
    "Access-Control-Allow-Headers": ALLOW_HEADERS,
    "Access-Control-Max-Age": MAX_AGE_SECONDS,
    Vary: "Origin",
  });
  return new Response(null, { status: 204, headers });
}

/** Replaces any upstream CORS headers with ours (only for an allowed origin). */
export function applyCors(headers: Headers, origin: string | null, allowed: Set<string>): void {
  for (const name of [...headers.keys()]) {
    if (name.startsWith("access-control-")) headers.delete(name);
  }
  appendVary(headers, "Origin");
  if (origin && allowed.has(origin)) {
    headers.set("Access-Control-Allow-Origin", origin);
    headers.set("Access-Control-Allow-Credentials", "true");
    headers.set("Access-Control-Expose-Headers", "Retry-After");
  }
}

function appendVary(headers: Headers, value: string): void {
  const current = headers.get("Vary");
  if (!current) headers.set("Vary", value);
  else if (!current.split(",").some((v) => v.trim().toLowerCase() === value.toLowerCase())) {
    headers.set("Vary", `${current}, ${value}`);
  }
}
