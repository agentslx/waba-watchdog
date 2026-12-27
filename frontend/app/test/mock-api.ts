// In-memory fake of the `auth`, `workspace` and `billing` APIs as MSW handlers,
// shared by Vitest (msw/node) and Playwright (@msw/playwright). Mirrors the
// backend contract: /auth/* (email code, refresh cookie as mock state, see
// @saas-template/auth/testing), GET /workspace provisions, PATCH /workspace,
// PATCH /workspace/me, error bodies {"code": ...}. Bearer tokens are the
// mock's access tokens (email-code mode) or dev tokens (dev mode).
//
// Billing: GET /billing returns a running 14-day Pro trial unless a test sets
// another state with `setBilling` (see `trialBilling`, `endedTrialBilling`) or
// makes the call fail with `failBilling`. Payments (Paddle via the billing API):
// POST /billing/checkout prices like the backend (fake price ids `pri_<plan>_<cycle>`,
// Agency extra/bulk project lines) and records the order; POST /billing/subscription
// switches a live Subscription (see `subscribedBilling`); POST /billing/portal returns
// a fake Paddle portal URL (`PORTAL_URL`) or 404 `no_subscription`.
// Discount Codes at checkout (see `DISCOUNT_CODES`): `WELCOME20` is valid, `OLDCODE`
// expired, `USEDUP` used up, `ANNUALONLY` valid on annual only; anything else is
// `discount_code_invalid`. The founding-member offer is off unless a test calls
// `setFoundingOffer`; then annual checkouts without a code get `FOUNDING_DISCOUNT_ID`.
import { isDisposable, MockAuthApi, type TokenClaims } from "@saas-template/auth/testing";
import { APP_LOCALES } from "@saas-template/i18n";

/** Any IANA name, old or modern (like the backend, which stores the modern one). */
function knownZone(zone: string): boolean {
  if (!zone.includes("/") && zone !== "UTC") return false;
  try {
    new Intl.DateTimeFormat("en", { timeZone: zone });
    return true;
  } catch {
    return false;
  }
}
import { type BillingCycle, getPlan, type PlanId, TRIAL_DAYS, TRIAL_PLAN } from "@saas-template/plans";
import { http, HttpResponse } from "msw";
import type { Profile, Billing, CheckoutOrder, CheckoutSession, FoundingOffer, PlanOrder, Subscription } from "../src/lib/api";

/** Fake Paddle discount id of the founding-member offer. */
export const FOUNDING_DISCOUNT_ID = "dsc_01fakefoundingmember000000";

/** Discount Codes the fake checkout knows, with the error it answers (null = valid). */
export const DISCOUNT_CODES: Record<string, (order: PlanOrder) => string | null> = {
  WELCOME20: () => null,
  OLDCODE: () => "discount_code_expired",
  USEDUP: () => "discount_code_used_up",
  ANNUALONLY: (order) => (order.cycle === "annual" ? null : "discount_code_not_applicable"),
};

const NO_FOUNDING: FoundingOffer = { available: false, percent_off: 40, member: false };

/** Fake Paddle customer portal session URL. */
export const PORTAL_URL = "https://sandbox-customer-portal.paddle.com/cpl_fake?token=pga_fake";

const DAY = 86_400;
/** 2026-12-26 00:00 UTC, the day the seeded Workspaces are created. */
const TRIAL_START = 1_798_243_200;

const snake = (id: string) => id.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

function entitlements(id: PlanId): Billing["entitlements"] {
  const { limits, features } = getPlan(id);
  return {
    limits: {
      projects: limits.projects,
      integrations: limits.integrations,
      metered_usage_usd: limits.meteredUsageUsd,
      history_days: limits.historyDays,
      ai_credits_per_month: limits.aiCreditsPerMonth,
      members: limits.members,
    },
    features: features.map(snake),
  };
}

const NOT_OVER: Billing["over_limit"] = {
  projects: false,
  integrations: false,
  metered_usage_usd: false,
  ai_credits_per_month: false,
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
    usage: { period: "2026-12", projects: 0, integrations: 0, metered_usage_usd: 0, ai_credits: 0, members: 1 },
    over_limit: NOT_OVER,
    any_over_limit: false,
    subscription: null,
    founding_offer: NO_FOUNDING,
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
    usage: { period: "2027-01", projects: 0, integrations: 0, metered_usage_usd: 0, ai_credits: 0, members: 1 },
  };
}

