// In-memory fake of the `auth` API as MSW handlers, for Vitest (msw/node) and
// Playwright (@msw/playwright) in the app and the admin portal. Mirrors the
// backend contract: request-code / verify-code / refresh / logout / logout-all,
// and the Google round-trip (GET /auth/oidc/google/start -> 302 back to
// `return_to`, signed in or with `?auth_error=`; outcome set by `googleOutcome`),
// error bodies {"code": ...}, CSRF header required. The browser's refresh cookie
// is modelled as mock state (`signedInEmail`), so a reload restores the session.
// Two-factor (TOTP): users with `totp` get `{mfa_required}` from verify-code (or
// `?auth_mfa=required` from Google) and finish with `MOCK_TOTP_CODE` or a
// recovery code at `/auth/mfa/verify`; the settings routes need the bearer token.
import { http, HttpResponse } from "msw";
import { CSRF_HEADER, type Session } from "./client.ts";
import { MFA_PENDING_PARAM, OIDC_ERROR_PARAM, type OidcErrorCode } from "./oidc.ts";

/** The code every mock email "contains". */
export const MOCK_CODE = "246810";
/** The code the mock authenticator app shows (always valid in the fake). */
export const MOCK_TOTP_CODE = "135790";
/** Manual key of a mock enrollment (base32, fake). */
export const MOCK_TOTP_KEY = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
/** Wrong attempts before a code is burned (backend: 5). */
export const MAX_ATTEMPTS = 5;
export const ACCESS_TOKEN_SECONDS = 900;

/** Recovery codes of the n-th generation (10, `xxxxx-xxxxx`). */
export const mockRecoveryCodes = (generation: number) =>
  Array.from({ length: 10 }, (_, i) => `rc${generation}${String.fromCharCode(97 + i)}a-bcdef`);

/** A few disposable domains (the backend embeds the full list). */
const DISPOSABLE = ["mailinator.com", "10minutemail.com", "guerrillamail.com"];
export const isDisposable = (email: string) => DISPOSABLE.some((d) => email.toLowerCase().endsWith(`@${d}`));

const EMAIL = /^[^@\s]+@[^@\s]+\.[^@\s]+$/;

interface PendingCode {
  code: string;
  attempts: number;
  expired: boolean;
}

interface MockUser {
  id: string;
  email: string;
  roles: string[];
  /** TOTP enabled. */
  totp: boolean;
  /** Enrollment started, not confirmed. */
  totpPending: boolean;
  /** Unused recovery codes. */
  recoveryCodes: string[];
  recoveryGeneration: number;
}

export interface TokenClaims {
  sub: string;
  email: string;
  role?: string;
  /** `["email","otp"]` after a second factor. */
  amr?: string[];
  mfa_enrolled?: boolean;
}

const error = (status: number, code: string, headers?: Record<string, string>) =>
  HttpResponse.json({ code }, { status, headers });

const normalize = (code: string) => code.trim().toLowerCase();

export class MockAuthApi {
  private readonly users = new Map<string, MockUser>();
  private readonly codes = new Map<string, PendingCode>();
  /** Valid access tokens -> (email, second factor passed). */
  private readonly tokens = new Map<string, { email: string; mfa: boolean }>();
  private tokenCounter = 0;
  private rateLimited = false;
  /** Email of the session held by the browser's refresh cookie, or null. */
  signedInEmail: string | null = null;
  /** The refresh-cookie session passed the second factor. */
  signedInMfa = false;
  /** Email of the step-2 challenge held by the `saas_template_mfa` cookie, or null. */
  pendingMfaEmail: string | null = null;
  private pendingMfaAttempts = 0;
  /** Calls per endpoint, for assertions (`calls.refresh`). */
  readonly calls = {
    requestCode: 0,
    verifyCode: 0,
    refresh: 0,
    logout: 0,
    logoutAll: 0,
    googleStart: 0,
    mfaVerify: 0,
    totpEnroll: 0,
    totpConfirm: 0,
    totpDisable: 0,
    recoveryCodes: 0,
  };
  /** What the next "Continue with Google" does: sign in with this verified email, or fail. */
  googleOutcome: { email: string } | { error: OidcErrorCode } = { email: "google.user@acme.example" };
  /** Emails a code was sent to, with the locale asked for. */
  readonly sent: { email: string; locale: string }[] = [];

