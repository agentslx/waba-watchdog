// Client for the `admin` API (backend/features/admin; contract in
// .scratch/waba-watchdog-mvp/issues/08-admin-portal-shell.md, Comments) and
// the `billing` admin routes (Plan overrides; ticket 12, Discount Codes and the
// founding-member offer; ticket 11, Comments), the `spend` admin routes
// (Rate Card versions; ticket 28) and the `templates` admin routes (Lint
// rules per language, ticket 35) and the `alerts` admin routes (Alert
// threshold defaults and Playbook texts, ticket 40).
// Errors carry a stable `code` that the UI translates under `errors.*`.
import { createJsonApi, type Decoder, JsonApiError } from "@waba/auth";
import type { Auth } from "./auth/context";
import { accessLoginNeeded } from "./access";
import { config } from "./config";

export type Onboarding = "pending" | "completed";

export interface WorkspaceRow {
  id: string;
  owner: { id: string; email: string | null };
  onboarding: Onboarding;
  timezone: string;
  currency: string;
  created_at: number;
  /** Effective Plan (admin's copy of billing's `entitlements.changed`; `free` until the first). */
  plan: PlanId;
  /** Unix seconds; set while a trial runs. */
  trial_ends_at: number | null;
}

export interface UserRow {
  id: string;
  email: string;
  language: string | null;
  workspace_id: string;
  created_at: number;
}

export interface Membership {
  workspace_id: string;
  user_id: string;
  email: string | null;
  role: string;
  joined_at: number;
}

export interface WorkspaceDetail {
  workspace: WorkspaceRow;
  members: Membership[];
}

export interface UserDetail {
  user: UserRow;
  memberships: Membership[];
}

export interface List<T> {
  items: T[];
  next_cursor: string | null;
}

export interface ListParams {
  q?: string;
  cursor?: string | null;
  limit?: number;
}

export interface Me {
  id: string;
  email: string;
}

export const API_ERROR_CODES = [
  "unauthorized",
  "forbidden",
  "not_found",
  "invalid_query",
  "auth_unavailable",
  // Login (`auth` Lambda, @waba/auth).
  "invalid_body",
  "invalid_email",
  "disposable_email",
  "invalid_code",
  "code_expired",
  "too_many_attempts",
  "rate_limited",
  "session_expired",
  "csrf_rejected",
  // Two-factor authentication (admin guard + `auth` TOTP routes).
  "mfa_enrollment_required",
  "mfa_required",
  "mfa_expired",
  "mfa_already_enabled",
  "mfa_not_enabled",
  "mfa_enrollment_expired",
  "invalid_flag",
  "unknown_flag",
  "invalid_override",
  "reason_required",
  "reason_too_long",
  "invalid_expiry",
  // Discount Codes (`billing`). `invalid_code` (above) is also the Discount Code format error there.
  "invalid_discount",
  "invalid_amount",
  "invalid_plans",
  "invalid_usage_limit",
  "code_exists",
  "payments_unavailable",
  // Rate Card versions (`spend`). `invalid_rate_card` carries `line` and `problem` (RateCardCsvError).
  "invalid_effective_date",
  "invalid_rate_card",
  "version_exists",
  // Lint rules (`templates`).
  "lint_language_unsupported",
  "lint_rule_invalid_id",
  "lint_rule_invalid_terms",
  "lint_rule_invalid_pattern",
  "lint_rule_invalid_rewrite",
  "lint_rule_invalid_note",
  "lint_rule_invalid_threshold",
  "lint_rule_not_found",
  "lint_rule_conflict",
  // Alert thresholds and Playbooks (`alerts`).
  "threshold_not_found",
  "threshold_invalid_value",
  "playbook_not_found",
  "playbook_conflict",
  "playbook_unknown_locale",
  "playbook_unknown_step",
  "playbook_unknown_placeholder",
  "playbook_text_too_long",
  "playbook_text_invalid",
  // Cloudflare Access in front of the admin API (edge Worker).
  "access_required",
  "network",
  "generic",
] as const;
export type ApiErrorCode = (typeof API_ERROR_CODES)[number];

export class ApiError extends JsonApiError<ApiErrorCode> {}

