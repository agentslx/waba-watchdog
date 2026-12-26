// ROI calculator: what a Utility -> Marketing Reclassification costs.
// Estimate at Meta list rates (volume tiers ignored), USD.

export interface CategoryRates {
  marketingUsd: number;
  utilityUsd: number;
}

export interface MoneyAtRisk {
  /** Extra cost of one message once it is billed as Marketing (never negative). */
  gapPerMessageUsd: number;
  monthlyUsd: number;
  yearlyUsd: number;
  /** How many times more a Marketing message costs than a Utility one. */
  priceMultiple: number;
}

/** Messages a visitor typed: anything that is not a finite positive number counts as 0. */
const sanitizeVolume = (value: number) => (Number.isFinite(value) && value > 0 ? Math.floor(value) : 0);

export function moneyAtRisk(monthlyMessages: number, rates: CategoryRates): MoneyAtRisk {
  const gapPerMessageUsd = Math.max(0, rates.marketingUsd - rates.utilityUsd);
  const monthlyUsd = sanitizeVolume(monthlyMessages) * gapPerMessageUsd;
  return {
    gapPerMessageUsd,
    monthlyUsd,
    yearlyUsd: monthlyUsd * 12,
    priceMultiple: rates.marketingUsd / rates.utilityUsd,
  };
}

/** Visitors type "50000", "50,000", "50.000" or "50 000": keep the digits. null when there are none. */
export function parseVolume(input: string): number | null {
  const digits = input.replace(/\D/g, "");
  return digits === "" ? null : Number(digits);
}

/** Money at risk per month as a multiple of a Plan's monthly price; null for a free Plan. */
export function planPaybackMultiple(monthlyRiskUsd: number, planMonthlyUsd: number): number | null {
  if (planMonthlyUsd <= 0) return null;
  return monthlyRiskUsd / planMonthlyUsd;
}