  /** Creates a user (e.g. an operator with `roles: ["admin"]`, `totp: true`). */
  seedUser(email: string, roles: string[] = [], options: { totp?: boolean } = {}): MockUser {
    const key = email.trim().toLowerCase();
    let user = this.users.get(key);
    if (!user) {
      // Internal user ids are UUIDs (never provider-shaped ids).
      const id = `00000000-0000-4000-8000-${String(this.users.size + 1).padStart(12, "0")}`;
      user = { id, email: key, roles, totp: false, totpPending: false, recoveryCodes: [], recoveryGeneration: 0 };
      this.users.set(key, user);
    }
    user.roles = roles;
    if (options.totp !== undefined) this.setTotp(user, options.totp);
    return user;
  }

  private setTotp(user: MockUser, on: boolean) {
    user.totp = on;
    user.totpPending = false;
    if (on) {
      user.recoveryGeneration += 1;
      user.recoveryCodes = mockRecoveryCodes(user.recoveryGeneration);
    } else user.recoveryCodes = [];
  }

  user(email: string): MockUser | undefined {
    return this.users.get(email.trim().toLowerCase());
  }

  /**
   * Starts a session as if the user had signed in before (refresh cookie set).
   * `mfa` (default: true for admins) = TOTP is on and this session passed it.
   */
  startSession(email: string, roles: string[] = [], options: { mfa?: boolean } = {}): void {
    const mfa = options.mfa ?? roles.includes("admin");
    const user = this.seedUser(email, roles);
    if (mfa && !user.totp) this.setTotp(user, true);
    this.signedInEmail = user.email;
    this.signedInMfa = mfa;
  }

  /** The pending code of `email` expires (10 minutes passed). */
  expireCode(email: string): void {
    const pending = this.codes.get(email.trim().toLowerCase());
    if (pending) pending.expired = true;
  }

  /** Every issued access token stops working (simulates expiry); the refresh cookie still works. */
  expireAccessTokens(): void {
    this.tokens.clear();
  }

  /** The next request-code calls answer 429 until `false`. */
  setRateLimited(on = true): void {
    this.rateLimited = on;
  }

  /**
   * Claims of a bearer token issued by this mock: an object, `"invalid"` for an
   * unknown/expired `mock.` token, or null for any other token (e.g. dev tokens).
   */
  claims(authorization: string | null): TokenClaims | "invalid" | null {
    const token = authorization?.replace(/^Bearer /, "");
    if (!token?.startsWith("mock.")) return null;
    const held = this.tokens.get(token);
    const user = held ? this.users.get(held.email) : undefined;
    if (!user || !held) return "invalid";
    return {
      sub: user.id,
      email: user.email,
      role: user.roles.includes("admin") ? "admin" : undefined,
      amr: held.mfa && user.totp ? ["email", "otp"] : ["email"],
      mfa_enrolled: user.totp,
    };
  }

  private session(user: MockUser, newUser: boolean, mfa: boolean): Session {
    this.tokenCounter += 1;
    const token = `mock.${this.tokenCounter}`;
    this.tokens.set(token, { email: user.email, mfa });
    this.signedInEmail = user.email;
    this.signedInMfa = mfa;
    return {
      access_token: token,
      token_type: "Bearer",
      expires_in: ACCESS_TOKEN_SECONDS,
      user: { id: user.id, email: user.email, roles: [...user.roles] },
      new_user: newUser,
    };
  }

  private endSessions(email: string) {
    for (const [token, owner] of this.tokens) if (owner.email === email) this.tokens.delete(token);
    if (this.signedInEmail === email) this.signedInEmail = null;
  }

  /** Step 1 passed: a session, or (TOTP on) the step-2 challenge. */
  private firstFactorPassed(user: MockUser, newUser: boolean): Response {
    if (user.totp) {
      this.pendingMfaEmail = user.email;
      this.pendingMfaAttempts = 0;
      return HttpResponse.json({ mfa_required: true, expires_in: 300 });
    }
    return HttpResponse.json(this.session(user, newUser, false));
  }

