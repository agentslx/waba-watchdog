// Client for the `workspace`, `billing` and `ingest` (Meta App Connections) APIs. Contract: backend/features/workspace (see
// .scratch/waba-watchdog-mvp/issues/07-signup-workspace.md, Comments).
// Errors carry a stable `code` that the UI translates under `errors.*`.
import { check, createJsonApi, JsonApiError, type Decoder, decoder } from "@waba/auth";
import type { AppLocale } from "@waba/i18n";
import type { BillingCycle, PlanId, RegionalBandId } from "@waba/plans";
import type { Auth } from "./auth/context";
import { config } from "./config";

export interface Profile {
  user: { id: string; email: string; language: AppLocale | null; is_admin: boolean };
  member: { role: "owner" | "member" };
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
  /**
   * Regional Band whose prices this Workspace pays (`A` list, `B` -30%, `C` -50%), decided by
   * the backend from the countries of the monitored Phone Numbers. Checkout charges it.
   */
  price_band: RegionalBandId;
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

/** How we get data for a WABA. */
export type DataMode = "polling" | "webhook" | "tech_provider";

export interface PhoneNumberInfo {
  /** Meta id, a string. */
  id: string;
  display_phone_number: string | null;
  verified_name: string | null;
  /** GREEN, YELLOW, RED, UNKNOWN. */
  quality_rating: string | null;
  /** Unix seconds: last time the rating was read from Meta (hourly poll or webhook). */
  quality_checked_at?: number | null;
  /** Unix seconds: when the rating last changed. */
  quality_changed_at?: number | null;
}

/** `healthy` | `awaiting_first_event` | `stale` | `failing`. */
export type HealthState = "healthy" | "awaiting_first_event" | "stale" | "failing";

/** Codes of `health.last_error`. */
export const HEALTH_ISSUE_CODES = [
  "webhook_signature_invalid",
  "webhook_processing_failed",
  "token_rejected",
  "waba_not_accessible",
  "meta_rate_limited",
  "meta_unavailable",
] as const;
export type HealthIssueCode = (typeof HEALTH_ISSUE_CODES)[number];

/** Result of subscribing the user's app to the WABA (`subscribed_apps`). */
export const WEBHOOK_SUBSCRIPTION_STATUSES = ["subscribed", "not_permitted", "token_from_other_app", "token_rejected", "failed"] as const;
export type WebhookSubscriptionStatus = (typeof WEBHOOK_SUBSCRIPTION_STATUSES)[number];

/** Connection health of one WABA. Times are Unix seconds. */
export interface WabaHealth {
  state: HealthState;
  last_event_at: number | null;
  last_poll_at: number | null;
  last_error: { code: string; at: number } | null;
  /** Webhook mode only. */
  subscription: { status: string; at: number } | null;
}

/** Webhook Data Mode of a connection. */
export interface WebhookInfo {
  /** Callback path on the ingest API origin (see `webhookUrl`). */
  path: string;
  app_id: string | null;
  configured_at: number | null;
}

export interface ConnectedWaba {
  /** Meta WABA id, a string. */
  id: string;
  name: string | null;
  /** Meta's currency of the WABA (ISO 4217). */
  currency: string | null;
  phone_numbers: PhoneNumberInfo[];
  template_count: number;
  discovered_at: number;
  health: WabaHealth;
}

/** A Meta App Connection. The token never comes back, only its last 4 characters. */
export interface MetaConnection {
  id: string;
  data_mode: DataMode;
  token_last4: string | null;
  created_at: number;
  token_updated_at: number | null;
  /** Set in Webhook mode. */
  webhook: WebhookInfo | null;
  wabas: ConnectedWaba[];
}

/** `PUT /connections/{id}/webhook`, `POST .../webhook/verify-token`: the verify token comes back only here. */
export interface WebhookEnabled {
  connection: MetaConnection;
  verify_token: string;
}

/** `POST /connections` and `PUT /connections/{id}/token`. */
export interface Connected {
  connection: MetaConnection;
  /** False when the token can also send messages. */
  read_only: boolean;
}

export interface ConnectRequest {
  system_user_token: string;
  /** Only when the backend answers `waba_id_required`. */
  waba_id?: string;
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
  // The Workspace's Regional Band sells this Plan annual-only.
  "cycle_not_offered",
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
  // A feature flag is off for this Workspace (any API).
  "feature_disabled",
  "workspace_required",
  "token_invalid",
  "token_missing_scope",
  "waba_id_required",
  "waba_not_accessible",
  "too_many_wabas",
  "waba_already_connected",
  "waba_already_in_workspace",
  "connection_not_found",
  "app_id_invalid",
  "app_secret_invalid",
  "webhook_not_enabled",
  "signup_code_invalid",
  "tech_provider_connection",
  "tech_provider_unavailable",
  "meta_rate_limited",
  "meta_unavailable",
  "network",
  "generic",
] as const;
export type ApiErrorCode = (typeof API_ERROR_CODES)[number];

export class ApiError extends JsonApiError<ApiErrorCode> {}

const api = createJsonApi(API_ERROR_CODES, ApiError);


/** Runs an API call with the session's access token (one refresh + retry on 401, then `unauthorized`). */
export const authorized: <T>(auth: Pick<Auth, "getToken">, call: (token: string) => Promise<T>) => Promise<T> = api.authorized;

const request = <T>(method: string, path: string, token: string | null, body?: unknown, baseUrl: string = config.apiUrl, decode?: Decoder<T>) =>
  api.request<T>(`${baseUrl}${path}`, method, token, body, decode);

// Response checks at the client edge: a changed or partial body fails as `generic` here.
const decodeProfile = decoder<Profile>(
  "Profile",
  check.shape({
    user: check.shape({ id: check.string, email: check.string, language: check.nullable(check.string) }),
    member: check.record,
    workspace: check.shape({ id: check.string, timezone: check.string, currency: check.string, onboarding_completed: check.boolean }),
  }),
);
const billingShape = check.shape({
  workspace_id: check.string,
  plan: check.string,
  base_plan: check.string,
  trial: check.nullable(check.shape({ plan: check.string, ends_at: check.number, days_left: check.number })),
  entitlements: check.shape({ limits: check.record, features: check.arrayOf(check.string) }),
  usage: check.record,
  over_limit: check.record,
  any_over_limit: check.boolean,
  subscription: check.nullable(check.shape({ plan: check.string, cycle: check.string, status: check.string })),
  founding_offer: check.shape({ available: check.boolean, percent_off: check.number, member: check.boolean }),
  price_band: check.string,
});
const decodeBilling = decoder<Billing>("Billing", billingShape);
const decodeCheckout = decoder<CheckoutSession>(
  "CheckoutSession",
  check.shape({
    items: check.arrayOf(check.shape({ price_id: check.string, quantity: check.number })),
    custom_data: check.shape({ workspace_id: check.string, workspace_token: check.string }),
    customer: check.record,
    success_url: check.string,
  }),
);
const connectionShape = check.shape({
  id: check.string,
  data_mode: check.string,
  token_last4: check.nullable(check.string),
  wabas: check.arrayOf(
    check.shape({
      id: check.string,
      currency: check.nullable(check.string),
      phone_numbers: check.arrayOf(check.shape({ id: check.string })),
      template_count: check.number,
      health: check.shape({ state: check.string }),
    }),
  ),
});
const decodeConnections = decoder<{ connections: MetaConnection[] }>(
  "connections",
  check.shape({ connections: check.arrayOf(connectionShape) }),
);
const decodeConnected = decoder<Connected>("Connected", check.shape({ connection: connectionShape, read_only: check.boolean }));
const decodeWebhookEnabled = decoder<WebhookEnabled>(
  "WebhookEnabled",
  check.shape({ connection: connectionShape, verify_token: check.string }),
);
const decodeConnectionOnly = decoder<{ connection: MetaConnection }>("Connection", check.shape({ connection: connectionShape }));
const decodePortal = decoder<{ url: string }>("portal", check.shape({ url: check.string }));

/** Provisions the Workspace on first call. */
export const getProfile = (token: string) => request("GET", "/workspace", token, undefined, config.apiUrl, decodeProfile);

/** Feature flag name -> on, for the caller's Workspace (only flags the app may read). */
export type Features = Record<string, boolean>;

const decodeFeatures = decoder<{ features: Features }>("Features", check.shape({ features: check.record }));

/** Effective feature flags of the caller's Workspace (backend caches 30 s). */
export const getFeatures = async (token: string): Promise<Features> => {
  const { features } = await request("GET", "/workspace/features", token, undefined, config.apiUrl, decodeFeatures);
  return Object.fromEntries(Object.entries(features).filter(([, v]) => typeof v === "boolean")) as Features;
};

export const updateWorkspace = (token: string, patch: WorkspacePatch) =>
  request("PATCH", "/workspace", token, patch, config.apiUrl, decodeProfile);

export const updateLanguage = (token: string, language: AppLocale) =>
  request("PATCH", "/workspace/me", token, { language }, config.apiUrl, decodeProfile);

/** Plan, trial and Entitlement usage. Exceeding an Entitlement never blocks anything. */
export const getBilling = (token: string) =>
  request("GET", "/billing", token, undefined, config.billingApiUrl, decodeBilling);

/** Prices a checkout for Paddle.js; the Plan changes when Paddle reports the payment. */
export const createCheckout = (token: string, order: CheckoutOrder) =>
  request("POST", "/billing/checkout", token, order, config.billingApiUrl, decodeCheckout);

/** Switches the live Subscription (prorated now); returns the new billing state. */
export const changePlan = (token: string, order: PlanOrder) =>
  request("POST", "/billing/subscription", token, order, config.billingApiUrl, decodeBilling);

/** A fresh Paddle customer portal URL (payment method, invoices, cancel). Never cache it. */
export const openPortal = (token: string) =>
  request("POST", "/billing/portal", token, {}, config.billingApiUrl, decodePortal);

/** Meta App Connections of the Workspace (owner only). */
export const listConnections = async (token: string) =>
  (await request("GET", "/connections", token, undefined, config.ingestApiUrl, decodeConnections)).connections;

/** Validates the token against the WABA with Meta, then stores it and discovers WABAs, Phone Numbers, Templates. */
export const createConnection = (token: string, body: ConnectRequest) =>
  request("POST", "/connections", token, body, config.ingestApiUrl, decodeConnected);

/** Replaces the system user token after Meta confirms it reads every WABA of the connection. */
export const rotateConnectionToken = (token: string, id: string, systemUserToken: string) =>
  request("PUT", `/connections/${encodeURIComponent(id)}/token`, token, { system_user_token: systemUserToken }, config.ingestApiUrl, decodeConnected);

/** Removes the connection; its WABAs stop being monitored. */
export const removeConnection = (token: string, id: string) =>
  request<null>("DELETE", `/connections/${encodeURIComponent(id)}`, token, undefined, config.ingestApiUrl);

const webhookPath = (id: string) => `/connections/${encodeURIComponent(id)}/webhook`;

/** The callback URL Meta posts to (same origin as the ingest API). */
export const webhookUrl = (webhook: WebhookInfo) => `${config.ingestApiUrl}${webhook.path}`;

/** Switches to Webhook mode (or re-keys it): Meta checks the App Secret first; we then subscribe the app to each WABA. */
export const enableWebhook = (token: string, id: string, body: { app_id: string; app_secret: string }) =>
  request("PUT", webhookPath(id), token, body, config.ingestApiUrl, decodeWebhookEnabled);

/** Tries `subscribed_apps` again for every WABA of the connection. */
export const retryWebhookSubscription = async (token: string, id: string) =>
  (await request("POST", `${webhookPath(id)}/subscribe`, token, {}, config.ingestApiUrl, decodeConnectionOnly)).connection;

/** A new verify token; the old one stops working. */
export const newWebhookVerifyToken = (token: string, id: string) =>
  request("POST", `${webhookPath(id)}/verify-token`, token, {}, config.ingestApiUrl, decodeWebhookEnabled);

/** Back to Polling mode: webhooks for the connection are refused from now on. */
export const disableWebhook = async (token: string, id: string) =>
  (await request("DELETE", webhookPath(id), token, undefined, config.ingestApiUrl, decodeConnectionOnly)).connection;

/** Meta Embedded Signup result (Tech Provider): the authorization code and the session info ids. */
export interface TechProviderSignup {
  code: string;
  waba_id: string;
  phone_number_id?: string;
}

/** Tech Provider Data Mode: the backend exchanges the code for a business token (never returned). */
export const connectTechProvider = async (token: string, body: TechProviderSignup) =>
  (await request("POST", "/connections/tech-provider", token, body, config.ingestApiUrl, decodeConnectionOnly)).connection;

/** Subscribes the product's Meta app to the connection's WABAs again. */
export const retryTechProviderSubscription = async (token: string, id: string) =>
  (
    await request(
      "POST",
      `/connections/${encodeURIComponent(id)}/tech-provider/subscribe`,
      token,
      {},
      config.ingestApiUrl,
      decodeConnectionOnly,
    )
  ).connection;
