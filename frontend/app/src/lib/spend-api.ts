// Client for Estimated Spend (ticket 29, `spend` Lambda, backend/features/spend):
// GET /spend/today (Workspace-local today totals per currency),
// GET /spend/days?from&to (day totals in a date range, local dates),
// GET /spend/breakdown?date&dimension (one day by waba | phone | market | category),
// GET /spend/reconcile?from&to (daily estimated vs Meta-Reported Spend + accuracy).
// Money is integer micros in the row currency (62_500_000 = 62.50 USD). Rows different
// from the Workspace Currency are converted at read time when a daily FX rate exists;
// `converted` and `rate_date` say whether that happened (no rate = original currency).
// Amounts stay per currency and are never summed across currencies. Template breakdown
// is deferred (issue 29, decision 5). Advisory: estimates at list rate, without volume tiers.
import { check, createJsonApi, decoder, JsonApiError } from "@waba/auth";
import { API_ERROR_CODES } from "./api";
import type { Auth } from "./auth/context";
import { config } from "./config";

export const SPEND_DIMENSIONS = ["waba", "phone", "market", "category"] as const;
export type SpendDimension = (typeof SPEND_DIMENSIONS)[number];

/** Totals of one currency; `micros` is in micro-units of `currency` (1_000_000 = 1.00). */
export interface SpendTotals {
  currency: string;
  micros: number;
  messages: number;
  free_messages: number;
  unpriced_messages: number;
  /** True when the amount was converted into the Workspace Currency at read time. */
  converted: boolean;
  /** Date of the FX row used; null when no conversion happened. */
  rate_date: string | null;
}

export interface SpendToday {
  /** Workspace-local date, "YYYY-MM-DD". */
  date: string;
  totals: SpendTotals[];
}

export interface SpendDay extends SpendTotals {
  date: string;
}

export interface SpendDays {
  days: SpendDay[];
}

export interface SpendBreakdownRow extends SpendTotals {
  /** WABA id, Phone Number id, Market or Category, depending on the dimension. */
  value: string;
}

export interface SpendBreakdown {
  date: string;
  dimension: SpendDimension;
  rows: SpendBreakdownRow[];
}

export const SPEND_RECONCILE_STATES = ["compared", "no_meta_data", "cost_not_returned"] as const;
export type SpendReconcileState = (typeof SPEND_RECONCILE_STATES)[number];

export interface SpendMetaTotals {
  volume: number;
  cost_micros: number | null;
}

/** One day + currency: Estimated Spend vs Meta-Reported Spend. */
export interface SpendReconcileDay {
  date: string;
  currency: string;
  state: SpendReconcileState;
  estimated: SpendTotals | null;
  meta: SpendMetaTotals | null;
  /** estimated.micros / meta.cost_micros (null without a Meta cost). */
  accuracy: number | null;
  gap_micros: number | null;
  volume_gap: number | null;
}

export interface SpendReconcile {
  days: SpendReconcileDay[];
}

export interface SpendBudgetWaba {
  waba_id: string;
  name: string | null;
  budget_micros: number | null;
}

export interface SpendBudgets {
  currency: string;
  workspace_budget_micros: number | null;
  wabas: SpendBudgetWaba[];
  can_edit: boolean;
}

export type SpendBudgetScope = "workspace" | "waba";

export interface SpendBudgetChange {
  scope: SpendBudgetScope;
  waba_id?: string | null;
  /** Micros of the Workspace Currency; null removes the Budget. */
  amount_micros: number | null;
}

export const SPEND_ERROR_CODES = [
  ...API_ERROR_CODES,
  "workspace_not_found",
  "not_found",
  "invalid_query",
  "invalid_budget_amount",
  "invalid_waba",
  "invalid_budget_scope",
  "invalid_invoice",
] as const;
export type SpendErrorCode = (typeof SPEND_ERROR_CODES)[number];

export class SpendApiError extends JsonApiError<SpendErrorCode> {}

const api = createJsonApi(SPEND_ERROR_CODES, SpendApiError);

export const authorizedSpend: <T>(auth: Pick<Auth, "getToken">, call: (token: string) => Promise<T>) => Promise<T> =
  api.authorized;

/** Integer micro-units of a currency to the major-unit amount for `formatCurrency`. */
export const microsToAmount = (micros: number): number => micros / 1_000_000;

const totalsFields = {
  currency: check.string,
  micros: check.number,
  messages: check.number,
  free_messages: check.number,
  unpriced_messages: check.number,
  converted: check.boolean,
  rate_date: check.nullable(check.string),
};
const totalsShape = check.shape(totalsFields);
const dayShape = check.shape({ date: check.string, ...totalsFields });
const breakdownRowShape = check.shape({ value: check.string, ...totalsFields });
const isSpendDimension = (value: unknown): value is SpendDimension =>
  typeof value === "string" && (SPEND_DIMENSIONS as readonly string[]).includes(value);
