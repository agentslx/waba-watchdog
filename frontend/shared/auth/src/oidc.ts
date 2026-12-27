// Sign-in with an OIDC provider ("Continue with Google", backend ticket 44).
// A full-page navigation, not a fetch: the browser goes to
// `GET /auth/oidc/<provider>/start?return_to=<this page>`, then to the provider,
// then back to `return_to` with the refresh cookie set (the SessionStore restores
// the session on load) or with `?auth_error=<code>`.
// `return_to` must be on the app or admin origin (the backend refuses others).

/** Providers the backend can offer (`AUTH_OIDC_PROVIDERS`). */
export const OIDC_PROVIDERS = ["google"] as const;
export type OidcProvider = (typeof OIDC_PROVIDERS)[number];

/** `auth_error` values the callback puts on the return URL. */
export const OIDC_ERROR_CODES = [
  "oidc_cancelled",
  "oidc_unverified_email",
  "disposable_email",
  "rate_limited",
  "oidc_failed",
] as const;
export type OidcErrorCode = (typeof OIDC_ERROR_CODES)[number];

/** Query parameter of the error on the return URL. */
export const OIDC_ERROR_PARAM = "auth_error";

/** Query parameter on the return URL when step 2 (TOTP) is needed: `auth_mfa=required`. */
export const MFA_PENDING_PARAM = "auth_mfa";

/** True when `search` says the provider sign-in waits for the second factor. */
export function readMfaPending(search: string): boolean {
  return new URLSearchParams(search).get(MFA_PENDING_PARAM) === "required";
}

/** `href` without the `auth_mfa` parameter. */
export function withoutMfaPending(href: string): string {
  const url = new URL(href);
  url.searchParams.delete(MFA_PENDING_PARAM);
  return url.toString();
}

/** URL that starts the provider sign-in and comes back to `returnTo`. */
export function oidcStartUrl(authApiUrl: string, provider: OidcProvider, returnTo: string): string {
  const root = authApiUrl.replace(/\/+$/, "");
  return `${root}/auth/oidc/${provider}/start?return_to=${encodeURIComponent(returnTo)}`;
}

/** The provider sign-in error in `search` (unknown values -> `oidc_failed`), or null. */
export function readOidcError(search: string): OidcErrorCode | null {
  const value = new URLSearchParams(search).get(OIDC_ERROR_PARAM);
  if (value === null) return null;
  return (OIDC_ERROR_CODES as readonly string[]).includes(value) ? (value as OidcErrorCode) : "oidc_failed";
}

/** `href` without the `auth_error` parameter (to tidy the address bar after reading it). */
export function withoutOidcError(href: string): string {
  const url = new URL(href);
  url.searchParams.delete(OIDC_ERROR_PARAM);
  return url.toString();
}

/** Parses a comma separated provider list from build config; unknown names are dropped. */
export function parseOidcProviders(value: string | undefined): OidcProvider[] {
  return (value ?? "")
    .split(",")
    .map((p) => p.trim().toLowerCase())
    .filter((p): p is OidcProvider => (OIDC_PROVIDERS as readonly string[]).includes(p));
}
