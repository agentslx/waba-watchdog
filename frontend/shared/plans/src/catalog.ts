// Plan catalog: the single source of Plans, prices (USD; list = Regional Band A, plus bands B/C),
// Entitlements and feature lists. Used by the landing pricing section and the
// app pricing page. Source: docs/design.md section 9, docs/research/pricing-strategy.md.
//
// Feature and limit ids are stable keys; every consumer translates them in its own
// catalog under `plans.features.<FeatureId>` (no UI text lives here).

export type PlanId = "free" | "starter" | "pro" | "agency" | "scale" | "enterprise";
export type BillingCycle = "monthly" | "annual";

export const BILLING_CYCLES: readonly BillingCycle[] = ["monthly", "annual"];

export type FeatureId =
  | "reclassificationAlerts"
  | "qualityAlerts"
  | "spendTracking"
  | "budgetAlerts"
  | "frequencyCapAlerts"
  | "lint"
  | "llmLint"
  | "allChannels"
  | "actionWebhook"
  | "appealPack"
  | "bspReconciliation"
  | "clientWorkspaces"
  | "whiteLabelReports"
  | "customRules"
  | "sso"
  | "sla";

/** A number, or "unlimited" / "custom" where the Plan has no fixed cap. */
export type LimitValue = number | "unlimited" | "custom";

export interface PlanLimits {
  wabas: LimitValue;
  phoneNumbers: LimitValue;
  /** Monitored Estimated Spend per month, USD. Going over never stops monitoring. */
  monitoredSpendUsd: LimitValue;
  historyDays: LimitValue;
  llmLintsPerMonth: LimitValue;
  members: LimitValue;
}

export interface ExtraWabaPricing {
  /** WABAs included in the base price. */
  included: number;
  /** Price per extra WABA per month, from WABA `included + 1`. */
  monthlyUsd: number;
  /** Lower per-WABA price per month from this WABA number on. */
  bulkFrom: number;
  bulkMonthlyUsd: number;
  /** Most WABAs one self-serve checkout buys (more: contact sales). */
  max: number;
}

export type PlanPricing =
  | { kind: "fixed"; monthlyUsd: number; annualUsd: number; extraWaba?: ExtraWabaPricing }
  | { kind: "contact" };

export interface Plan {
  id: PlanId;
  /** The recommended Plan ("Most popular"). Exactly one. */
  highlighted: boolean;
  pricing: PlanPricing;
  limits: PlanLimits;
  /** Everything the Plan includes (not only the delta to the previous Plan). */
  features: readonly FeatureId[];
}

const FREE_FEATURES: readonly FeatureId[] = ["reclassificationAlerts", "qualityAlerts", "lint"];
const STARTER_FEATURES: readonly FeatureId[] = [
  ...FREE_FEATURES,
  "spendTracking",
  "budgetAlerts",
  "frequencyCapAlerts",
  "llmLint",
  "allChannels",
];
const PRO_FEATURES: readonly FeatureId[] = [...STARTER_FEATURES, "actionWebhook", "appealPack", "bspReconciliation"];
const AGENCY_FEATURES: readonly FeatureId[] = [...PRO_FEATURES, "clientWorkspaces", "whiteLabelReports"];
const SCALE_FEATURES: readonly FeatureId[] = [...AGENCY_FEATURES, "customRules", "sso"];