const isSpendReconcileState = (value: unknown): value is SpendReconcileState =>
  typeof value === "string" && (SPEND_RECONCILE_STATES as readonly string[]).includes(value);

const decodeToday = decoder<SpendToday>(
  "SpendToday",
  check.shape({ date: check.string, totals: check.arrayOf(totalsShape) }),
);
const decodeDays = decoder<SpendDays>(
  "SpendDays",
  check.shape({ days: check.arrayOf(dayShape) }),
);
const decodeBreakdown = decoder<SpendBreakdown>(
  "SpendBreakdown",
  check.shape({
    date: check.string,
    dimension: isSpendDimension,
    rows: check.arrayOf(breakdownRowShape),
  }),
);
const metaTotalsShape = check.shape({
  volume: check.number,
  cost_micros: check.nullable(check.number),
});
const reconcileDayShape = check.shape({
  date: check.string,
  currency: check.string,
  state: isSpendReconcileState,
  estimated: check.nullable(totalsShape),
  meta: check.nullable(metaTotalsShape),
  accuracy: check.nullable(check.number),
  gap_micros: check.nullable(check.number),
  volume_gap: check.nullable(check.number),
});
const decodeReconcile = decoder<SpendReconcile>(
  "SpendReconcile",
  check.shape({ days: check.arrayOf(reconcileDayShape) }),
);

export const getSpendToday = (token: string) =>
  api.request(`${config.spendApiUrl}/spend/today`, "GET", token, undefined, decodeToday);

export const getSpendDays = (token: string, from: string, to: string) => {
  const query = new URLSearchParams({ from, to });
  return api.request(`${config.spendApiUrl}/spend/days?${query.toString()}`, "GET", token, undefined, decodeDays);
};

export const getSpendBreakdown = (token: string, date: string, dimension: SpendDimension) => {
  const query = new URLSearchParams({ date, dimension });
  return api.request(
    `${config.spendApiUrl}/spend/breakdown?${query.toString()}`,
    "GET",
    token,
    undefined,
    decodeBreakdown,
  );
};

const wabaBudgetShape = check.shape({
  waba_id: check.string,
  name: check.nullable(check.string),
  budget_micros: check.nullable(check.number),
});
const decodeBudgets = decoder<SpendBudgets>(
  "SpendBudgets",
  check.shape({
    currency: check.string,
    workspace_budget_micros: check.nullable(check.number),
    wabas: check.arrayOf(wabaBudgetShape),
    can_edit: check.boolean,
  }),
);

export const getSpendBudgets = (token: string) =>
  api.request(`${config.spendApiUrl}/spend/budgets`, "GET", token, undefined, decodeBudgets);

export const setSpendBudget = (token: string, change: SpendBudgetChange) =>
  api.request(`${config.spendApiUrl}/spend/budgets`, "PUT", token, change, decodeBudgets);

export const getSpendReconcile = (token: string, from: string, to: string) => {
  const query = new URLSearchParams({ from, to });
  return api.request(
    `${config.spendApiUrl}/spend/reconcile?${query.toString()}`,
    "GET",
    token,
    undefined,
    decodeReconcile,
  );
};


// ---------------------------------------------------------------------------
// BSP Reconciliation (ticket 39): submit a BSP invoice (CSV or typed rows) and
// compare each Category/Market row against Meta-Reported Spend and the Rate Card.
// Amounts are micros of the stated currency. Gaps are `invoice - reference`:
// positive means the BSP charged more than the reference.
// ---------------------------------------------------------------------------

export const BSP_CATEGORIES = ["marketing", "utility", "authentication", "service"] as const;
export type BspCategory = (typeof BSP_CATEGORIES)[number];

export const BSP_META_STATES = ["compared", "cost_not_returned", "no_data", "fx_unavailable"] as const;
export type BspMetaState = (typeof BSP_META_STATES)[number];

export const BSP_RATE_CARD_STATES = [
  "estimated",
  "unknown_market",
  "no_rate",
  "no_rate_card",
  "overflow",
] as const;
export type BspRateCardState = (typeof BSP_RATE_CARD_STATES)[number];

export const INVOICE_PROBLEMS = [
  "too_large",
  "header",
  "columns",
  "category",
  "market",
  "volume",
  "amount",
  "duplicate_row",
  "no_rows",
  "too_many_rows",
  "period",
  "currency",
] as const;
export type InvoiceProblem = (typeof INVOICE_PROBLEMS)[number];

