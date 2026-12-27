// Client for the `workspace` and `billing` APIs. Contract: backend/features/workspace (see
// .scratch/waba-watchdog-mvp/issues/07-signup-workspace.md, Comments).
// Errors carry a stable `code` that the UI translates under `errors.*`.
import { AuthError, withToken } from "@waba/auth";
import type { AppLocale } from "@waba/i18n";
import type { BillingCycle, PlanId } from "@waba/plans";
import type { Auth } from "./auth/context";
import { config } from "./config";

export interface Account {
  user: { id: string; email: string; language: AppLocale | null; is_admin: boolean };
  member: { role: "owner" };
  workspace: {
    id: string;
    timezone: string;
    currency: string;
    onboarding_completed: boolean;
    created_at: number;
  };
}

/** A number, or "unlimited" / "custom" where the Plan has no fixed cap. */
export type LimitValue = number | "unlimited" | "custom";

/** Entitlement limits that have a usage counter. `history_days` has none. */
export type MeteredEntitlement = "wabas" | "phone_numbers" | "monitored_spend_usd" | "llm_lints_per_month" | "members";

/** `GET /billing` (`billing` Lambda): Plan, trial, Entitlements and usage of the Workspace. */
export interface Billing {
  workspace_id: string;
  /** Effective Plan (the trial Plan while a trial runs). */
  plan: PlanId;
  /** Plan without the trial. */
  base_plan: PlanId;
  trial: { plan: PlanId; started_at: number; ends_at: number; days_left: number } | null;
  /** Unix seconds; set once the trial has ended. */
  trial_ended_at: number | null;
  entitlements: {
    limits: Record<MeteredEntitlement | "history_days", LimitValue>;
    /** snake_case feature ids (`reclassification_alerts`, ...). */
    features: string[];
  };
  /** Current calendar month (UTC, "YYYY-MM"); spend in USD. */
  usage: {
    period: string;
    wabas: number;
    phone_numbers: number;
    monitored_spend_usd: number;
    llm_lints: number;
    members: number;
  };
  over_limit: Record<MeteredEntitlement, boolean>;
  any_over_limit: boolean;
  /** Last paid Subscription from Paddle (kept once canceled), or null. */
  subscription: Subscription | null;
  /** Founding-member offer: a lifetime discount on annual Plans for the first paying Workspaces. */
  founding_offer: FoundingOffer;
}

export interface FoundingOffer {
  /** The founding-member price applies to an annual checkout now. */
  available: boolean;
  /** Whole percent, e.g. 40. */
  percent_off: number;
  /** This Workspace already holds a founding-member seat. */
  member: boolean;
}

export type SubscriptionStatus = "trialing" | "active" | "past_due" | "paused" | "canceled";

export interface Subscription {
  plan: PlanId;
  cycle: BillingCycle;
  status: SubscriptionStatus;
  /** 1, or on Agency the WABAs bought. */
  wabas: number;
  /** Unix seconds. */
  current_period_ends_at: number | null;
  cancel_at_period_end: boolean;
}

/** A Plan purchase or change: Agency takes the total number of WABAs. */
export interface PlanOrder {
  plan: PlanId;
  cycle: BillingCycle;
  wabas?: number;
}

/** A checkout: the order plus the app locale and an optional Discount Code. */
export type CheckoutOrder = PlanOrder & { locale: AppLocale; discount_code?: string };

/** `POST /billing/checkout`: Paddle.js checkout arguments priced by the backend. */
export interface CheckoutSession {
  items: { price_id: string; quantity: number }[];
  /** Passed to Paddle unchanged; `workspace_token` is signed by the backend. */
  custom_data: { workspace_id: string; workspace_token: string };
  customer: { email: string } | { id: string };
  discount_code: string | null;
  /** Paddle discount applied automatically (founding-member offer); excludes `discount_code`. */
  discount_id: string | null;
  /** Paddle checkout language; null = browser default. */
  locale: string | null;
  success_url: string;
}