const api = createJsonApi(API_ERROR_CODES, ApiError, {
  // The Cloudflare Access cookie of the API host (cross-origin).
  credentials: config.apiAccess ? "include" : undefined,
  // Behind Access an expired cookie shows up as a failed (redirected,
  // CORS-blocked) request: log in through Access once, else report it.
  onNetworkError: () => (config.apiAccess && accessLoginNeeded(config.apiUrl) ? "access_required" : undefined),
  onErrorCode: (code) => {
    if (code === "access_required" && config.apiAccess) accessLoginNeeded(config.apiUrl);
  },
});


/** Runs an API call with the session's access token (one refresh + retry on 401, then `unauthorized`). */
export const authorized: <T>(auth: Pick<Auth, "getToken">, call: (token: string) => Promise<T>) => Promise<T> = api.authorized;

const request = <T,>(base: string, method: "GET" | "PUT" | "POST" | "DELETE", path: string, token: string | null, body?: unknown, decode?: Decoder<T>) =>
  api.request<T>(`${base}${path}`, method, token, body, decode);

const get = <T,>(path: string, token: string | null) => request<T>(config.apiUrl, "GET", path, token);

function query({ q, cursor, limit }: ListParams): string {
  const params = new URLSearchParams();
  if (q?.trim()) params.set("q", q.trim());
  if (cursor) params.set("cursor", cursor);
  if (limit) params.set("limit", String(limit));
  const s = params.toString();
  return s ? `?${s}` : "";
}

export const PAGE_SIZE = 25;

export const getMe = (token: string | null) => get<Me>("/admin/me", token);

export const listWorkspaces = (token: string | null, params: ListParams) =>
  get<List<WorkspaceRow>>(`/admin/workspaces${query({ limit: PAGE_SIZE, ...params })}`, token);

export const getWorkspace = (token: string | null, id: string) =>
  get<WorkspaceDetail>(`/admin/workspaces/${encodeURIComponent(id)}`, token);

export const listUsers = (token: string | null, params: ListParams) =>
  get<List<UserRow>>(`/admin/users${query({ limit: PAGE_SIZE, ...params })}`, token);

export const getUser = (token: string | null, id: string) =>
  get<UserDetail>(`/admin/users/${encodeURIComponent(id)}`, token);

// ---- Feature flags, audit log, system health (`admin` Lambda) ----

export interface FlagValue {
  enabled: boolean;
  updated_at: number;
  updated_by: string;
}

/** One catalog flag (`GET /admin/flags`). Description: `flags.catalog.<name>`. */
export interface Flag {
  name: string;
  /** Value when no override is set. */
  default: boolean;
  /** `global`: one value for everyone; `workspace`: also per-Workspace overrides. */
  scope: "global" | "workspace";
  client_visible: boolean;
  /** Calls an LLM (off by default and on read errors). */
  costly: boolean;
  /** Value for a Workspace without its own override. */
  effective: boolean;
  global: FlagValue | null;
  workspaces: Array<FlagValue & { workspace_id: string }>;
}

export interface FlagChange {
  /** Omit for the global value. */
  workspace_id?: string;
  /** `null` clears the value. */
  enabled: boolean | null;
  /** Required (audit log). */
  reason: string;
}

export const listFlags = (token: string | null) => get<{ items: Flag[] }>("/admin/flags", token);

export const setFlag = (token: string | null, name: string, change: FlagChange) =>
  request<Flag>(config.apiUrl, "PUT", `/admin/flags/${encodeURIComponent(name)}`, token, change);

export interface AuditEntry {
  id: string;
  at: number;
  /** `id: "system"` for automatic changes (an override expiring). */
  actor: { id: string; email: string };
  /** `flag.set`, `flag.cleared`, `billing.override.set|cleared|expired`, ... */
  action: string;
  target: string;
  workspace_id: string | null;
  before: unknown;
  after: unknown;
  reason: string | null;
}

export const listAudit = (token: string | null, params: { workspace_id?: string; cursor?: string | null; limit?: number }) => {
  const search = new URLSearchParams();
  if (params.workspace_id) search.set("workspace_id", params.workspace_id);
  if (params.cursor) search.set("cursor", params.cursor);
  search.set("limit", String(params.limit ?? PAGE_SIZE));
  return get<List<AuditEntry>>(`/admin/audit?${search.toString()}`, token);
};

