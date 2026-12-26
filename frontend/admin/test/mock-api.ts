// In-memory fake of the `admin` and `auth` APIs as MSW handlers, shared by
// Vitest (msw/node) and Playwright (@msw/playwright). Mirrors the backend
// contract: every admin route needs a token with role admin (401 / 403
// otherwise), lists are `{items, next_cursor}`, search = exact user id or
// email prefix, errors {"code"}. Login: @waba/auth/testing (email code,
// refresh cookie as mock state); dev tokens work too (dev mode).
// Also fakes the operator tools (flags, audit, health) and the `billing`
// admin routes (Plan overrides) with the same rules as the backend.
import { MockAuthApi, type TokenClaims } from "@waba/auth/testing";
import { http, HttpResponse } from "msw";
import type {
  AuditEntry,
  Entitlements,
  Flag,
  Health,
  LimitName,
  Membership,
  Override,
  PlanId,
  PlanView,
  UserRow,
  WorkspaceRow,
} from "../src/lib/api";

// Values copied from src/lib/api.ts: Playwright cannot import that module (Vite env).
const FLAG_NAME = /^[a-z][a-z0-9_.-]{0,63}$/;
const LIMIT_NAMES = ["wabas", "phone_numbers", "monitored_spend_usd", "history_days", "llm_lints_per_month", "members"];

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
  /** Clock of the fake (Unix seconds), moves 60 s per change. */
  now = 1798800000;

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
  seed(email: string, options: { onboarded?: boolean; language?: string | null } = {}): WorkspaceRow {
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
    return [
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

  handlers() {
    return [
      ...this.auth.handlers(),
      ...this.billingHandlers(),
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
          aws_free_tier: { status: "not_connected", services: [] },
        } satisfies Health);
      }),
    ];
  }
}