  /** TOTP or unused recovery code of `user` (burns the recovery code). */
  private useCode(user: MockUser, code: string): boolean {
    const c = normalize(code);
    if (c === MOCK_TOTP_CODE) return true;
    const i = user.recoveryCodes.findIndex((r) => r.replace(/-/g, "") === c.replace(/-/g, ""));
    if (i < 0) return false;
    user.recoveryCodes.splice(i, 1);
    return true;
  }

  private bearerUser(request: Request): MockUser | null {
    const claims = this.claims(request.headers.get("authorization"));
    if (!claims || claims === "invalid") return null;
    return this.users.get(claims.email) ?? null;
  }

  handlers() {
    const csrf = (request: Request) => (request.headers.get(CSRF_HEADER) ? null : error(403, "csrf_rejected"));
    const codeBody = async (request: Request) => {
      const body = (await request.json().catch(() => null)) as { code?: unknown } | null;
      return typeof body?.code === "string" ? body.code : null;
    };
    return [
      http.post("*/auth/request-code", async ({ request }) => {
        this.calls.requestCode += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        const body = (await request.json().catch(() => null)) as { email?: unknown; locale?: unknown } | null;
        if (typeof body?.email !== "string") return error(400, "invalid_body");
        const email = body.email.trim().toLowerCase();
        if (!EMAIL.test(email)) return error(422, "invalid_email");
        if (isDisposable(email)) return error(403, "disposable_email");
        if (this.rateLimited) return error(429, "rate_limited", { "Retry-After": "60" });
        this.codes.set(email, { code: MOCK_CODE, attempts: 0, expired: false });
        this.sent.push({ email, locale: String(body.locale ?? "") });
        return HttpResponse.json({ status: "code_sent" }, { status: 202 });
      }),
      http.post("*/auth/verify-code", async ({ request }) => {
        this.calls.verifyCode += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        const body = (await request.json().catch(() => null)) as { email?: unknown; code?: unknown } | null;
        if (typeof body?.email !== "string" || typeof body.code !== "string") return error(400, "invalid_body");
        const email = body.email.trim().toLowerCase();
        const pending = this.codes.get(email);
        if (!pending || pending.expired) return error(401, "code_expired");
        if (pending.attempts >= MAX_ATTEMPTS) return error(429, "too_many_attempts");
        if (body.code !== pending.code) {
          pending.attempts += 1;
          return pending.attempts >= MAX_ATTEMPTS ? error(429, "too_many_attempts") : error(401, "invalid_code");
        }
        this.codes.delete(email);
        const isNew = !this.users.has(email);
        return this.firstFactorPassed(this.seedUser(email, this.user(email)?.roles ?? []), isNew);
      }),
      http.post("*/auth/mfa/verify", async ({ request }) => {
        this.calls.mfaVerify += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        const code = await codeBody(request);
        if (code === null) return error(400, "invalid_body");
        const user = this.pendingMfaEmail ? this.users.get(this.pendingMfaEmail) : undefined;
        if (!user?.totp) return error(401, "mfa_expired");
        if (!this.useCode(user, code)) {
          this.pendingMfaAttempts += 1;
          if (this.pendingMfaAttempts >= MAX_ATTEMPTS) {
            this.pendingMfaEmail = null;
            return error(429, "too_many_attempts");
          }
          return error(401, "invalid_code");
        }
        this.pendingMfaEmail = null;
        return HttpResponse.json(this.session(user, false, true));
      }),
      http.get("*/auth/mfa/totp", ({ request }) => {
        const rejected = csrf(request);
        if (rejected) return rejected;
        const user = this.bearerUser(request);
        if (!user) return error(401, "unauthorized");
        return HttpResponse.json({ enabled: user.totp, recovery_codes_left: user.totp ? user.recoveryCodes.length : 0 });
      }),
      http.post("*/auth/mfa/totp/enroll", ({ request }) => {
        this.calls.totpEnroll += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        const user = this.bearerUser(request);
        if (!user) return error(401, "unauthorized");
        if (user.totp) return error(409, "mfa_already_enabled");
        user.totpPending = true;
        const label = `SaaS%20Template:${encodeURIComponent(user.email)}`;
        return HttpResponse.json({
          otpauth_uri: `otpauth://totp/${label}?secret=${MOCK_TOTP_KEY}&issuer=SaaS%20Template`,
          manual_key: MOCK_TOTP_KEY,
          expires_in: 900,
        });
      }),
      http.post("*/auth/mfa/totp/confirm", async ({ request }) => {
        this.calls.totpConfirm += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        const user = this.bearerUser(request);
        if (!user) return error(401, "unauthorized");
        const code = await codeBody(request);
        if (user.totp) return error(409, "mfa_already_enabled");
        if (!user.totpPending) return error(409, "mfa_enrollment_expired");
        if (code === null || normalize(code) !== MOCK_TOTP_CODE) return error(422, "invalid_code");
        this.setTotp(user, true);
        // This session becomes two-factor (at its next refresh); others end.
        for (const [token, owner] of this.tokens) if (owner.email === user.email) this.tokens.set(token, { ...owner, mfa: true });
        if (this.signedInEmail === user.email) this.signedInMfa = true;
        return HttpResponse.json({ recovery_codes: [...user.recoveryCodes] });
      }),
      http.post("*/auth/mfa/recovery-codes", async ({ request }) => {
        this.calls.recoveryCodes += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        const user = this.bearerUser(request);
        if (!user) return error(401, "unauthorized");
        if (!user.totp) return error(409, "mfa_not_enabled");
        const code = await codeBody(request);
        if (code === null || !this.useCode(user, code)) return error(422, "invalid_code");
        this.setTotp(user, true);
        return HttpResponse.json({ recovery_codes: [...user.recoveryCodes] });
      }),
      http.post("*/auth/mfa/totp/disable", async ({ request }) => {
        this.calls.totpDisable += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        const user = this.bearerUser(request);
        if (!user) return error(401, "unauthorized");
        if (!user.totp) return error(409, "mfa_not_enabled");
        const code = await codeBody(request);
        if (code === null || !this.useCode(user, code)) return error(422, "invalid_code");
        this.setTotp(user, false);
        return new HttpResponse(null, { status: 204 });
      }),
      http.post("*/auth/refresh", ({ request }) => {
        this.calls.refresh += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        const user = this.signedInEmail ? this.users.get(this.signedInEmail) : undefined;
        if (!user) return error(401, "session_expired");
        return HttpResponse.json(this.session(user, false, this.signedInMfa && user.totp));
      }),
      http.post("*/auth/logout", ({ request }) => {
        this.calls.logout += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        if (this.signedInEmail) this.signedInEmail = null;
        return new HttpResponse(null, { status: 204 });
      }),
      // A browser navigation (no CSRF header); the backend checks `return_to` against the
      // app/admin origins, the mock accepts localhost only.
      http.get("*/auth/oidc/google/start", ({ request }) => {
        this.calls.googleStart += 1;
        const returnTo = new URL(request.url).searchParams.get("return_to") ?? "";
        if (!/^http:\/\/localhost(:\d+)?(\/|$)/.test(returnTo)) return error(400, "invalid_return_url");
        const back = new URL(returnTo);
        const outcome = this.googleOutcome;
        if ("error" in outcome) back.searchParams.set(OIDC_ERROR_PARAM, outcome.error);
        else {
          const email = outcome.email.trim().toLowerCase();
          const user = this.seedUser(email, this.user(email)?.roles ?? []);
          if (user.totp) {
            this.pendingMfaEmail = email;
            this.pendingMfaAttempts = 0;
            back.searchParams.set(MFA_PENDING_PARAM, "required");
          } else {
            this.signedInEmail = email;
            this.signedInMfa = false;
          }
        }
        return new HttpResponse(null, { status: 302, headers: { Location: back.toString() } });
      }),
      http.post("*/auth/logout-all", ({ request }) => {
        this.calls.logoutAll += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        if (!this.signedInEmail) return error(401, "session_expired");
        this.endSessions(this.signedInEmail);
        return new HttpResponse(null, { status: 204 });
      }),
    ];
  }
}
