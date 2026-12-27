// Plan catalog: the single source of Plans, list prices (USD, regional band A),
// Entitlements and feature lists. Used by the landing pricing section and the
// app pricing page. Example values: replace them with the product's own Plans.
//
// Feature and limit ids are stable keys; every consumer translates them in its own
// catalog under `plans.features.<FeatureId>` (no UI text lives here).

export type PlanId = "free" | "starter" | "pro" | "agency" | "scale" | "enterprise";
export type BillingCycle = "monthly" | "annual";

export const BILLING_CYCLES: readonly BillingCycle[] = ["monthly", "annual"];

export type FeatureId =
  | "dashboards"
  | "emailAlerts"
  | "usageReports"
  | "usageAlerts"
  | "scheduledReports"
  | "dataExport"
  | "aiAssistant"
  | "allChannels"
  | "outgoingWebhooks"
  | "apiAccess"
  | "advancedAnalytics"
  | "clientWorkspaces"
  | "whiteLabelReports"
  | "customRules"
  | "sso"
  | "sla";

/** A number, or "unlimited" / "custom" where the Plan has no fixed cap. */
export type LimitValue = number | "unlimited" | "custom";

export interface PlanLimits {
  projects: LimitValue;
  integrations: LimitValue;
  /** Metered usage per month, USD (a band). Going over never blocks the Workspace. */
  meteredUsageUsd: LimitValue;
  historyDays: LimitValue;
  aiCreditsPerMonth: LimitValue;
  members: LimitValue;
}

export interface ExtraProjectPricing {
  /** projects included in the base price. */
  included: number;
  /** Price per extra project per month, from project `included + 1`. */
  monthlyUsd: number;
  /** Lower per-project price per month from this project number on. */
  bulkFrom: number;
  bulkMonthlyUsd: number;
  /** Most projects one self-serve checkout buys (more: contact sales). */
  max: number;
}

export type PlanPricing =
  | { kind: "fixed"; monthlyUsd: number; annualUsd: number; extraProject?: ExtraProjectPricing }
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

const FREE_FEATURES: readonly FeatureId[] = ["dashboards", "emailAlerts", "dataExport"];
const STARTER_FEATURES: readonly FeatureId[] = [
  ...FREE_FEATURES,
  "usageReports",
  "usageAlerts",
  "scheduledReports",
  "aiAssistant",
  "allChannels",
];
const PRO_FEATURES: readonly FeatureId[] = [...STARTER_FEATURES, "outgoingWebhooks", "apiAccess", "advancedAnalytics"];
const AGENCY_FEATURES: readonly FeatureId[] = [...PRO_FEATURES, "clientWorkspaces", "whiteLabelReports"];
const SCALE_FEATURES: readonly FeatureId[] = [...AGENCY_FEATURES, "customRules", "sso"];

/** Plans in display order. */
export const PLANS: readonly Plan[] = [
  {
    id: "free",
    highlighted: false,
    pricing: { kind: "fixed", monthlyUsd: 0, annualUsd: 0 },
    limits: { projects: 1, integrations: 1, meteredUsageUsd: 300, historyDays: 7, aiCreditsPerMonth: 0, members: 1 },
    features: FREE_FEATURES,
  },
  {
    id: "starter",
    highlighted: false,
    pricing: { kind: "fixed", monthlyUsd: 19, annualUsd: 190 },
    limits: { projects: 1, integrations: 2, meteredUsageUsd: 2_000, historyDays: 90, aiCreditsPerMonth: 20, members: 1 },
    features: STARTER_FEATURES,
  },
  {
    id: "pro",
    highlighted: true,
    pricing: { kind: "fixed", monthlyUsd: 49, annualUsd: 490 },
    limits: { projects: 3, integrations: 10, meteredUsageUsd: 10_000, historyDays: 365, aiCreditsPerMonth: 150, members: 3 },
    features: PRO_FEATURES,
  },
  {
    id: "agency",
    highlighted: false,
    pricing: {
      kind: "fixed",
      monthlyUsd: 149,
      annualUsd: 1_490,
      extraProject: { included: 10, monthlyUsd: 9, bulkFrom: 51, bulkMonthlyUsd: 6, max: 1_000 },
    },
    limits: {
      projects: 10,
      integrations: "unlimited",
      meteredUsageUsd: 75_000,
      historyDays: 365,
      aiCreditsPerMonth: 600,
      members: 10,
    },
    features: AGENCY_FEATURES,
  },
  {
    id: "scale",
    highlighted: false,
    pricing: { kind: "contact" },
    limits: {
      projects: 10,
      integrations: "unlimited",
      meteredUsageUsd: 250_000,
      historyDays: 730,
      aiCreditsPerMonth: 2_000,
      members: 25,
    },
    features: SCALE_FEATURES,
  },
  {
    id: "enterprise",
    highlighted: false,
    pricing: { kind: "contact" },
    limits: {
      projects: "custom",
      integrations: "custom",
      meteredUsageUsd: "custom",
      historyDays: "custom",
      aiCreditsPerMonth: "custom",
      members: "custom",
    },
    features: [...SCALE_FEATURES, "sla"],
  },
];