export interface Health {
  days: Array<{ day: string; counters: Record<string, number> }>;
  counters: string[];
  /** Known counters nothing feeds yet: shown as "not measured", not 0. */
  not_connected: string[];
  aws_free_tier: { status: "not_connected" | "connected"; services: unknown[] };
}

export const getHealth = (token: string | null, days = 7) => get<Health>(`/admin/health?days=${days}`, token);

// ---- Plan and Entitlement overrides (`billing` Lambda, billing owns Entitlements) ----

export const PLAN_IDS = ["free", "starter", "pro", "agency", "scale", "enterprise"] as const;
export type PlanId = (typeof PLAN_IDS)[number];

export const LIMIT_NAMES = [
  "wabas",
  "phone_numbers",
  "monitored_spend_usd",
  "history_days",
  "llm_lints_per_month",
  "members",
] as const;
export type LimitName = (typeof LIMIT_NAMES)[number];
export type LimitValue = number | "unlimited" | "custom";

/** Feature ids of the Plan catalog (`@waba/plans` FeatureId, snake_cased). */
export const FEATURE_IDS = [
  "reclassification_alerts",
  "quality_alerts",
  "spend_tracking",
  "budget_alerts",
  "frequency_cap_alerts",
  "lint",
  "llm_lint",
  "all_channels",
  "action_webhook",
  "appeal_pack",
  "bsp_reconciliation",
  "client_workspaces",
  "white_label_reports",
  "custom_rules",
  "sso",
  "sla",
] as const;

export interface Entitlements {
  limits: Record<LimitName, LimitValue>;
  features: string[];
}

export interface Override {
  /** `plan`, `limit.<name>`, `feature.<id>`. */
  target: string;
  value: PlanId | LimitValue | boolean;
  reason: string;
  set_by: { id: string; email: string };
  set_at: number;
  expires_at: number | null;
}

export interface PlanView {
  workspace_id: string;
  plan: PlanId;
  base_plan: PlanId;
  trial: { plan: PlanId; started_at: number; ends_at: number; days_left: number } | null;
  trial_ended_at: number | null;
  entitlements: Entitlements;
  plan_entitlements: Entitlements;
  overrides: Override[];
}

export interface OverrideChange {
  target: string;
  /** `null` clears the override. */
  value: PlanId | LimitValue | boolean | null;
  reason: string;
  expires_at?: number | null;
}

export const getPlan = (token: string | null, workspaceId: string) =>
  request<PlanView>(config.billingApiUrl, "GET", `/billing/admin/workspaces/${encodeURIComponent(workspaceId)}`, token);

export const setOverride = (token: string | null, workspaceId: string, change: OverrideChange) =>
  request<PlanView>(
    config.billingApiUrl,
    "POST",
    `/billing/admin/workspaces/${encodeURIComponent(workspaceId)}/overrides`,
    token,
    change,
  );

// ---- Discount Codes and the founding-member offer (`billing` Lambda, saved in Paddle) ----

export const DISCOUNT_PLANS = ["starter", "pro", "agency"] as const;
export type DiscountPlan = (typeof DISCOUNT_PLANS)[number];
export const BILLING_CYCLES = ["monthly", "annual"] as const;
export type BillingCycle = (typeof BILLING_CYCLES)[number];

/** Paddle code rule: letters and digits, at most 32 (not case-sensitive). */
export const DISCOUNT_CODE = /^[A-Za-z0-9]{1,32}$/;

export interface PlanCycle {
  plan: DiscountPlan;
  cycle: BillingCycle;
}

export type DiscountKind = "percentage" | "flat";
export type DiscountStatus = "active" | "expired" | "used_up";

export interface Discount {
  id: string;
  code: string;
  description: string | null;
  kind: DiscountKind;
  /** Whole percent (percentage codes). */
  percent: number | null;
  /** USD cents (flat codes). */
  amount_cents: number | null;
  currency: "USD" | null;
  /** Empty = every Plan and billing period. */
  plans: PlanCycle[];
  expires_at: number | null;
  usage_limit: number | null;
  times_used: number;
  /** false = first payment only. */
  recur: boolean;
  /** With `recur`: number of billing periods; null = every renewal. */
  recurring_intervals: number | null;
  /** Internal note: Paddle cannot restrict a code by region. */
  regions_note: string | null;
  status: DiscountStatus;
  created_at: number;
  updated_at: number;
  created_by: { id: string; email: string } | null;
}