/** Same cap as the backend (`MAX_INVOICE_CSV_BYTES`). */
export const MAX_INVOICE_CSV_BYTES = 128 * 1024;

export interface BspInvoiceRowInput {
  category: string;
  market?: string | null;
  volume: number;
  amount_micros: number;
}

export interface BspInvoiceRequest {
  /** UTC month, `YYYY-MM`. */
  period: string;
  /** ISO 4217 invoice currency. */
  currency: string;
  /** CSV text or typed rows (exactly one). */
  csv?: string;
  rows?: BspInvoiceRowInput[];
}

export interface BspSubmission {
  id: string;
  period: string;
  currency: string;
  submitted_at: number;
  submitted_by: string;
  row_count: number;
}

export interface BspMetaComparison {
  state: BspMetaState;
  volume: number | null;
  volume_gap: number | null;
  cost_micros: number | null;
  currency: string | null;
  converted: boolean;
  rate_date: string | null;
  gap_micros: number | null;
  gap_percent: number | null;
}

export interface BspRateCardComparison {
  state: BspRateCardState;
  rate_micros: number | null;
  rate_currency: string | null;
  estimate_micros: number | null;
  currency: string | null;
  converted: boolean;
  rate_date: string | null;
  gap_micros: number | null;
  gap_percent: number | null;
}

export interface BspComparisonRow {
  category: BspCategory;
  market: string | null;
  volume: number;
  bsp_amount_micros: number;
  meta: BspMetaComparison;
  rate_card: BspRateCardComparison;
}

export interface BspComparison {
  submission: BspSubmission;
  rows: BspComparisonRow[];
}

const isBspCategory = (value: unknown): value is BspCategory =>
  typeof value === "string" && (BSP_CATEGORIES as readonly string[]).includes(value);
const isBspMetaState = (value: unknown): value is BspMetaState =>
  typeof value === "string" && (BSP_META_STATES as readonly string[]).includes(value);
const isBspRateCardState = (value: unknown): value is BspRateCardState =>
  typeof value === "string" && (BSP_RATE_CARD_STATES as readonly string[]).includes(value);

const bspMetaShape = check.shape({
  state: isBspMetaState,
  volume: check.nullable(check.number),
  volume_gap: check.nullable(check.number),
  cost_micros: check.nullable(check.number),
  currency: check.nullable(check.string),
  converted: check.boolean,
  rate_date: check.nullable(check.string),
  gap_micros: check.nullable(check.number),
  gap_percent: check.nullable(check.number),
});
const bspRateCardShape = check.shape({
  state: isBspRateCardState,
  rate_micros: check.nullable(check.number),
  rate_currency: check.nullable(check.string),
  estimate_micros: check.nullable(check.number),
  currency: check.nullable(check.string),
  converted: check.boolean,
  rate_date: check.nullable(check.string),
  gap_micros: check.nullable(check.number),
  gap_percent: check.nullable(check.number),
});
const decodeBspComparison = decoder<BspComparison>(
  "BspComparison",
  check.shape({
    submission: check.shape({
      id: check.string,
      period: check.string,
      currency: check.string,
      submitted_at: check.number,
      submitted_by: check.string,
      row_count: check.number,
    }),
    rows: check.arrayOf(
      check.shape({
        category: isBspCategory,
        market: check.nullable(check.string),
        volume: check.number,
        bsp_amount_micros: check.number,
        meta: bspMetaShape,
        rate_card: bspRateCardShape,
      }),
    ),
  }),
);

/** Line (1-based; 0 = whole submission or a typed row) and problem of a refused invoice. */
export function invoiceError(e: unknown): { line: number; problem: InvoiceProblem } | null {
  if (!(e instanceof SpendApiError) || e.code !== "invalid_invoice") return null;
  const body = e.body as { line?: unknown; problem?: unknown } | null | undefined;
  const problem = (INVOICE_PROBLEMS as readonly string[]).includes(String(body?.problem))
    ? (body!.problem as InvoiceProblem)
    : null;
  return typeof body?.line === "number" && problem ? { line: body.line, problem } : null;
}

export const getBspReconciliation = (token: string) =>
  api.request(`${config.spendApiUrl}/spend/bsp-reconciliation`, "GET", token, undefined, decodeBspComparison);

export const getBspReconciliationById = (token: string, id: string) =>
  api.request(
    `${config.spendApiUrl}/spend/bsp-reconciliation/${encodeURIComponent(id)}`,
    "GET",
    token,
    undefined,
    decodeBspComparison,
  );

export const submitBspInvoice = (token: string, invoice: BspInvoiceRequest) =>
  api.request(`${config.spendApiUrl}/spend/bsp-reconciliation`, "POST", token, invoice, decodeBspComparison);