/** A Workspace on `plan` without trial. */
export function planBilling(workspaceId: string, plan: PlanId): Billing {
  return { ...trialBilling(workspaceId), plan, base_plan: plan, trial: null, entitlements: entitlements(plan) };
}

/** 2027-02-02 09:00 UTC, the end of the current paid period. */
export const PERIOD_END = 1_801_558_800;

/** A paid Subscription on `plan` (status active unless given), renewing on PERIOD_END. */
export function subscribedBilling(
  plan: PlanId,
  cycle: BillingCycle = "monthly",
  overrides: Partial<Subscription> = {},
): (workspaceId: string) => Billing {
  return (workspaceId) => {
    const subscription: Subscription = {
      plan,
      cycle,
      status: "active",
      projects: plan === "agency" ? 10 : 1,
      current_period_ends_at: PERIOD_END,
      cancel_at_period_end: false,
      ...overrides,
    };
    const access = ["trialing", "active", "past_due"].includes(subscription.status);
    const base = access ? plan : "free";
    return { ...planBilling(workspaceId, base), trial_ended_at: TRIAL_START, subscription };
  };
}

function priceItems({ plan, cycle, projects = 1 }: PlanOrder): CheckoutSession["items"] {
  const items = [{ price_id: `pri_${plan}_${cycle}`, quantity: 1 }];
  if (plan === "agency") {
    const extra = Math.max(0, Math.min(projects, 50) - 10);
    const bulk = Math.max(0, projects - 50);
    if (extra) items.push({ price_id: `pri_extra_${cycle}`, quantity: extra });
    if (bulk) items.push({ price_id: `pri_bulk_${cycle}`, quantity: bulk });
  }
  return items;
}

const PAID = ["starter", "pro", "agency"];

const error = (status: number, code: string) => HttpResponse.json({ code }, { status });