/**
 * Regional pricing bands, picked from the billing country.
 * Exact local prices are set in Paddle;
 * these are the headline discounts shown on the pricing page.
 */
export type RegionalBandId = "A" | "B" | "C";

export interface RegionalBand {
  id: RegionalBandId;
  /** Discount on band A list prices, 0..1. */
  discount: number;
  /** Example ISO 3166-1 alpha-2 countries (not exhaustive). */
  exampleCountries: readonly string[];
}

export const REGIONAL_BANDS: readonly RegionalBand[] = [
  { id: "A", discount: 0, exampleCountries: ["US", "CA", "GB", "DE", "FR", "AU", "AE", "SA", "IL", "SG"] },
  { id: "B", discount: 0.3, exampleCountries: ["BR", "MX", "CL", "TR", "MY", "TH", "ZA"] },
  { id: "C", discount: 0.5, exampleCountries: ["IN", "ID", "VN", "PH", "PK", "BD", "EG", "NG", "CO", "PE", "AR"] },
];

/** Largest regional discount, for the "up to X% off" note. */
export const MAX_REGIONAL_DISCOUNT = Math.max(...REGIONAL_BANDS.map((b) => b.discount));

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

/** List price (band A) of a Plan's base, or null for "Contact us" Plans. */
export function planPrice(id: PlanId, cycle: BillingCycle): PlanPrice | null {
  const { pricing } = getPlan(id);
  if (pricing.kind === "contact") return null;
  if (cycle === "monthly") return { totalUsd: pricing.monthlyUsd, perMonthUsd: pricing.monthlyUsd };
  return { totalUsd: pricing.annualUsd, perMonthUsd: pricing.annualUsd / 12 };
}

/** What annual billing saves against 12 monthly payments (0 for Free and Contact-us Plans). */
export function annualSavingsUsd(id: PlanId): number {
  const monthly = planPrice(id, "monthly");
  const annual = planPrice(id, "annual");
  if (!monthly || !annual) return 0;
  return monthly.totalUsd * 12 - annual.totalUsd;
}

/** Agency price for a number of client projects (base includes 10; tiered price per extra project). */
export function agencyPrice(projects: number, cycle: BillingCycle): PlanPrice {
  const { pricing } = getPlan("agency");
  if (pricing.kind !== "fixed" || !pricing.extraProject) throw new Error("agency plan needs per-project pricing");
  const { included, monthlyUsd, bulkFrom, bulkMonthlyUsd } = pricing.extraProject;
  const count = Math.max(0, Math.floor(projects));
  const regular = Math.max(0, Math.min(count, bulkFrom - 1) - included);
  const bulk = Math.max(0, count - (bulkFrom - 1));
  const extraPerMonth = regular * monthlyUsd + bulk * bulkMonthlyUsd;
  if (cycle === "monthly") {
    const total = pricing.monthlyUsd + extraPerMonth;
    return { totalUsd: total, perMonthUsd: total };
  }
  const total = pricing.annualUsd + extraPerMonth * ANNUAL_MONTHS_PAID;
  return { totalUsd: total, perMonthUsd: total / 12 };
}
