// Money and multiples as shown on the landing page (safe to import in islands).
import { formatCurrency, formatNumber } from "@waba/i18n/format";

/** USD amount with a fixed number of decimals (0 for headline amounts). */
export const usd = (locale: string, amount: number, digits = 0) =>
  formatCurrency(locale, amount, "USD", { minimumFractionDigits: digits, maximumFractionDigits: digits });

/** "9.2" style price multiple. */
export const multiple = (locale: string, value: number) =>
  formatNumber(locale, value, { maximumFractionDigits: 1, minimumFractionDigits: 1 });
