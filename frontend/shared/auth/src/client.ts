// HTTP client for the `auth` Lambda (backend/features/auth). Every call sends
// `credentials: "include"` (all auth cookies are HttpOnly: JavaScript never
// sees them: refresh `saas_template_refresh`, step-2 `saas_template_mfa`, Login Attempt
// `saas_template_login` that binds an email code to this browser, Known Device
// `saas_template_device` set after a passed code) and the CSRF header `X-Requested-With`. Two-factor settings calls also send the access
// token (`Authorization: Bearer`). Errors carry the backend's stable `code`
// (`{"code": ...}`), or `network`.
import { check, type Decoder, decoder, errorCode, fetchJson, type JsonResponse } from "./http.ts";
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

/** `verify-code` for a user with TOTP: step 2 is needed (challenge in the HttpOnly `saas_template_mfa` cookie). */
export interface MfaRequired {
  mfa_required: true;
  /** Seconds left for step 2. */
  expires_in: number;
}

export type SignInResult = Session | MfaRequired;

export const isMfaRequired = (r: SignInResult): r is MfaRequired => "mfa_required" in r && r.mfa_required === true;

const sessionShape = check.shape({
  access_token: check.string,
  expires_in: check.number,
  user: check.shape({ id: check.string, email: check.string, roles: check.arrayOf(check.string) }),
});
const decodeSession = decoder<Session>("session", sessionShape);
const decodeSignIn = decoder<SignInResult>(
  "sign-in result",
  (v) => check.shape({ mfa_required: (x) => x === true, expires_in: check.number })(v) || sessionShape(v),
);
const decodeTotpStatus = decoder<TotpStatus>("TOTP status", check.shape({ enabled: check.boolean, recovery_codes_left: check.number }));
const decodeEnrollment = decoder<TotpEnrollment>(
  "TOTP enrollment",
  check.shape({ otpauth_uri: check.string, manual_key: check.string, expires_in: check.number }),
);
const decodeCodes = decoder<{ recovery_codes: string[] }>("recovery codes", check.shape({ recovery_codes: check.arrayOf(check.string) }));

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
  /** Tells the other tabs of this browser that the user signed out here. */
  shareSignOut(): void;
  /** Runs `listener` when another tab of this browser signed out; returns the unsubscribe. */
  onSignOutElsewhere(listener: () => void): () => void;
}

/** CSRF header the backend requires on every auth call (a cross-site form cannot set it). */
export const CSRF_HEADER = "X-Requested-With";
export const CSRF_VALUE = "fetch";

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

  async function call<T>(method: "GET" | "POST", path: string, body?: unknown, token?: string, decode?: Decoder<T>): Promise<T> {
    const headers: Record<string, string> = { [CSRF_HEADER]: CSRF_VALUE };
    if (token) headers.authorization = `Bearer ${token}`;
    let res: JsonResponse;
    try {
      res = await fetchJson(`${root}/auth/${path}`, { method, headers, body, credentials: "include" });
    } catch {
      throw new AuthError(0, "network");
    }
    if (!res.ok) {
      const retry = Number(res.headers.get("retry-after"));
      throw new AuthError(res.status, errorCode(res.data, AUTH_ERROR_CODES) ?? "generic", Number.isFinite(retry) && retry > 0 ? retry : undefined);
    }
    if (!decode) return res.data as T;
    try {
      return decode(res.data);
    } catch {
      throw new AuthError(res.status, "generic");
    }
  }
  const post = <T>(path: string, body?: unknown, decode?: Decoder<T>) => call<T>("POST", path, body, undefined, decode);
  const codes = async (path: string, token: string, code: string) =>
    (await call("POST", path, { code: code.trim() }, token, decodeCodes)).recovery_codes;

  return {
    requestCode: async (email, locale) => {
      await post("request-code", { email: email.trim(), locale });
    },
    verifyCode: (email, code) => post("verify-code", { email: email.trim(), code }, decodeSignIn),
    verifyMfa: (code) => exclusive(() => post("mfa/verify", { code: code.trim() }, decodeSession)),
    totpStatus: (token) => call("GET", "mfa/totp", undefined, token, decodeTotpStatus),
    startTotpEnrollment: (token) => call("POST", "mfa/totp/enroll", undefined, token, decodeEnrollment),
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
        const session = await post("refresh", undefined, decodeSession);
        tabs.share(session);
        return session;
      });
    },
    logout: () => exclusive(() => post<void>("logout")),
    logoutAll: () => exclusive(() => post<void>("logout-all")),
    shareSignOut: () => tabs.shareSignOut(),
    onSignOutElsewhere: (listener) => tabs.onSignOut(listener),
  };
}
