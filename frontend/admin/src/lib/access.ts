// Cloudflare Access in front of the admin API (`/admin/*`, `/billing/admin/*`
// on the edge Worker). The portal calls the API cross-origin, so a fetch can
// not show the Access login page: without a valid Access cookie the request
// fails (Access redirects, CORS blocks it) or the Worker answers 401
// `access_required`. Then the browser goes, top level, to the API's
// `/admin/access-return?to=<this page>`: Access logs the operator in (same
// policy as the portal), sets its cookie on the API host, and the Worker sends
// the browser back. A session-storage stamp stops a redirect loop.

export const ACCESS_RETURN_PATH = "/admin/access-return";
const STAMP_KEY = "saas_template.adminAccessLoginAt";
/** At most one automatic Access login per minute. */
export const ACCESS_RETRY_MS = 60_000;

export interface AccessDeps {
  href: () => string;
  assign: (url: string) => void;
  storage: Pick<Storage, "getItem" | "setItem"> | null;
  now: () => number;
}

const browser = (): AccessDeps => ({
  href: () => window.location.href,
  assign: (url) => window.location.assign(url),
  storage: (() => {
    try {
      return window.sessionStorage;
    } catch {
      return null;
    }
  })(),
  now: () => Date.now(),
});

/** URL that logs in through Access and comes back to `to`. */
export function accessLoginUrl(apiUrl: string, to: string): string {
  return `${apiUrl.replace(/\/+$/, "")}${ACCESS_RETURN_PATH}?to=${encodeURIComponent(to)}`;
}

/**
 * Starts the Access login (top-level navigation) unless one started less than
 * `ACCESS_RETRY_MS` ago. Returns true when the browser is leaving the page.
 */
export function accessLoginNeeded(apiUrl: string, deps: AccessDeps = browser()): boolean {
  const now = deps.now();
  const last = Number(deps.storage?.getItem(STAMP_KEY) ?? "0");
  if (Number.isFinite(last) && now - last < ACCESS_RETRY_MS) return false;
  try {
    deps.storage?.setItem(STAMP_KEY, String(now));
  } catch {
    // Storage blocked: still go; Access sets the cookie and we come back.
  }
  deps.assign(accessLoginUrl(apiUrl, deps.href()));
  return true;
}
