// In-memory fake of the `admin` and `auth` APIs as MSW handlers, shared by
// Vitest (msw/node) and Playwright (@msw/playwright). Mirrors the backend
// contract: every admin route needs a token with role admin (401 / 403
// otherwise), lists are `{items, next_cursor}`, search = exact user id or
// email prefix, errors {"code"}. Login: @waba/auth/testing (email code,
// refresh cookie as mock state); dev tokens work too (dev mode).
// Also fakes the operator tools (flags, audit, health) and the `billing`
// admin routes (Plan overrides, Discount Codes saved in a fake Paddle, the
// founding-member offer) with the same rules as the backend, and the
// `templates` admin routes (Lint rules per language, a few seeded per language).
import { MockAuthApi, type TokenClaims } from "@waba/auth/testing";
import { http, HttpResponse } from "msw";
import type {
  AuditEntry,
  Discount,
  DiscountInput,
  FoundingOffer,
  Entitlements,
  Flag,
  Health,
  LimitName,
  LintLanguage,
  LintRule,
  LintRuleInput,
  Membership,
  Override,
  PlanId,
  PlanView,
  UserRow,
  WorkspaceRow,
} from "../src/lib/api";

// Values copied from src/lib/api.ts: Playwright cannot import that module (Vite env).
const FLAG_NAME = /^[a-z][a-z0-9_.-]{0,63}$/;
const DISCOUNT_CODE = /^[A-Za-z0-9]{1,32}$/;
const DISCOUNT_PLANS = ["starter", "pro", "agency"];
const CYCLES = ["monthly", "annual"];
const LIMIT_NAMES = ["wabas", "phone_numbers", "monitored_spend_usd", "history_days", "llm_lints_per_month", "members"];
const LINT_LANGUAGES = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"];
const RULE_ID = /^[a-z0-9][a-z0-9-]{0,47}$/;
const RULE_KINDS = ["phrase", "pattern", "emoji", "url", "variable_sample"];
const KINDS_WITH_TERMS = ["phrase", "pattern", "url"];

/** A few default rules per language, like the backend seed (subset). */
const SEED_TERMS: Record<string, { promotion: string[]; urgency: string[] }> = {
  en: { promotion: ["special offer", "flash sale"], urgency: ["limited time", "last chance"] },
  "es-419": { promotion: ["oferta especial", "promoción"], urgency: ["por tiempo limitado", "solo hoy"] },
  "pt-BR": { promotion: ["oferta especial", "promoção"], urgency: ["por tempo limitado", "só hoje"] },
  id: { promotion: ["penawaran spesial", "promo"], urgency: ["waktu terbatas", "hanya hari ini"] },
  "zh-CN": { promotion: ["特惠", "促销"], urgency: ["限时", "仅限今天"] },
  vi: { promotion: ["khuyến mãi", "ưu đãi đặc biệt"], urgency: ["thời gian có hạn", "chỉ hôm nay"] },
};

function seedRules(language: string): LintRule[] {
  const terms = SEED_TERMS[language]!;
  const base = { language: language as LintLanguage, enabled: true, threshold: 0, note: null, updated_at: 0, updated_by: null };
  return [
    { ...base, id: "promotion", kind: "phrase", signal: "promotion", severity: "high", terms: terms.promotion, rewrite: "State only the order fact." },
    { ...base, id: "urgency", kind: "phrase", signal: "urgency", severity: "high", terms: terms.urgency, rewrite: "Remove the time pressure." },
    { ...base, id: "emoji", kind: "emoji", signal: "emoji", severity: "low", terms: [], threshold: 1, rewrite: "Use one emoji at most." },
  ];
}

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

/** `YYYY-MM-DD` of `i` days before 2027-01-05 (the fake's today). */
const dayBefore = (i: number) => new Date(Date.UTC(2027, 0, 5 - i)).toISOString().slice(0, 10);

const limits = (w: number, p: number | "unlimited", s: number, h: number, l: number, m: number) => ({
  wabas: w,
  phone_numbers: p,
  monitored_spend_usd: s,
  history_days: h,
  llm_lints_per_month: l,
  members: m,
});