function decodeDevToken(header: string | null): TokenClaims | null {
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
  /** The `auth` API: codes, users, the refresh-cookie session. */
  readonly auth = new MockAuthApi();
  readonly profiles = new Map<string, Profile>();
  private readonly billings = new Map<string, Billing>();
  private billingFailure: { status: number; code: string } | null = null;
  /** Orders sent to POST /billing/checkout and POST /billing/subscription, in order. */
  readonly checkouts: CheckoutOrder[] = [];
  private foundingOffer: FoundingOffer = NO_FOUNDING;
  readonly planChanges: PlanOrder[] = [];

  /** Sets the billing state of `email`'s Workspace (default: `trialBilling`). */
  setBilling(email: string, billing: (workspaceId: string) => Billing): void {
    const profile = this.profile(email);
    if (!profile) throw new Error(`seed ${email} first`);
    this.billings.set(profile.workspace.id, billing(profile.workspace.id));
  }

  /** Sets the founding-member offer every GET /billing reports (default: not available). */
  setFoundingOffer(offer: Partial<FoundingOffer>): void {
    this.foundingOffer = { ...NO_FOUNDING, ...offer };
  }

  /** Makes every GET /billing fail (e.g. 500 `generic`, 0 = network error); `null` heals it. */
  failBilling(status: number | null = 500, code = "generic"): void {
    this.billingFailure = status === null ? null : { status, code };
  }

  /** Pre-creates an profile (e.g. an already onboarded user) with its login user. */
  seed(email: string, overrides: { onboarded?: boolean; language?: Profile["user"]["language"] } = {}): Profile {
    const user = this.auth.seedUser(email);
    const profile = this.provision(user.id, email, false);
    profile.workspace.onboarding_completed = overrides.onboarded ?? true;
    profile.user.language = overrides.language ?? null;
    return profile;
  }

  profile(email: string): Profile | undefined {
    return this.profiles.get(email.toLowerCase());
  }

  private provision(sub: string, email: string, admin: boolean): Profile {
    const key = email.toLowerCase();
    let profile = this.profiles.get(key);
    if (!profile) {
      profile = {
        user: { id: sub, email: key, language: null, is_admin: admin },
        member: { role: "owner" },
        workspace: {
          id: `ws_${this.profiles.size + 1}`,
          timezone: "UTC",
          currency: "USD",
          onboarding_completed: false,
          created_at: 1798300000,
        },
      };
      this.profiles.set(key, profile);
    }
    return profile;
  }

  private authed(request: Request): Profile | Response {
    const header = request.headers.get("authorization");
    const claims = this.auth.claims(header) ?? decodeDevToken(header);
    if (claims === "invalid" || !claims?.email) return error(401, "unauthorized");
    if (isDisposable(claims.email)) return error(403, "disposable_email");
    return this.provision(claims.sub, claims.email, claims.role === "admin");
  }

  handlers() {
    return [
      ...this.auth.handlers(),
      http.get("*/workspace", ({ request }) => {
        const profile = this.authed(request);
        return profile instanceof Response ? profile : HttpResponse.json(profile);
      }),
      http.patch("*/workspace", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const body = (await request.json()) as Record<string, unknown>;
        if (body.timezone !== undefined && !knownZone(String(body.timezone))) return error(422, "invalid_timezone");
        if (body.currency !== undefined && !/^[A-Za-z]{3}$/.test(String(body.currency)))
          return error(422, "invalid_currency");
        if (body.timezone !== undefined) profile.workspace.timezone = String(body.timezone);
        if (body.currency !== undefined) profile.workspace.currency = String(body.currency).toUpperCase();
        if (body.onboarding_completed !== undefined)
          profile.workspace.onboarding_completed = Boolean(body.onboarding_completed);
        return HttpResponse.json(profile);
      }),
      http.patch("*/workspace/me", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const { language } = (await request.json()) as { language: string };
        const locale = APP_LOCALES.find((l) => l === language);
        if (!locale) return error(422, "invalid_language");
        profile.user.language = locale;
        return HttpResponse.json(profile);
      }),
      http.get("*/billing", ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (this.billingFailure) {
          if (this.billingFailure.status === 0) return HttpResponse.error();
          return error(this.billingFailure.status, this.billingFailure.code);
        }
        const id = profile.workspace.id;
        const billing = this.billings.get(id) ?? trialBilling(id);
        return HttpResponse.json({ ...billing, founding_offer: this.foundingOffer });
      }),
      http.post("*/billing/checkout", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const order = (await request.json()) as CheckoutOrder;
        if (!PAID.includes(order.plan)) return error(422, "invalid_plan");
        if (order.plan === "agency" && (order.projects ?? 10) < 10) return error(422, "invalid_quantity");
        const id = profile.workspace.id;
        const sub = this.billings.get(id)?.subscription;
        if (sub && sub.status !== "canceled" && sub.status !== "paused") return error(409, "subscription_exists");
        const code = order.discount_code ?? null;
        if (code !== null) {
          const check = DISCOUNT_CODES[code];
          const refused = check ? check(order) : "discount_code_invalid";
          if (refused) return error(422, refused);
        }
        this.checkouts.push(order);
        const founding = code === null && order.cycle === "annual" && this.foundingOffer.available;
        const session: CheckoutSession = {
          items: priceItems(order),
          custom_data: { workspace_id: id, workspace_token: `v1.fake-${id}` },
          customer: { email: profile.user.email },
          discount_code: code,
          discount_id: founding ? FOUNDING_DISCOUNT_ID : null,
          locale: ({ en: "en", "es-419": "es", "pt-BR": "pt-BR", "zh-CN": "zh-Hans" } as Record<string, string>)[order.locale] ?? null,
          success_url: `http://localhost:4310/${order.locale}/plan/?checkout=success`,
        };
        return HttpResponse.json(session);
      }),
      http.post("*/billing/subscription", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const order = (await request.json()) as PlanOrder;
        const id = profile.workspace.id;
        const current = this.billings.get(id);
        const sub = current?.subscription;
        if (!current || !sub || sub.status === "canceled") return error(409, "no_subscription");
        this.planChanges.push(order);
        const next = subscribedBilling(order.plan, order.cycle, { ...sub, plan: order.plan, cycle: order.cycle, projects: order.projects ?? 1 })(id);
        this.billings.set(id, next);
        return HttpResponse.json(next);
      }),
      http.post("*/billing/portal", ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.billings.get(profile.workspace.id)?.subscription) return error(404, "no_subscription");
        return HttpResponse.json({ url: PORTAL_URL });
      }),
    ];
  }
}