export interface DiscountInput {
  code: string;
  description?: string | null;
  kind: DiscountKind;
  percent?: number;
  amount_cents?: number;
  plans: PlanCycle[];
  expires_at?: number | null;
  usage_limit?: number | null;
  recur: boolean;
  recurring_intervals?: number | null;
  regions_note?: string | null;
  reason?: string | null;
}

export interface FoundingOffer {
  set_up: boolean;
  discount_id: string | null;
  percent_off: number;
  limit: number;
  /** Paid Workspaces holding a seat; may pass `limit` when checkouts were opened concurrently. */
  claimed: number;
  remaining: number;
}

const billing = <T,>(method: "GET" | "PUT" | "POST", path: string, token: string | null, body?: unknown) =>
  request<T>(config.billingApiUrl, method, path, token, body);

export const listDiscounts = (token: string | null, cursor: string | null) =>
  billing<List<Discount>>("GET", `/billing/admin/discounts${query({ limit: PAGE_SIZE, cursor })}`, token);

export const getDiscount = (token: string | null, id: string) =>
  billing<Discount>("GET", `/billing/admin/discounts/${encodeURIComponent(id)}`, token);

export const createDiscount = (token: string | null, input: DiscountInput) =>
  billing<Discount>("POST", "/billing/admin/discounts", token, input);

export const updateDiscount = (token: string | null, id: string, input: DiscountInput) =>
  billing<Discount>("PUT", `/billing/admin/discounts/${encodeURIComponent(id)}`, token, input);

export const expireDiscount = (token: string | null, id: string, reason: string | null) =>
  billing<Discount>("POST", `/billing/admin/discounts/${encodeURIComponent(id)}/expire`, token, reason ? { reason } : {});

export const getFounding = (token: string | null) => billing<FoundingOffer>("GET", "/billing/admin/founding", token);

export const setUpFounding = (token: string | null, reason: string | null) =>
  billing<FoundingOffer>("POST", "/billing/admin/founding", token, reason ? { reason } : {});

// ---- Rate Card versions (`spend` Lambda, product-only) ----

export type RateCardStatus = "active" | "scheduled" | "superseded" | "past";
export type RateCardSource = "repo" | "upload";

export interface RateCardVersion {
  id: string;
  /** `YYYY-MM-DD`: the version starts at 00:00 UTC that day. */
  effective_from: string;
  source: RateCardSource;
  status: RateCardStatus;
  uploaded_at: number;
  /** `null` for a repo version (seeded at deploy). */
  uploaded_by: { id: string; email: string } | null;
  reason: string | null;
  markets: number;
  /** Countries listed by name (the every-other-country Market not counted). */
  countries: number;
  currencies: string[];
}

export interface MarketRate {
  market: string;
  /** ISO 3166 alpha-2; empty with `every_other_country`. */
  countries: string[];
  every_other_country: boolean;
  currency: string;
  /** Decimal strings (`"0.0625"`); `null` = no rate, such messages stay unpriced. */
  marketing: string | null;
  utility: string | null;
  authentication: string | null;
  authentication_international: string | null;
}

export interface RateCardDetail extends RateCardVersion {
  rates: MarketRate[];
}

export interface RateCardUpload {
  effective_from: string;
  csv: string;
  reason?: string | null;
}

export const RATE_CARD_PROBLEMS = [
  "too_large",
  "header",
  "columns",
  "market",
  "duplicate_market",
  "country",
  "duplicate_country",
  "currency",
  "rate",
  "no_markets",
  "too_many_markets",
] as const;
export type RateCardProblem = (typeof RATE_CARD_PROBLEMS)[number];