/** Subset of the Plan catalog the fake needs (values as in `@waba/plans`). */
const PLAN_ENTITLEMENTS: Partial<Record<PlanId, Entitlements>> = {
  free: { limits: limits(1, 1, 300, 7, 0, 1), features: ["reclassification_alerts", "quality_alerts", "lint"] },
  starter: {
    limits: limits(1, 2, 2000, 90, 20, 1),
    features: ["reclassification_alerts", "quality_alerts", "lint", "spend_tracking", "budget_alerts", "frequency_cap_alerts", "llm_lint", "all_channels"],
  },
  pro: {
    limits: limits(3, 10, 10000, 365, 150, 3),
    features: [
      "reclassification_alerts",
      "quality_alerts",
      "lint",
      "spend_tracking",
      "budget_alerts",
      "frequency_cap_alerts",
      "llm_lint",
      "all_channels",
      "action_webhook",
      "appeal_pack",
      "bsp_reconciliation",
    ],
  },
  agency: {
    limits: limits(10, "unlimited", 75000, 365, 600, 10),
    features: [
      "reclassification_alerts",
      "quality_alerts",
      "lint",
      "spend_tracking",
      "budget_alerts",
      "frequency_cap_alerts",
      "llm_lint",
      "all_channels",
      "action_webhook",
      "appeal_pack",
      "bsp_reconciliation",
      "client_workspaces",
      "white_label_reports",
    ],
  },
};

/** Opaque cursor: base64 of the next offset. */
const encodeCursor = (offset: number) => btoa(`o${offset}`);
const decodeCursor = (cursor: string): number | null => {
  try {
    const raw = atob(cursor);
    return raw.startsWith("o") ? Number(raw.slice(1)) : null;
  } catch {
    return null;
  }
};

export class MockApi {
  /** The `auth` API: codes, users with roles, the refresh-cookie session. */
  readonly auth = new MockAuthApi();
  readonly workspaces: WorkspaceRow[] = [];
  readonly users: UserRow[] = [];
  /** Every request path + query the fake saw (for asserting on search). */
  readonly requests: string[] = [];
  /** Flag values: name -> scope ("global" | workspace id) -> enabled. */
  readonly flags = new Map<string, Map<string, boolean>>();
  /** Audit entries, oldest first. */
  readonly audit: AuditEntry[] = [];
  /** Health counters per day, newest day first. */
  health: Health["days"] = [];
  /** Plan state per Workspace id (only Workspaces with a Plan). */
  readonly plans = new Map<string, { plan: PlanId; overrides: Override[] }>();
  /** Discount Codes in the fake Paddle, oldest first (listed newest first). */
  readonly discounts: Discount[] = [];
  /** Founding-member offer: `null` until set up. */
  founding: { discount_id: string; claimed: number } | null = null;
  /** Clock of the fake (Unix seconds), moves 60 s per change. */
  now = 1798800000;
  /** Lint rules per language (`templates`), seeded on first read like the backend. */
  readonly lintRules = new Map<string, LintRule[]>();

  /** Rules of a language, seeded with a few defaults the first time. */
  rulesOf(language: string): LintRule[] {
    let rules = this.lintRules.get(language);
    if (!rules) {
      rules = seedRules(language);
      this.lintRules.set(language, rules);
    }
    return rules;
  }

  /** Adds a Discount Code as if created earlier (20% off, all Plans, active). */
  seedDiscount(code: string, overrides: Partial<Discount> = {}): Discount {
    const d: Discount = {
      id: `dsc_fake${String(this.discounts.length + 1).padStart(3, "0")}`,
      code,
      description: null,
      kind: "percentage",
      percent: 20,
      amount_cents: null,
      currency: null,
      plans: [],
      expires_at: null,
      usage_limit: null,
      times_used: 0,
      recur: false,
      recurring_intervals: null,
      regions_note: null,
      status: "active",
      created_at: this.now,
      updated_at: this.now,
      created_by: { id: "user_op", email: "op@watchdog.example" },
      ...overrides,
    };
    this.discounts.push(d);
    return d;
  }