/** Plans in display order. */
export const PLANS: readonly Plan[] = [
  {
    id: "free",
    highlighted: false,
    pricing: { kind: "fixed", monthlyUsd: 0, annualUsd: 0 },
    limits: { wabas: 1, phoneNumbers: 1, monitoredSpendUsd: 300, historyDays: 7, llmLintsPerMonth: 0, members: 1 },
    features: FREE_FEATURES,
  },
  {
    id: "starter",
    highlighted: false,
    pricing: { kind: "fixed", monthlyUsd: 19, annualUsd: 190 },
    limits: { wabas: 1, phoneNumbers: 2, monitoredSpendUsd: 2_000, historyDays: 90, llmLintsPerMonth: 20, members: 1 },
    features: STARTER_FEATURES,
  },
  {
    id: "pro",
    highlighted: true,
    pricing: { kind: "fixed", monthlyUsd: 49, annualUsd: 490 },
    limits: { wabas: 3, phoneNumbers: 10, monitoredSpendUsd: 10_000, historyDays: 365, llmLintsPerMonth: 150, members: 3 },
    features: PRO_FEATURES,
  },
  {
    id: "agency",
    highlighted: false,
    pricing: {
      kind: "fixed",
      monthlyUsd: 149,
      annualUsd: 1_490,
      extraWaba: { included: 10, monthlyUsd: 9, bulkFrom: 51, bulkMonthlyUsd: 6, max: 1_000 },
    },
    limits: {
      wabas: 10,
      phoneNumbers: "unlimited",
      monitoredSpendUsd: 75_000,
      historyDays: 365,
      llmLintsPerMonth: 600,
      members: 10,
    },
    features: AGENCY_FEATURES,
  },
  {
    id: "scale",
    highlighted: false,
    pricing: { kind: "contact" },
    limits: {
      wabas: 10,
      phoneNumbers: "unlimited",
      monitoredSpendUsd: 250_000,
      historyDays: 730,
      llmLintsPerMonth: 2_000,
      members: 25,
    },
    features: SCALE_FEATURES,
  },
  {
    id: "enterprise",
    highlighted: false,
    pricing: { kind: "contact" },
    limits: {
      wabas: "custom",
      phoneNumbers: "custom",
      monitoredSpendUsd: "custom",
      historyDays: "custom",
      llmLintsPerMonth: "custom",
      members: "custom",
    },
    features: [...SCALE_FEATURES, "sla"],
  },
];

/**
 * Regional Bands (ticket 34): a Workspace's band comes from the country codes of its
 * monitored Phone Numbers (backend `billing`, never from the browser). Rule: the band with
 * the smallest discount among those numbers; a number with an unknown country, a country
 * not listed below, or no monitored number at all means band A. So adding one number from
 * a cheaper country never lowers the price.
 */
export type RegionalBandId = "A" | "B" | "C";

export interface RegionalBand {
  id: RegionalBandId;
  /** Whole percent off the list (band A) prices. */
  percentOff: number;
  /** ISO 3166-1 alpha-2 countries of the band (exhaustive; band A = every other country). */
  countries: readonly string[];
}

export const DEFAULT_BAND: RegionalBandId = "A";

export const REGIONAL_BANDS: readonly RegionalBand[] = [
  { id: "A", percentOff: 0, countries: [] },
  {
    id: "B",
    percentOff: 30,
    countries: ["BR", "MX", "CL", "TR", "MY", "TH", "ZA", "JO", "LB", "IQ", "PS", "CR", "PA", "UY", "DO", "KZ"],
  },
  {
    id: "C",
    percentOff: 50,
    countries: [
      "IN", "ID", "VN", "PH", "PK", "BD", "EG", "NG", "CO", "PE", "AR", "LK", "NP", "KE", "GH", "MA", "DZ", "TN",
      "EC", "BO", "PY", "GT", "HN", "SV", "NI", "KH", "UZ", "ET", "TZ", "UG",
    ],
  },
];

/** Largest regional discount (0..1), for the "up to X% off" note. */
export const MAX_REGIONAL_DISCOUNT = Math.max(...REGIONAL_BANDS.map((b) => b.percentOff)) / 100;

/** No Plan is sold monthly below this (payment fees); cheaper regional Plans are annual-only. */
export const MIN_MONTHLY_USD = 15;

function band(id: RegionalBandId): RegionalBand {
  const found = REGIONAL_BANDS.find((b) => b.id === id);
  if (!found) throw new Error(`unknown band ${id}`);
  return found;
}

/** A monthly list amount in a band: whole dollars, half up (same rule as the Paddle prices). */
export function regionalUsd(monthlyListUsd: number, bandId: RegionalBandId): number {
  return Math.round((monthlyListUsd * (100 - band(bandId).percentOff)) / 100);
}

/** Annual billing = 12 months for the price of 10 ("2 months free"). */
export const ANNUAL_MONTHS_PAID = 10;

