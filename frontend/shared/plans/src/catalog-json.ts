// The Plan catalog as JSON for the backend (`catalog.json`, read by a Rust parity test).
// snake_case keys, Plans in display order. Regenerate: `pnpm --filter @waba/plans export:catalog`.
import { type LimitValue, PLANS, type PlanLimits, TRIAL_DAYS, TRIAL_PLAN } from "./catalog.ts";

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
  };
  return `${JSON.stringify(catalog, null, 2)}\n`;
}
