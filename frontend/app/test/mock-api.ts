// In-memory fake of the `workspace` API as MSW handlers, shared by Vitest
// (msw/node) and Playwright (@msw/playwright). Mirrors the backend contract:
// GET /workspace provisions, PATCH /workspace, PATCH /workspace/me,
// POST /workspace/email-check, error bodies {"code": ...}.
//
// Billing: GET /billing returns a running 14-day Pro trial unless a test sets
// another state with `setBilling` (see `trialBilling`, `endedTrialBilling`) or
// makes the call fail with `failBilling`.
import { APP_LOCALES } from "@waba/i18n";
import { getPlan, type PlanId, TRIAL_DAYS, TRIAL_PLAN } from "@waba/plans";
import { http, HttpResponse } from "msw";
import type { Account, Billing } from "../src/lib/api";

const DAY = 86_400;
/** 2026-12-26 00:00 UTC, the day the seeded Workspaces are created. */
const TRIAL_START = 1_798_243_200;

const snake = (id: string) => id.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

function entitlements(id: PlanId): Billing["entitlements"] {
  const { limits, features } = getPlan(id);
  return {
    limits: {
      wabas: limits.wabas,
      phone_numbers: limits.phoneNumbers,
      monitored_spend_usd: limits.monitoredSpendUsd,
      history_days: limits.historyDays,
      llm_lints_per_month: limits.llmLintsPerMonth,
      members: limits.members,
    },
    features: features.map(snake),
  };
}

const NOT_OVER: Billing["over_limit"] = {
  wabas: false,
  phone_numbers: false,
  monitored_spend_usd: false,
  llm_lints_per_month: false,
  members: false,
};

/** A running Pro trial with `daysLeft` days to go, nothing used yet but the owner. */
export function trialBilling(workspaceId: string, daysLeft = TRIAL_DAYS): Billing {
  const startedAt = TRIAL_START - (TRIAL_DAYS - daysLeft) * DAY;
  return {
    workspace_id: workspaceId,
    plan: TRIAL_PLAN,
    base_plan: "free",
    trial: { plan: TRIAL_PLAN, started_at: startedAt, ends_at: startedAt + TRIAL_DAYS * DAY, days_left: daysLeft },
    trial_ended_at: null,
    entitlements: entitlements(TRIAL_PLAN),
    usage: { period: "2026-12", wabas: 0, phone_numbers: 0, monitored_spend_usd: 0, llm_lints: 0, members: 1 },
    over_limit: NOT_OVER,
    any_over_limit: false,
  };
}

/** The trial ended (on 2027-01-09) and the Workspace is back on Free. */
export function endedTrialBilling(workspaceId: string): Billing {
  return {
    ...trialBilling(workspaceId),
    plan: "free",
    trial: null,
    trial_ended_at: TRIAL_START + TRIAL_DAYS * DAY,
    entitlements: entitlements("free"),
    usage: { period: "2027-01", wabas: 0, phone_numbers: 0, monitored_spend_usd: 0, llm_lints: 0, members: 1 },
  };
}

/** A Workspace on `plan` without trial. */
export function planBilling(workspaceId: string, plan: PlanId): Billing {
  return { ...trialBilling(workspaceId), plan, base_plan: plan, trial: null, entitlements: entitlements(plan) };
}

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
  private readonly billings = new Map<string, Billing>();
  private billingFailure: { status: number; code: string } | null = null;

  /** Sets the billing state of `email`'s Workspace (default: `trialBilling`). */
  setBilling(email: string, billing: (workspaceId: string) => Billing): void {
    const account = this.account(email);
    if (!account) throw new Error(`seed ${email} first`);
    this.billings.set(account.workspace.id, billing(account.workspace.id));
  }

  /** Makes every GET /billing fail (e.g. 500 `generic`, 0 = network error); `null` heals it. */
  failBilling(status: number | null = 500, code = "generic"): void {
    this.billingFailure = status === null ? null : { status, code };
  }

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
      http.get("*/billing", ({ request }) => {
        const account = this.authed(request);
        if (account instanceof Response) return account;
        if (this.billingFailure) {
          if (this.billingFailure.status === 0) return HttpResponse.error();
          return error(this.billingFailure.status, this.billingFailure.code);
        }
        const id = account.workspace.id;
        return HttpResponse.json(this.billings.get(id) ?? trialBilling(id));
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