/** Line (1-based; 0 = whole file) and problem of a refused CSV (`invalid_rate_card`), if the error has them. */
export function rateCardCsvError(e: unknown): { line: number; problem: RateCardProblem } | null {
  if (!(e instanceof ApiError) || e.code !== "invalid_rate_card") return null;
  const body = e.body as { line?: unknown; problem?: unknown } | null | undefined;
  const problem = (RATE_CARD_PROBLEMS as readonly string[]).includes(String(body?.problem)) ? (body!.problem as RateCardProblem) : null;
  return typeof body?.line === "number" && problem ? { line: body.line, problem } : null;
}

const spend = <T,>(method: "GET" | "POST", path: string, token: string | null, body?: unknown) =>
  request<T>(config.spendApiUrl, method, path, token, body);

export const listRateCards = (token: string | null) => spend<{ items: RateCardVersion[] }>("GET", "/spend/admin/rate-cards", token);

export const getRateCard = (token: string | null, id: string) =>
  spend<RateCardDetail>("GET", `/spend/admin/rate-cards/${encodeURIComponent(id)}`, token);

export const uploadRateCard = (token: string | null, upload: RateCardUpload) =>
  spend<RateCardVersion>("POST", "/spend/admin/rate-cards", token, upload);

// ---- Lint rules per language (`templates` Lambda, ticket 35) ----

/** Lint languages (app tags), in display order. */
export const LINT_LANGUAGES = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"] as const;
export type LintLanguage = (typeof LINT_LANGUAGES)[number];
export const RULE_KINDS = ["phrase", "pattern", "emoji", "url", "variable_sample"] as const;
export type RuleKind = (typeof RULE_KINDS)[number];
export const RULE_SIGNALS = ["promotion", "discount", "call_to_action", "urgency", "emoji", "url", "variable_sample"] as const;
export type RuleSignal = (typeof RULE_SIGNALS)[number];
export const RULE_SEVERITIES = ["high", "medium", "low"] as const;
export type RuleSeverity = (typeof RULE_SEVERITIES)[number];

/** Slug, unique per language (backend rule). */
export const RULE_ID = /^[a-z0-9][a-z0-9-]{0,47}$/;
/** Kinds whose rules need at least one term. */
export const KINDS_WITH_TERMS: readonly RuleKind[] = ["phrase", "pattern", "url"];

export interface LintRule {
  id: string;
  language: LintLanguage;
  kind: RuleKind;
  signal: RuleSignal;
  severity: RuleSeverity;
  enabled: boolean;
  /** Phrases (`phrase`), regular expressions (`pattern`) or link parts (`url`). */
  terms: string[];
  /** `emoji`: how many emojis are fine. */
  threshold: number;
  /** Utility-safe rewrite, in the rule's language. */
  rewrite: string;
  note: string | null;
  /** Unix seconds; 0 for the seeded defaults. */
  updated_at: number;
  /** Operator email; null for the seeded defaults. */
  updated_by: string | null;
}

export interface LintRuleInput {
  kind: RuleKind;
  signal: RuleSignal;
  severity: RuleSeverity;
  enabled: boolean;
  terms: string[];
  threshold: number;
  rewrite: string;
  note?: string | null;
  reason?: string | null;
}

const templates = <T,>(method: "GET" | "PUT" | "DELETE", path: string, token: string | null, body?: unknown) =>
  request<T>(config.templatesApiUrl, method, path, token, body);

const rulePath = (language: LintLanguage, id: string) =>
  `/templates/admin/lint-rules/${encodeURIComponent(language)}/${encodeURIComponent(id)}`;

/** Every rule of a language (the backend seeds the defaults on first read). */
export const listLintRules = (token: string | null, language: LintLanguage) =>
  templates<{ language: LintLanguage; items: LintRule[] }>(
    "GET",
    `/templates/admin/lint-rules?language=${encodeURIComponent(language)}`,
    token,
  );

/** Creates or replaces a rule (audited). */
export const saveLintRule = (token: string | null, language: LintLanguage, id: string, input: LintRuleInput) =>
  templates<LintRule>("PUT", rulePath(language, id), token, input);

/** Deletes a rule (audited); 204. */
export const deleteLintRule = (token: string | null, language: LintLanguage, id: string, reason: string | null) =>
  templates<null>("DELETE", `${rulePath(language, id)}${reason ? `?reason=${encodeURIComponent(reason)}` : ""}`, token);

// ---- Alert thresholds and Playbooks (`alerts` Lambda, ticket 40) ----

