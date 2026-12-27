// HTTP client for the `auth` Lambda (backend/features/auth). Every call is a POST
// with `credentials: "include"` (the refresh cookie `waba_refresh` is HttpOnly,
// Path=/auth: JavaScript never sees it) and the CSRF header `X-Requested-With`.
// Errors carry the backend's stable `code` (`{"code": ...}`), or `network`.
import { browserTabSync, type TabSync } from "./tabs.ts";

/** Error codes of the auth API, plus `network` (unreachable) and `generic` (anything else). */
export const AUTH_ERROR_CODES = [
  "invalid_body",
  "invalid_email",
  "disposable_email",
  "rate_limited",
  "invalid_code",
  "code_expired",
  "too_many_attempts",
  "session_expired",
  "csrf_rejected",
  "network",
  "generic",
] as const;
export type AuthErrorCode = (typeof AUTH_ERROR_CODES)[number];

export class AuthError extends Error {
  constructor(
    readonly status: number,
    readonly code: AuthErrorCode,
    /** Seconds from `Retry-After` (429 only). */
    readonly retryAfter?: number,
  ) {
    super(`auth API ${status}: ${code}`);
  }
}

export interface SessionUser {
  id: string;
  email: string;
  roles: string[];
}

/** Body of `verify-code` and `refresh`. */
export interface Session {
  access_token: string;
  token_type: "Bearer";
  /** Seconds the access token is valid for. */
  expires_in: number;
  user: SessionUser;
  /** True on the first sign-in of this email (the account was just created). */
  new_user: boolean;
}

export interface AuthClient {
  requestCode(email: string, locale: string): Promise<void>;
  verifyCode(email: string, code: string): Promise<Session>;
  /** Rotates the refresh cookie and returns a new access token. */
  refresh(): Promise<Session>;
  logout(): Promise<void>;
  logoutAll(): Promise<void>;
}

/** CSRF header the backend requires on every auth call (a cross-site form cannot set it). */
export const CSRF_HEADER = "X-Requested-With";
export const CSRF_VALUE = "fetch";

const isKnownCode = (code: unknown): code is AuthErrorCode =>
  typeof code === "string" && (AUTH_ERROR_CODES as readonly string[]).includes(code);

export interface AuthClientOptions {
  /** Cross-tab lock and session sharing (default {@link browserTabSync}). */
  tabs?: TabSync;
}

/**
 * The refresh cookie rotates on every use and the backend revokes the whole
 * session when an old one comes back (after a 30 s grace window), so refreshes are
 * single-flight across tabs: one tab refreshes under a browser-wide lock, tabs that
 * waited for it take its session (shared in memory) instead of refreshing again.
 * Within a tab, `SessionStore` keeps one refresh in flight.
 */
export function createAuthClient(baseUrl: string, options: AuthClientOptions = {}): AuthClient {
  const root = baseUrl.replace(/\/+$/, "");
  const tabs = options.tabs ?? browserTabSync();
  const exclusive = <T>(fn: () => Promise<T>) => tabs.exclusive(fn);

  async function post<T>(path: string, body?: unknown): Promise<T> {
    const headers: Record<string, string> = { [CSRF_HEADER]: CSRF_VALUE };
    if (body !== undefined) headers["content-type"] = "application/json";
    let res: Response;
    try {
      res = await fetch(`${root}/auth/${path}`, {
        method: "POST",
        credentials: "include",
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
      });
    } catch {
      throw new AuthError(0, "network");
    }
    if (res.status === 204) return undefined as T;
    const data: unknown = await res.json().catch(() => null);
    if (!res.ok) {
      const code = (data as { code?: unknown } | null)?.code;
      const retry = Number(res.headers.get("retry-after"));
      throw new AuthError(res.status, isKnownCode(code) ? code : "generic", Number.isFinite(retry) && retry > 0 ? retry : undefined);
    }
    return data as T;
  }

  return {
    requestCode: async (email, locale) => {
      await post("request-code", { email: email.trim(), locale });
    },
    verifyCode: (email, code) => post<Session>("verify-code", { email: email.trim(), code }),
    refresh: () => {
      const asked = tabs.mark();
      return exclusive(async () => {
        // Another tab refreshed while this one waited: same cookie, use its session.
        const shared = await tabs.sharedSince(asked);
        if (shared) return shared;
        const session = await post<Session>("refresh");
        tabs.share(session);
        return session;
      });
    },
    logout: () => exclusive(() => post<void>("logout")),
    logoutAll: () => exclusive(() => post<void>("logout-all")),
  };
}
