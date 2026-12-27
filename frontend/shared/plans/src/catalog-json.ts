// The Plan catalog as JSON for the backend (`catalog.json`, read by a Rust parity test).
// snake_case keys, Plans in display order. Regenerate: `pnpm --filter @waba/plans export:catalog`.
import {
  agencyTiers,
  ANNUAL_MONTHS_PAID,
  cycleOffered,
  type LimitValue,
  MIN_MONTHLY_USD,
  PLANS,
  type PlanLimits,
  planPrice,
  REGIONAL_BANDS,
  TRIAL_DAYS,
  TRIAL_PLAN,
} from "./catalog.ts";

const snake = (id: string) => id.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

const LIMIT_KEYS: readonly (keyof PlanLimits)[] = [
  "wabas",
  "phoneNumbers",
  "monitoredSpendUsd",
  "historyDays",
  "llmLintsPerMonth",
  "members",
];

export function catalogJson(): string {
  const catalog = {
    trial_days: TRIAL_DAYS,
    trial_plan: TRIAL_PLAN,
    plans: PLANS.map((plan) => ({
      id: plan.id,
      contact_only: plan.pricing.kind === "contact",
      limits: Object.fromEntries(LIMIT_KEYS.map((k): [string, LimitValue] => [snake(k), plan.limits[k]])),
      features: plan.features.map(snake),
      // Agency WABA tiers: the backend sets the Paddle quantities and the WABA Entitlement from them.
      ...(plan.pricing.kind === "fixed" && plan.pricing.extraWaba
        ? {
            extra_waba: {
              included: plan.pricing.extraWaba.included,
              monthly_usd: plan.pricing.extraWaba.monthlyUsd,
              bulk_from: plan.pricing.extraWaba.bulkFrom,
              bulk_monthly_usd: plan.pricing.extraWaba.bulkMonthlyUsd,
              max: plan.pricing.extraWaba.max,
            },
          }
        : {}),
    })),
    min_monthly_usd: MIN_MONTHLY_USD,
    annual_months_paid: ANNUAL_MONTHS_PAID,
    regional_bands: REGIONAL_BANDS.map((b) => ({ id: b.id, percent_off: b.percentOff, countries: b.countries })),
    // What each band sells (whole USD; monthly null = annual-only). The backend computes the
    // same table and checks it; the Paddle prices must match it (runbook).
    prices: REGIONAL_BANDS.flatMap((b) =>
      PLANS.filter((p) => p.pricing.kind === "fixed" && p.pricing.monthlyUsd > 0).map((p) => ({
        band: b.id,
        plan: p.id,
        monthly: cycleOffered(p.id, "monthly", b.id) ? planPrice(p.id, "monthly", b.id)!.totalUsd : null,
        annual: planPrice(p.id, "annual", b.id)!.totalUsd,
        ...(p.id === "agency"
          ? { extra_waba_monthly: agencyTiers(b.id).monthlyUsd, bulk_waba_monthly: agencyTiers(b.id).bulkMonthlyUsd }
          : {}),
      })),
    ),
  };
  return `${JSON.stringify(catalog, null, 2)}\n`;
}