export type ThresholdValue = boolean | number | string;

export interface AdminDefault {
  value: ThresholdValue;
  updated_at: number;
  updated_by: { id: string; email: string };
  reason: string | null;
}

/**
 * One catalog threshold (`GET /alerts/admin/thresholds`). Label and description:
 * `alertSettings.thresholds.catalog.<key>`. Kinds `bool` | `int` | `choice`; a
 * later kind is shown read-only.
 */
export interface Threshold {
  key: string;
  /** Rule group (`reclassification`, ...). */
  rule: string;
  kind: string;
  /** `choice`: allowed values. */
  options?: string[];
  /** `int`: allowed range and unit (`count` | `minutes` | `hours` | `percent`). */
  min?: number;
  max?: number;
  unit?: string;
  code_default: ThresholdValue;
  admin: AdminDefault | null;
  /** Value in effect for a Workspace without its own override. */
  value: ThresholdValue;
  source: "code" | "admin";
}

const alerts = <T,>(method: "GET" | "PUT" | "POST", path: string, token: string | null, body?: unknown) =>
  request<T>(config.alertsApiUrl, method, path, token, body);

export const listThresholds = (token: string | null) => alerts<{ items: Threshold[] }>("GET", "/alerts/admin/thresholds", token);

/** Sets (or clears with `value: null`) the admin default of a threshold (audited, reason required). */
export const setThreshold = (token: string | null, key: string, value: ThresholdValue | null, reason: string) =>
  alerts<{ threshold: Threshold }>("PUT", `/alerts/admin/thresholds/${encodeURIComponent(key)}`, token, { value, reason });

export interface PlaybookSummary {
  variant: string;
  alert_type: string;
  steps: string[];
  /** `null` = never edited (built-in texts). */
  version: number | null;
  customized_locales: string[];
  updated_at: number | null;
  updated_by: { id: string; email: string } | null;
}

export interface PlaybookTexts {
  what: string;
  why: string;
  steps: Record<string, string>;
}

/** Custom texts of one locale; missing, `null` or empty = built-in. */
export interface PlaybookLocaleContent {
  what?: string | null;
  why?: string | null;
  steps?: Record<string, string>;
}

export type PlaybookContent = Record<string, PlaybookLocaleContent>;

export interface PlaybookHistoryEntry {
  version: number;
  at: number;
  by: { id: string; email: string };
  reason: string | null;
  customized_locales: string[];
}

export interface PlaybookDetail {
  variant: string;
  alert_type: string;
  steps: string[];
  /** Placeholder names allowed in the texts, written `{name}`. */
  placeholders: string[];
  /** Content locales (the app locales). */
  locales: string[];
  version: number | null;
  /** Built-in texts of every locale. */
  built_in: Record<string, PlaybookTexts>;
  content: PlaybookContent;
  /** Newest first. */
  history: PlaybookHistoryEntry[];
}

export interface PlaybookPreview {
  locale: string;
  title: string;
  summary: string;
  what: string;
  why: string;
  steps: Array<{ text: string; link: { kind: string; label: string; path: string } | null }>;
  labels: { what: string; why: string; next_steps: string };
}

const playbookPath = (variant: string) => `/alerts/admin/playbooks/${encodeURIComponent(variant)}`;

export const listPlaybooks = (token: string | null) =>
  alerts<{ locales: string[]; items: PlaybookSummary[] }>("GET", "/alerts/admin/playbooks", token);

export const getPlaybook = (token: string | null, variant: string) => alerts<PlaybookDetail>("GET", playbookPath(variant), token);

/** Saves a new version (audited). `baseVersion` = the version edited; 409 `playbook_conflict` when it moved on. */
export const savePlaybook = (
  token: string | null,
  variant: string,
  content: PlaybookContent,
  reason: string,
  baseVersion: number | null,
) => alerts<PlaybookDetail>("PUT", playbookPath(variant), token, { content, reason, base_version: baseVersion });

/** Renders unsaved texts for a sample Template in one locale. */
export const previewPlaybook = (token: string | null, variant: string, content: PlaybookContent, locale: string) =>
  alerts<PlaybookPreview>("POST", `${playbookPath(variant)}/preview`, token, { content, locale });
