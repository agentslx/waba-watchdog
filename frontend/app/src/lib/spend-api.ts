// Client for Estimated Spend (ticket 29, `spend` Lambda, backend/features/spend):
// GET /spend/today (Workspace-local today totals per currency),
// GET /spend/days?from&to (day totals in a date range, local dates),
// GET /spend/breakdown?date&dimension (one day by waba | phone | market | category).
// Money is integer micros in the row currency (62_500_000 = 62.50 USD). Rows different
// from the Workspace Currency are converted at read time when a daily FX rate exists;
// `converted` and `rate_date` say whether that happened (no rate = original currency).
// Template breakdown is deferred (issue 29, decision 5). Advisory: estimates at list
// rate, without volume tiers.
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

export const SPEND_ERROR_CODES = [...API_ERROR_CODES, "workspace_not_found", "invalid_query"] as const;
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