  private foundingJson(): FoundingOffer {
    const claimed = this.founding?.claimed ?? 0;
    return {
      set_up: this.founding !== null,
      discount_id: this.founding?.discount_id ?? null,
      percent_off: 40,
      limit: 100,
      claimed,
      remaining: Math.max(0, 100 - claimed),
    };
  }

  /** Validates a create/edit body like the backend; returns an error code or the fields. */
  private discountFields(body: DiscountInput | null): string | Omit<Discount, "id" | "status" | "times_used" | "created_at" | "updated_at" | "created_by"> {
    if (!body || typeof body.code !== "string" || !Array.isArray(body.plans) || typeof body.recur !== "boolean") return "invalid_discount";
    const code = body.code.trim().toUpperCase();
    if (!DISCOUNT_CODE.test(code)) return "invalid_code";
    if ((body.description ?? "").length > 500 || (body.regions_note ?? "").length > 200) return "invalid_discount";
    if (body.kind === "percentage") {
      if (!Number.isInteger(body.percent) || body.percent! < 1 || body.percent! > 100) return "invalid_amount";
    } else if (body.kind === "flat") {
      if (!Number.isInteger(body.amount_cents) || body.amount_cents! < 1) return "invalid_amount";
    } else return "invalid_discount";
    if (body.plans.some((p) => !DISCOUNT_PLANS.includes(p.plan) || !CYCLES.includes(p.cycle))) return "invalid_plans";
    if (body.usage_limit != null && (!Number.isInteger(body.usage_limit) || body.usage_limit < 1)) return "invalid_usage_limit";
    if (body.expires_at != null && body.expires_at <= this.now) return "invalid_expiry";
    if ((body.reason ?? "").length > 500) return "reason_too_long";
    return {
      code,
      description: body.description?.trim() || null,
      kind: body.kind,
      percent: body.kind === "percentage" ? body.percent! : null,
      amount_cents: body.kind === "flat" ? body.amount_cents! : null,
      currency: body.kind === "flat" ? "USD" : null,
      plans: body.plans,
      expires_at: body.expires_at ?? null,
      usage_limit: body.usage_limit ?? null,
      recur: body.recur,
      recurring_intervals: body.recur ? (body.recurring_intervals ?? null) : null,
      regions_note: body.regions_note?.trim() || null,
    };
  }

  /** Gives a seeded Workspace a Plan (`pro` trial by default). */
  seedPlan(workspaceId: string, plan: PlanId = "pro") {
    this.plans.set(workspaceId, { plan, overrides: [] });
  }

  private record(e: Omit<AuditEntry, "id" | "at">) {
    this.now += 60;
    this.audit.push({ ...e, id: `a${this.audit.length + 1}`, at: this.now });
  }

