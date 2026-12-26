// In-memory fake of the `workspace` API as MSW handlers, shared by Vitest
// (msw/node) and Playwright (@msw/playwright). Mirrors the backend contract:
// GET /workspace provisions, PATCH /workspace, PATCH /workspace/me,
// POST /workspace/email-check, error bodies {"code": ...}.
import { APP_LOCALES } from "@waba/i18n";
import { http, HttpResponse } from "msw";
import type { Account } from "../src/lib/api";

/** A few disposable domains (the backend embeds the full list). */
const DISPOSABLE = ["mailinator.com", "10minutemail.com", "guerrillamail.com"];

const isDisposable = (email: string) => DISPOSABLE.some((d) => email.toLowerCase().endsWith(`@${d}`));

const error = (status: number, code: string) => HttpResponse.json({ code }, { status });

function decodeDevToken(header: string | null): { sub: string; email: string; role?: string } | null {
  const token = header?.replace(/^Bearer /, "");
  if (!token?.startsWith("dev.")) return null;
  try {
    const json = atob(token.slice(4).replace(/-/g, "+").replace(/_/g, "/"));
    return JSON.parse(new TextDecoder().decode(Uint8Array.from(json, (c) => c.charCodeAt(0))));
  } catch {
    return null;
  }
}

export class MockApi {
  readonly accounts = new Map<string, Account>();

  /** Pre-creates an account (e.g. an already onboarded user). */
  seed(email: string, overrides: { onboarded?: boolean; language?: Account["user"]["language"] } = {}): Account {
    const account = this.provision(`dev_${email}`, email, false);
    account.workspace.onboarding_completed = overrides.onboarded ?? true;
    account.user.language = overrides.language ?? null;
    return account;
  }

  account(email: string): Account | undefined {
    return this.accounts.get(email.toLowerCase());
  }

  private provision(sub: string, email: string, admin: boolean): Account {
    const key = email.toLowerCase();
    let account = this.accounts.get(key);
    if (!account) {
      account = {
        user: { id: sub, email: key, language: null, is_admin: admin },
        member: { role: "owner" },
        workspace: {
          id: `ws_${this.accounts.size + 1}`,
          timezone: "UTC",
          currency: "USD",
          onboarding_completed: false,
          created_at: 1798300000,
        },
      };
      this.accounts.set(key, account);
    }
    return account;
  }

  private authed(request: Request): Account | Response {
    const claims = decodeDevToken(request.headers.get("authorization"));
    if (!claims?.email) return error(401, "unauthorized");
    if (isDisposable(claims.email)) return error(403, "disposable_email");
    return this.provision(claims.sub, claims.email, claims.role === "admin");
  }

  handlers() {
    return [
      http.get("*/workspace", ({ request }) => {
        const account = this.authed(request);
        return account instanceof Response ? account : HttpResponse.json(account);
      }),
      http.patch("*/workspace", async ({ request }) => {
        const account = this.authed(request);
        if (account instanceof Response) return account;
        const body = (await request.json()) as Record<string, unknown>;
        const zones = new Set(["UTC", ...Intl.supportedValuesOf("timeZone")]);
        if (body.timezone !== undefined && !zones.has(String(body.timezone))) return error(422, "invalid_timezone");
        if (body.currency !== undefined && !/^[A-Za-z]{3}$/.test(String(body.currency)))
          return error(422, "invalid_currency");
        if (body.timezone !== undefined) account.workspace.timezone = String(body.timezone);
        if (body.currency !== undefined) account.workspace.currency = String(body.currency).toUpperCase();
        if (body.onboarding_completed !== undefined)
          account.workspace.onboarding_completed = Boolean(body.onboarding_completed);
        return HttpResponse.json(account);
      }),
      http.patch("*/workspace/me", async ({ request }) => {
        const account = this.authed(request);
        if (account instanceof Response) return account;
        const { language } = (await request.json()) as { language: string };
        const locale = APP_LOCALES.find((l) => l === language);
        if (!locale) return error(422, "invalid_language");
        account.user.language = locale;
        return HttpResponse.json(account);
      }),
      http.post("*/workspace/email-check", async ({ request }) => {
        const { email } = (await request.json()) as { email: string };
        if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email.trim())) return error(422, "invalid_email");
        if (isDisposable(email.trim())) return error(403, "disposable_email");
        return HttpResponse.json({ allowed: true });
      }),
    ];
  }
}
