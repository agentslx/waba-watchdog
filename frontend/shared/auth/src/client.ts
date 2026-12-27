// HTTP client for the `auth` Lambda (backend/features/auth). Every call sends
// `credentials: "include"` (the refresh cookie `waba_refresh` and the step-2
// cookie `waba_mfa` are HttpOnly: JavaScript never sees them) and the CSRF
// header `X-Requested-With`. Two-factor settings calls also send the access
// token (`Authorization: Bearer`). Errors carry the backend's stable `code`
// (`{"code": ...}`), or `network`.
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
  // Two-factor authentication (TOTP).
  "unauthorized",
  "mfa_expired",
  "mfa_already_enabled",
  "mfa_not_enabled",
  "mfa_enrollment_expired",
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

/** `verify-code` for a user with TOTP: step 2 is needed (challenge in the HttpOnly `waba_mfa` cookie). */
export interface MfaRequired {
  mfa_required: true;
  /** Seconds left for step 2. */
  expires_in: number;
}

export type SignInResult = Session | MfaRequired;

export const isMfaRequired = (r: SignInResult): r is MfaRequired => "mfa_required" in r && r.mfa_required === true;

export interface TotpStatus {
  enabled: boolean;
  recovery_codes_left: number;
}

/** Shown once while enrolling; the secret is never returned after the confirm. */
export interface TotpEnrollment {
  /** `otpauth://totp/...`, the QR code content. */
  otpauth_uri: string;
  /** Base32 secret for typing into the app by hand. */
  manual_key: string;
  expires_in: number;
}

export interface AuthClient {
  requestCode(email: string, locale: string): Promise<void>;
  /** A session, or {@link MfaRequired} when the user has TOTP. */
  verifyCode(email: string, code: string): Promise<SignInResult>;
  /** Step 2 of a sign-in: a TOTP code or a recovery code. */
  verifyMfa(code: string): Promise<Session>;
  totpStatus(token: string): Promise<TotpStatus>;
  startTotpEnrollment(token: string): Promise<TotpEnrollment>;
  /** Turns TOTP on; returns the recovery codes (shown once). */
  confirmTotp(token: string, code: string): Promise<string[]>;
  regenerateRecoveryCodes(token: string, code: string): Promise<string[]>;
  disableTotp(token: string, code: string): Promise<void>;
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

  async function call<T>(method: "GET" | "POST", path: string, body?: unknown, token?: string): Promise<T> {
    const headers: Record<string, string> = { [CSRF_HEADER]: CSRF_VALUE };
    if (body !== undefined) headers["content-type"] = "application/json";
    if (token) headers.authorization = `Bearer ${token}`;
    let res: Response;
    try {
      res = await fetch(`${root}/auth/${path}`, {
        method,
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
  const post = <T>(path: string, body?: unknown) => call<T>("POST", path, body);
  const codes = async (path: string, token: string, code: string) =>
    (await call<{ recovery_codes: string[] }>("POST", path, { code: code.trim() }, token)).recovery_codes;

  return {
    requestCode: async (email, locale) => {
      await post("request-code", { email: email.trim(), locale });
    },
    verifyCode: (email, code) => post<SignInResult>("verify-code", { email: email.trim(), code }),
    verifyMfa: (code) => exclusive(() => post<Session>("mfa/verify", { code: code.trim() })),
    totpStatus: (token) => call<TotpStatus>("GET", "mfa/totp", undefined, token),
    startTotpEnrollment: (token) => call<TotpEnrollment>("POST", "mfa/totp/enroll", undefined, token),
    confirmTotp: (token, code) => codes("mfa/totp/confirm", token, code),
    regenerateRecoveryCodes: (token, code) => codes("mfa/recovery-codes", token, code),
    disableTotp: async (token, code) => {
      await call<void>("POST", "mfa/totp/disable", { code: code.trim() }, token);
    },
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