  private flagJson(name: string): Flag {
    const values = this.flags.get(name) ?? new Map<string, boolean>();
    const meta = { updated_at: this.now, updated_by: "user_op" };
    const g = values.get("global");
    return {
      name,
      global: g === undefined ? null : { enabled: g, ...meta },
      workspaces: [...values.entries()]
        .filter(([scope]) => scope !== "global")
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([workspace_id, enabled]) => ({ workspace_id, enabled, ...meta })),
    };
  }

  private planView(workspaceId: string): PlanView {
    const state = this.plans.get(workspaceId)!;
    const planOverride = state.overrides.find((o) => o.target === "plan");
    const plan = (planOverride?.value as PlanId | undefined) ?? state.plan;
    const base = PLAN_ENTITLEMENTS[plan] ?? PLAN_ENTITLEMENTS.free!;
    const entitlements: Entitlements = { limits: { ...base.limits }, features: [...base.features] };
    for (const o of state.overrides) {
      if (o.target.startsWith("limit.")) entitlements.limits[o.target.slice(6) as LimitName] = o.value as number;
      if (o.target.startsWith("feature.")) {
        const f = o.target.slice(8);
        entitlements.features = entitlements.features.filter((x) => x !== f);
        if (o.value === true) entitlements.features.push(f);
      }
    }
    return {
      workspace_id: workspaceId,
      plan,
      base_plan: "free",
      trial: state.plan === "pro" ? { plan: "pro", started_at: 1798300000, ends_at: 1799500000, days_left: 9 } : null,
      trial_ended_at: null,
      entitlements,
      plan_entitlements: base,
      overrides: state.overrides,
    };
  }

  /** Adds one signed-up user with their Workspace (`n` orders `created_at`). */
  seed(
    email: string,
    options: { onboarded?: boolean; language?: string | null; plan?: PlanId; trialEndsAt?: number } = {},
  ): WorkspaceRow {
    const n = this.users.length + 1;
    const created_at = 1798300000 + n * 3600;
    // Internal user ids are UUIDs.
    const id = `9a7c0000-0000-4000-8000-${String(n).padStart(12, "0")}`;
    const ws: WorkspaceRow = {
      id: `ws_${String(n).padStart(3, "0")}`,
      owner: { id, email: email.toLowerCase() },
      onboarding: options.onboarded === false ? "pending" : "completed",
      timezone: "Asia/Ho_Chi_Minh",
      currency: "USD",
      created_at,
      plan: options.plan ?? "free",
      trial_ends_at: options.trialEndsAt ?? null,
    };
    this.workspaces.push(ws);
    this.users.push({
      id,
      email: email.toLowerCase(),
      language: options.language ?? null,
      workspace_id: ws.id,
      created_at,
    });
    return ws;
  }

  /** `count` users named user<n>@acme.example. */
  seedMany(count: number) {
    for (let i = 1; i <= count; i++) this.seed(`user${String(i).padStart(2, "0")}@acme.example`);
  }

  private membership(ws: WorkspaceRow): Membership {
    return { workspace_id: ws.id, user_id: ws.owner.id, email: ws.owner.email, role: "owner", joined_at: ws.created_at };
  }

  private claims(request: Request): TokenClaims | null {
    const header = request.headers.get("authorization");
    const claims = this.auth.claims(header) ?? decodeDevToken(header);
    return claims === "invalid" ? null : claims;
  }

  private guard(request: Request): Response | null {
    this.requests.push(new URL(request.url).pathname + new URL(request.url).search);
    const claims = this.claims(request);
    if (!claims?.email) return error(401, "unauthorized");
    if (claims.role !== "admin") return error(403, "forbidden");
    // Admin APIs need a second factor (dev tokens carry no `amr`: dev mode bypasses it).
    if (claims.amr && !claims.amr.includes("otp")) {
      return error(403, claims.mfa_enrolled ? "mfa_required" : "mfa_enrollment_required");
    }
    return null;
  }

  private page<T>(request: Request, items: T[]): Response {
    const url = new URL(request.url);
    const limit = Number(url.searchParams.get("limit") ?? "25");
    const cursor = url.searchParams.get("cursor");
    const offset = cursor ? decodeCursor(cursor) : 0;
    if (offset === null || Number.isNaN(offset) || !(limit >= 1 && limit <= 100)) return error(400, "invalid_query");
    const slice = items.slice(offset, offset + limit);
    const next = offset + limit < items.length ? encodeCursor(offset + limit) : null;
    return HttpResponse.json({ items: slice, next_cursor: next });
  }

  // `billing` admin routes. Listed first: the `admin/workspaces/:id` pattern also matches their paths.
  private billingHandlers() {
    const op = { id: "user_op", email: "op@watchdog.example" };
    const readBody = async <T,>(request: Request): Promise<T | null> => {
      try {
        return (await request.json()) as T;
      } catch {
        return null;
      }
    };
    return [
      http.get("*/billing/admin/discounts", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        return this.page(request, [...this.discounts].reverse());
      }),
      http.get("*/billing/admin/discounts/:id", ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const d = this.discounts.find((x) => x.id === params.id);
        return d ? HttpResponse.json(d) : error(404, "not_found");
      }),
      http.post("*/billing/admin/discounts", async ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const body = await readBody<DiscountInput>(request);
        const fields = this.discountFields(body);
        if (typeof fields === "string") return error(400, fields);
        if (this.discounts.some((x) => x.code === fields.code)) return error(409, "code_exists");
        this.now += 60;
        const d = this.seedDiscount(fields.code, { ...fields, created_by: op });
        this.record({ actor: op, action: "billing.discount.created", target: `discount.${d.code}`, workspace_id: null, before: null, after: fields, reason: body?.reason?.trim() || null });
        return HttpResponse.json(d, { status: 201 });
      }),
      http.put("*/billing/admin/discounts/:id", async ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const d = this.discounts.find((x) => x.id === params.id);
        if (!d) return error(404, "not_found");
        const body = await readBody<DiscountInput>(request);
        const fields = this.discountFields(body);
        if (typeof fields === "string") return error(400, fields);
        if (this.discounts.some((x) => x.code === fields.code && x.id !== d.id)) return error(409, "code_exists");
        const before = { ...d };
        this.now += 60;
        Object.assign(d, fields, { updated_at: this.now });
        this.record({ actor: op, action: "billing.discount.updated", target: `discount.${d.code}`, workspace_id: null, before, after: fields, reason: body?.reason?.trim() || null });
        return HttpResponse.json(d);
      }),
      http.post("*/billing/admin/discounts/:id/expire", async ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const d = this.discounts.find((x) => x.id === params.id);
        if (!d) return error(404, "not_found");
        const body = await readBody<{ reason?: string }>(request);
        if (d.status !== "expired") {
          this.now += 60;
          d.status = "expired";
          d.updated_at = this.now;
          this.record({ actor: op, action: "billing.discount.expired", target: `discount.${d.code}`, workspace_id: null, before: { status: "active" }, after: { status: "expired" }, reason: body?.reason?.trim() || null });
        }
        return HttpResponse.json(d);
      }),
      http.get("*/billing/admin/founding", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        return HttpResponse.json(this.foundingJson());
      }),
      http.post("*/billing/admin/founding", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        if (!this.founding) {
          this.founding = { discount_id: "dsc_fakefounding000", claimed: 0 };
          this.record({ actor: op, action: "billing.founding.set_up", target: "founding", workspace_id: null, before: null, after: { discount_id: this.founding.discount_id }, reason: null });
        }
        return HttpResponse.json(this.foundingJson());
      }),
      http.get("*/billing/admin/workspaces/:id", ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const id = String(params.id);
        if (!this.plans.has(id)) return error(404, "not_found");
        return HttpResponse.json(this.planView(id));
      }),
      http.post("*/billing/admin/workspaces/:id/overrides", async ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const id = String(params.id);
        const state = this.plans.get(id);
        if (!state) return error(404, "not_found");
        const body = (await request.json()) as { target: string; value: Override["value"] | null; reason?: string; expires_at?: number | null };
        if (!body.reason?.trim()) return error(400, "reason_required");
        const validTarget =
          body.target === "plan" ||
          (body.target.startsWith("limit.") && (LIMIT_NAMES as readonly string[]).includes(body.target.slice(6))) ||
          body.target.startsWith("feature.");
        if (!validTarget) return error(400, "invalid_override");
        if (body.expires_at && body.expires_at <= this.now) return error(400, "invalid_expiry");
        const before = state.overrides.find((o) => o.target === body.target) ?? null;
        state.overrides = state.overrides.filter((o) => o.target !== body.target);
        const audited = (o: Override | null) => (o ? { value: o.value, expires_at: o.expires_at } : null);
        if (body.value !== null) {
          const o: Override = {
            target: body.target,
            value: body.value,
            reason: body.reason.trim(),
            set_by: { id: "user_op", email: "op@watchdog.example" },
            set_at: this.now,
            expires_at: body.expires_at ?? null,
          };
          state.overrides.push(o);
          this.record({
            actor: o.set_by,
            action: "billing.override.set",
            target: o.target,
            workspace_id: id,
            before: audited(before),
            after: audited(o),
            reason: o.reason,
          });
        } else if (before) {
          this.record({
            actor: { id: "user_op", email: "op@watchdog.example" },
            action: "billing.override.cleared",
            target: body.target,
            workspace_id: id,
            before: audited(before),
            after: null,
            reason: body.reason.trim(),
          });
        }
        return HttpResponse.json(this.planView(id));
      }),
    ];
  }

  // `templates` admin routes: Lint rules per language (same validation codes as the backend).
  private lintRuleHandlers() {
    const op = { id: "user_op", email: "op@watchdog.example" };
    return [
      http.get("*/templates/admin/lint-rules", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const language = new URL(request.url).searchParams.get("language") ?? "";
        if (!LINT_LANGUAGES.includes(language)) return error(422, "lint_language_unsupported");
        const items = [...this.rulesOf(language)].sort((a, b) => a.id.localeCompare(b.id));
        return HttpResponse.json({ language, items });
      }),
      http.put("*/templates/admin/lint-rules/:language/:id", async ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const language = String(params.language);
        const id = String(params.id);
        let body: LintRuleInput;
        try {
          body = (await request.json()) as LintRuleInput;
        } catch {
          return error(400, "invalid_body");
        }
        if (!LINT_LANGUAGES.includes(language)) return error(422, "lint_language_unsupported");
        if (!RULE_ID.test(id)) return error(422, "lint_rule_invalid_id");
        if (!RULE_KINDS.includes(body.kind)) return error(400, "invalid_body");
        const terms = (body.terms ?? []).map((term) => term.trim());
        if (terms.some((term) => !term) || (KINDS_WITH_TERMS.includes(body.kind) && terms.length === 0))
          return error(422, "lint_rule_invalid_terms");
        if (body.kind === "pattern") {
          for (const term of terms) {
            try {
              if (new RegExp(term).test("")) return error(422, "lint_rule_invalid_pattern");
            } catch {
              return error(422, "lint_rule_invalid_pattern");
            }
          }
        }
        if (!body.rewrite?.trim() || body.rewrite.length > 500) return error(422, "lint_rule_invalid_rewrite");
        if (!(body.threshold >= 0 && body.threshold <= 20)) return error(422, "lint_rule_invalid_threshold");
        const rules = this.rulesOf(language);
        const before = rules.find((r) => r.id === id) ?? null;
        this.now += 60;
        const rule: LintRule = {
          id,
          language: language as LintLanguage,
          kind: body.kind,
          signal: body.signal,
          severity: body.severity,
          enabled: body.enabled,
          terms,
          threshold: body.threshold,
          rewrite: body.rewrite.trim(),
          note: body.note?.trim() || null,
          updated_at: this.now,
          updated_by: op.email,
        };
        this.lintRules.set(language, [...rules.filter((r) => r.id !== id), rule]);
        this.record({ actor: op, action: "lint_rule.set", target: `lint_rule.${language}.${id}`, workspace_id: null, before, after: rule, reason: body.reason?.trim() || null });
        return HttpResponse.json(rule);
      }),
      http.delete("*/templates/admin/lint-rules/:language/:id", ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const language = String(params.language);
        const id = String(params.id);
        if (!LINT_LANGUAGES.includes(language)) return error(422, "lint_language_unsupported");
        const rules = this.rulesOf(language);
        const before = rules.find((r) => r.id === id);
        if (!before) return error(404, "lint_rule_not_found");
        this.lintRules.set(language, rules.filter((r) => r.id !== id));
        const reason = new URL(request.url).searchParams.get("reason")?.trim() || null;
        this.record({ actor: op, action: "lint_rule.delete", target: `lint_rule.${language}.${id}`, workspace_id: null, before, after: null, reason });
        return new HttpResponse(null, { status: 204 });
      }),
    ];
  }

  handlers() {
    return [
      ...this.auth.handlers(),
      ...this.billingHandlers(),
      ...this.lintRuleHandlers(),
      http.get("*/admin/me", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const claims = this.claims(request)!;
        return HttpResponse.json({ id: claims.sub, email: claims.email });
      }),
      http.get("*/admin/workspaces", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const q = (new URL(request.url).searchParams.get("q") ?? "").trim().toLowerCase();
        const newest = [...this.workspaces].sort((a, b) => b.created_at - a.created_at);
        const found = !q
          ? newest
          : q.startsWith("ws_")
            ? newest.filter((w) => w.id === q)
            : newest
                .filter((w) => w.owner.email?.startsWith(q))
                .sort((a, b) => (a.owner.email ?? "").localeCompare(b.owner.email ?? ""));
        return this.page(request, found);
      }),
      http.get("*/admin/workspaces/:id", ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const ws = this.workspaces.find((w) => w.id === params.id);
        if (!ws) return error(404, "not_found");
        return HttpResponse.json({ workspace: ws, members: [this.membership(ws)] });
      }),
      http.get("*/admin/users", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const q = (new URL(request.url).searchParams.get("q") ?? "").trim().toLowerCase();
        const byEmail = [...this.users].sort((a, b) => a.email.localeCompare(b.email));
        const byId = q && !q.includes("@") ? byEmail.filter((u) => u.id === q) : [];
        const found = byId.length ? byId : byEmail.filter((u) => u.email.startsWith(q));
        return this.page(request, found);
      }),
      http.get("*/admin/users/:id", ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const user = this.users.find((u) => u.id === params.id);
        if (!user) return error(404, "not_found");
        const ws = this.workspaces.find((w) => w.id === user.workspace_id)!;
        return HttpResponse.json({ user, memberships: [this.membership(ws)] });
      }),
      http.get("*/admin/flags", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const names = [...this.flags.keys()].filter((n) => this.flags.get(n)!.size > 0).sort();
        return HttpResponse.json({ items: names.map((n) => this.flagJson(n)) });
      }),
      http.put("*/admin/flags/:name", async ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const name = String(params.name);
        const body = (await request.json()) as { workspace_id?: string; enabled: boolean | null; reason?: string };
        if (!FLAG_NAME.test(name) || body.workspace_id === "") return error(400, "invalid_flag");
        const scope = body.workspace_id ?? "global";
        const values = this.flags.get(name) ?? new Map<string, boolean>();
        this.flags.set(name, values);
        const before = values.get(scope) ?? null;
        if (body.enabled === null) values.delete(scope);
        else values.set(scope, body.enabled);
        if (before !== null || body.enabled !== null) {
          this.record({
            actor: { id: "user_op", email: "op@watchdog.example" },
            action: body.enabled === null ? "flag.cleared" : "flag.set",
            target: `flag.${name}`,
            workspace_id: body.workspace_id ?? null,
            before,
            after: body.enabled,
            reason: body.reason ?? null,
          });
        }
        return HttpResponse.json(this.flagJson(name));
      }),
      http.get("*/admin/audit", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const ws = new URL(request.url).searchParams.get("workspace_id");
        const newest = [...this.audit].reverse().filter((e) => !ws || e.workspace_id === ws);
        return this.page(request, newest);
      }),
      http.get("*/admin/health", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const days = Number(new URL(request.url).searchParams.get("days") ?? "7");
        const known = ["delivery_failed", "dead_letter", "job_error", "poll_error", "event_error"];
        const seen = this.health.flatMap((d) => Object.keys(d.counters)).filter((c) => !known.includes(c));
        const list: Health["days"] = Array.from({ length: days }, (_, i) => this.health[i] ?? { day: dayBefore(i), counters: {} });
        return HttpResponse.json({
          days: list,
          counters: [...known, ...[...new Set(seen)].sort()],
          not_connected: ["dead_letter"],
          aws_free_tier: { status: "not_connected", services: [] },
        } satisfies Health);
      }),
    ];
  }
}
