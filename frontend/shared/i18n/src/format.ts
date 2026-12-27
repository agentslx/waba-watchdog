// Locale-aware formatting. Always format numbers, money and dates through
// these helpers (or next-intl's useFormatter), never by hand.

/** Plain number with locale digit grouping. */
export function formatNumber(locale: string, value: number, options?: Intl.NumberFormatOptions): string {
  return new Intl.NumberFormat(locale, { maximumFractionDigits: 3, ...options }).format(value);
}

/** Ratio (0.123) as a percentage ("12.3%"). */
export function formatPercent(locale: string, ratio: number): string {
  return new Intl.NumberFormat(locale, { style: "percent", maximumFractionDigits: 1 }).format(ratio);
}

export type DateInput = Date | string | number;

const toDate = (value: DateInput): Date => (value instanceof Date ? value : new Date(value));

/** Calendar date (medium style) as seen in the Workspace time zone. */
export function formatDate(locale: string, value: DateInput, timeZone: string): string {
  return new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeZone }).format(toDate(value));
}

/** Date and short time as seen in the Workspace time zone. */
export function formatDateTime(locale: string, value: DateInput, timeZone: string): string {
  return new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short", timeZone }).format(
    toDate(value),
  );
}

/**
 * Money amount in the given ISO 4217 currency (e.g. the Workspace Currency).
 * `options` tunes precision, e.g. `{ maximumFractionDigits: 0 }` for headline amounts.
 */
export function formatCurrency(
  locale: string,
  amount: number,
  currency: string,
  options?: Pick<Intl.NumberFormatOptions, "minimumFractionDigits" | "maximumFractionDigits">,
): string {
  return new Intl.NumberFormat(locale, { style: "currency", currency, ...options }).format(amount);
}