export interface WorkspacePatch {
  timezone?: string;
  currency?: string;
  onboarding_completed?: boolean;
}

/** Codes the backend returns, plus `network` when the API is unreachable. */
export const API_ERROR_CODES = [
  "unauthorized",
  "forbidden",
  "disposable_email",
  "email_not_verified",
  "invalid_email",
  "invalid_code",
  "code_expired",
  "too_many_attempts",
  "rate_limited",
  "session_expired",
  "csrf_rejected",
  "invalid_timezone",
  "invalid_currency",
  "invalid_language",
  "invalid_body",
  "invalid_plan",
  "invalid_quantity",
  "subscription_exists",
  "no_subscription",
  "already_on_plan",
  "payments_unavailable",
  "billing_unavailable",
  "checkout_unavailable",
  "discount_code_invalid",
  "discount_code_expired",
  "discount_code_used_up",
  "discount_code_not_applicable",
  "network",
  "generic",
] as const;
export type ApiErrorCode = (typeof API_ERROR_CODES)[number];

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: ApiErrorCode,
  ) {
    super(`API ${status}: ${code}`);
  }
}

const isKnownCode = (code: unknown): code is ApiErrorCode =>
  typeof code === "string" && (API_ERROR_CODES as readonly string[]).includes(code);

async function request<T>(
  method: string,
  path: string,
  token: string | null,
  body?: unknown,
  baseUrl: string = config.apiUrl,
): Promise<T> {
  const headers: Record<string, string> = {};
  if (token) headers.authorization = `Bearer ${token}`;
  if (body !== undefined) headers["content-type"] = "application/json";
  let res: Response;
  try {
    res = await fetch(`${baseUrl}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError(0, "network");
  }
  const data: unknown = await res.json().catch(() => null);
  if (!res.ok) {
    const code = (data as { code?: unknown } | null)?.code;
    throw new ApiError(res.status, isKnownCode(code) ? code : "generic");
  }
  return data as T;
}

/**
 * Runs an API call with the session's access token. On a 401 it refreshes the
 * session once and retries once; a second 401 (or no session) throws
 * `unauthorized`. A failed refresh request throws `network`.
 */
export async function authorized<T>(auth: Pick<Auth, "getToken">, call: (token: string) => Promise<T>): Promise<T> {
  try {
    return await withToken(
      (options) => auth.getToken(options),
      call,
      (e) => e instanceof ApiError && e.status === 401,
      () => new ApiError(401, "unauthorized"),
    );
  } catch (e) {
    if (e instanceof AuthError) throw new ApiError(e.status, e.code === "network" ? "network" : "generic");
    throw e;
  }
}

/** Provisions the Workspace on first call. */
export const getAccount = (token: string) => request<Account>("GET", "/workspace", token);

export const updateWorkspace = (token: string, patch: WorkspacePatch) =>
  request<Account>("PATCH", "/workspace", token, patch);

export const updateLanguage = (token: string, language: AppLocale) =>
  request<Account>("PATCH", "/workspace/me", token, { language });

/** Plan, trial and Entitlement usage. Exceeding an Entitlement never blocks anything. */
export const getBilling = (token: string) =>
  request<Billing>("GET", "/billing", token, undefined, config.billingApiUrl);

/** Prices a checkout for Paddle.js; the Plan changes when Paddle reports the payment. */
export const createCheckout = (token: string, order: CheckoutOrder) =>
  request<CheckoutSession>("POST", "/billing/checkout", token, order, config.billingApiUrl);

/** Switches the live Subscription (prorated now); returns the new billing state. */
export const changePlan = (token: string, order: PlanOrder) =>
  request<Billing>("POST", "/billing/subscription", token, order, config.billingApiUrl);

/** A fresh Paddle customer portal URL (payment method, invoices, cancel). Never cache it. */
export const openPortal = (token: string) =>
  request<{ url: string }>("POST", "/billing/portal", token, {}, config.billingApiUrl);
