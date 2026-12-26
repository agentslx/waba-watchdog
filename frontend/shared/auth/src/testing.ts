// In-memory fake of the `auth` API as MSW handlers, for Vitest (msw/node) and
// Playwright (@msw/playwright) in the app and the admin portal. Mirrors the
// backend contract: request-code / verify-code / refresh / logout / logout-all,
// and the Google round-trip (GET /auth/oidc/google/start -> 302 back to
// `return_to`, signed in or with `?auth_error=`; outcome set by `googleOutcome`),
// error bodies {"code": ...}, CSRF header required. The browser's refresh cookie
// is modelled as mock state (`signedInEmail`), so a reload restores the session.
import { http, HttpResponse } from "msw";
import { CSRF_HEADER, type Session } from "./client.ts";
import { OIDC_ERROR_PARAM, type OidcErrorCode } from "./oidc.ts";

/** The code every mock email "contains". */
export const MOCK_CODE = "246810";
/** Wrong attempts before a code is burned (backend: 5). */
export const MAX_ATTEMPTS = 5;
export const ACCESS_TOKEN_SECONDS = 900;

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
}

export interface TokenClaims {
  sub: string;
  email: string;
  role?: string;
}

const error = (status: number, code: string, headers?: Record<string, string>) =>
  HttpResponse.json({ code }, { status, headers });

export class MockAuthApi {
  private readonly users = new Map<string, MockUser>();
  private readonly codes = new Map<string, PendingCode>();
  /** Valid access tokens -> email. */
  private readonly tokens = new Map<string, string>();
  private tokenCounter = 0;
  private rateLimited = false;
  /** Email of the session held by the browser's refresh cookie, or null. */
  signedInEmail: string | null = null;
  /** Calls per endpoint, for assertions (`calls.refresh`). */
  readonly calls = { requestCode: 0, verifyCode: 0, refresh: 0, logout: 0, logoutAll: 0, googleStart: 0 };
  /** What the next "Continue with Google" does: sign in with this verified email, or fail. */
  googleOutcome: { email: string } | { error: OidcErrorCode } = { email: "google.user@acme.example" };
  /** Emails a code was sent to, with the locale asked for. */
  readonly sent: { email: string; locale: string }[] = [];

  /** Creates a user (e.g. an operator with `roles: ["admin"]`). */
  seedUser(email: string, roles: string[] = []): MockUser {
    const key = email.trim().toLowerCase();
    let user = this.users.get(key);
    if (!user) {
      // Internal user ids are UUIDs (never provider-shaped ids).
      const id = `00000000-0000-4000-8000-${String(this.users.size + 1).padStart(12, "0")}`;
      user = { id, email: key, roles };
      this.users.set(key, user);
    }
    user.roles = roles;
    return user;
  }

  user(email: string): MockUser | undefined {
    return this.users.get(email.trim().toLowerCase());
  }

  /** Starts a session as if the user had signed in before (refresh cookie set). */
  startSession(email: string, roles: string[] = []): void {
    this.seedUser(email, roles);
    this.signedInEmail = email.trim().toLowerCase();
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
    const email = this.tokens.get(token);
    const user = email ? this.users.get(email) : undefined;
    if (!user) return "invalid";
    return { sub: user.id, email: user.email, role: user.roles.includes("admin") ? "admin" : undefined };
  }

  private session(user: MockUser, newUser: boolean): Session {
    this.tokenCounter += 1;
    const token = `mock.${this.tokenCounter}`;
    this.tokens.set(token, user.email);
    this.signedInEmail = user.email;
    return {
      access_token: token,
      token_type: "Bearer",
      expires_in: ACCESS_TOKEN_SECONDS,
      user: { id: user.id, email: user.email, roles: [...user.roles] },
      new_user: newUser,
    };
  }

  private endSessions(email: string) {
    for (const [token, owner] of this.tokens) if (owner === email) this.tokens.delete(token);
    if (this.signedInEmail === email) this.signedInEmail = null;
  }

  handlers() {
    const csrf = (request: Request) => (request.headers.get(CSRF_HEADER) ? null : error(403, "csrf_rejected"));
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
        return HttpResponse.json(this.session(this.seedUser(email, this.user(email)?.roles ?? []), isNew));
      }),
      http.post("*/auth/refresh", ({ request }) => {
        this.calls.refresh += 1;
        const rejected = csrf(request);
        if (rejected) return rejected;
        const user = this.signedInEmail ? this.users.get(this.signedInEmail) : undefined;
        if (!user) return error(401, "session_expired");
        return HttpResponse.json(this.session(user, false));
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
          this.seedUser(email, this.user(email)?.roles ?? []);
          this.signedInEmail = email;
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