/** Length of the Pro trial every new Workspace gets (no card). */
export const TRIAL_DAYS = 14;

/** The Plan a trial gives (a new Workspace falls back to Free when it ends). */
export const TRIAL_PLAN: PlanId = "pro";

export function getPlan(id: PlanId): Plan {
  const plan = PLANS.find((p) => p.id === id);
  if (!plan) throw new Error(`unknown plan ${id}`);
  return plan;
}

export interface PlanPrice {
  /** Amount charged per billing cycle. */
  totalUsd: number;
  /** The same amount spread per month (annual / 12). */
  perMonthUsd: number;
}

/** Regional monthly and annual amounts of a Plan's base, or null for "Contact us" Plans. */
function basePrices(id: PlanId, bandId: RegionalBandId): { monthly: number; annual: number } | null {
  const { pricing } = getPlan(id);
  if (pricing.kind === "contact") return null;
  if (bandId === DEFAULT_BAND) return { monthly: pricing.monthlyUsd, annual: pricing.annualUsd };
  const monthly = regionalUsd(pricing.monthlyUsd, bandId);
  return { monthly, annual: monthly * ANNUAL_MONTHS_PAID };
}

/**
 * Price of a Plan's base in a band (default list prices), or null for "Contact us" Plans.
 * Regional annual = 10 regional months. Check `cycleOffered` before selling it.
 */
export function planPrice(id: PlanId, cycle: BillingCycle, bandId: RegionalBandId = DEFAULT_BAND): PlanPrice | null {
  const prices = basePrices(id, bandId);
  if (!prices) return null;
  if (cycle === "monthly") return { totalUsd: prices.monthly, perMonthUsd: prices.monthly };
  return { totalUsd: prices.annual, perMonthUsd: prices.annual / 12 };
}

/** The Plan can be bought on this cycle in this band (no monthly price under $15; Free always). */
export function cycleOffered(id: PlanId, cycle: BillingCycle, bandId: RegionalBandId = DEFAULT_BAND): boolean {
  const prices = basePrices(id, bandId);
  if (!prices) return false;
  if (prices.monthly === 0 || cycle === "annual") return true;
  return prices.monthly >= MIN_MONTHLY_USD;
}

/** What annual billing saves against 12 monthly payments (0 for Free and Contact-us Plans). */
export function annualSavingsUsd(id: PlanId): number {
  const monthly = planPrice(id, "monthly");
  const annual = planPrice(id, "annual");
  if (!monthly || !annual) return 0;
  return monthly.totalUsd * 12 - annual.totalUsd;
}

/** Agency per-WABA prices per month in a band. */
export function agencyTiers(bandId: RegionalBandId = DEFAULT_BAND): ExtraWabaPricing {
  const { pricing } = getPlan("agency");
  if (pricing.kind !== "fixed" || !pricing.extraWaba) throw new Error("agency plan needs per-WABA pricing");
  const tiers = pricing.extraWaba;
  if (bandId === DEFAULT_BAND) return tiers;
  return { ...tiers, monthlyUsd: regionalUsd(tiers.monthlyUsd, bandId), bulkMonthlyUsd: regionalUsd(tiers.bulkMonthlyUsd, bandId) };
}

/** Agency price for a number of client WABAs (base includes 10; tiered price per extra WABA). */
export function agencyPrice(wabas: number, cycle: BillingCycle, bandId: RegionalBandId = DEFAULT_BAND): PlanPrice {
  const base = planPrice("agency", cycle, bandId)!;
  const { included, monthlyUsd, bulkFrom, bulkMonthlyUsd } = agencyTiers(bandId);
  const count = Math.max(0, Math.floor(wabas));
  const regular = Math.max(0, Math.min(count, bulkFrom - 1) - included);
  const bulk = Math.max(0, count - (bulkFrom - 1));
  const extraPerMonth = regular * monthlyUsd + bulk * bulkMonthlyUsd;
  const total = base.totalUsd + extraPerMonth * (cycle === "monthly" ? 1 : ANNUAL_MONTHS_PAID);
  return { totalUsd: total, perMonthUsd: cycle === "monthly" ? total : total / 12 };
}
