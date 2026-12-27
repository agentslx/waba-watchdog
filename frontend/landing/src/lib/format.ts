// Money as shown on the landing page (safe to import in islands).
import { formatCurrency } from "@saas-template/i18n/format";

/** USD amount with a fixed number of decimals (0 for headline amounts). */
export const usd = (locale: string, amount: number, digits = 0) =>
  formatCurrency(locale, amount, "USD", { minimumFractionDigits: digits, maximumFractionDigits: digits });
