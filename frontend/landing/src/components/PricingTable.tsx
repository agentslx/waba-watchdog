// Pricing island: monthly/annual toggle over the shared Plan catalog.
// Server-rendered at build time (crawlable), hydrated when scrolled into view.
import { cn } from "@saas-template/ui";
import {
  agencyPrice,
  type BillingCycle,
  BILLING_CYCLES,
  type FeatureId,
  type Plan,
  type PlanId,
  PLANS,
  planPrice,
} from "@saas-template/plans";
import { useId, useState } from "react";
import type { LandingLocale, LandingMessages } from "../lib/i18n.ts";
import { createTranslator, type MessageKey } from "../lib/translator.ts";
import checkSvg from "@phosphor-icons/core/assets/regular/check.svg?raw";
import { usd } from "../lib/format.ts";

type PricingMessages = Pick<LandingMessages, "pricing">;
type Key = MessageKey<PricingMessages>;

export interface PricingTableProps {
  locale: LandingLocale;
  messages: PricingMessages;
  signUpUrl: string;
  contactUrl: string;
}

const CARD_PLANS: readonly PlanId[] = ["free", "starter", "pro", "agency"];

const capitalize = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const nameKey = (id: PlanId) => `pricing.${id}Name` as Key;
const taglineKey = (id: PlanId) => `pricing.${id}Tagline` as Key;
const featureKey = (id: FeatureId) => `pricing.feature${capitalize(id)}` as Key;

/** Whole dollars stay whole ($49); monthly equivalents of annual prices keep cents ($40.83). */
const price = (locale: LandingLocale, amount: number) => usd(locale, amount, Number.isInteger(amount) ? 0 : 2);

function CheckIcon() {
  return (
    <span
      aria-hidden="true"
      className="mt-0.5 inline-flex size-4 shrink-0 text-success [&>svg]:size-full"
      dangerouslySetInnerHTML={{ __html: checkSvg }}
    />
  );
}

function limitLines(plan: Plan, locale: LandingLocale, t: (k: Key, v?: Record<string, string | number>) => string) {
  const { limits, pricing } = plan;
  const lines: string[] = [];
  if (pricing.kind === "fixed" && pricing.extraProject) {
    lines.push(t("pricing.limitClientProjects", { count: pricing.extraProject.included }));
    lines.push(t("pricing.limitExtraProject", { amount: price(locale, pricing.extraProject.monthlyUsd) }));
  } else if (typeof limits.projects === "number") {
    lines.push(t("pricing.limitProjects", { count: limits.projects }));
  }
  if (limits.integrations === "unlimited") lines.push(t("pricing.limitUnlimitedIntegrations"));
  else if (typeof limits.integrations === "number") lines.push(t("pricing.limitIntegrations", { count: limits.integrations }));
  if (typeof limits.meteredUsageUsd === "number") {
    lines.push(t("pricing.limitMeteredUsage", { amount: price(locale, limits.meteredUsageUsd) }));
  }
  if (typeof limits.historyDays === "number") {
    lines.push(
      limits.historyDays % 365 === 0
        ? t("pricing.limitHistoryYears", { count: limits.historyDays / 365 })
        : t("pricing.limitHistoryDays", { count: limits.historyDays }),
    );
  }
  if (typeof limits.aiCreditsPerMonth === "number" && limits.aiCreditsPerMonth > 0) {
    lines.push(t("pricing.limitAiCredits", { count: limits.aiCreditsPerMonth }));
  }
  if (typeof limits.members === "number") lines.push(t("pricing.limitMembers", { count: limits.members }));
  return lines;
}

export default function PricingTable({ locale, messages, signUpUrl, contactUrl }: PricingTableProps) {
  const t = createTranslator(messages, locale);
  const [cycle, setCycle] = useState<BillingCycle>("monthly");
  const groupName = useId();
  const cycleLabel: Record<BillingCycle, string> = { monthly: t("pricing.monthly"), annual: t("pricing.annual") };

  return (
    <div>
      <fieldset className="mx-auto flex w-fit flex-col items-center gap-2">
        <legend className="sr-only">{t("pricing.cycleLegend")}</legend>
        <div className="inline-flex rounded-lg border border-border bg-surface p-1 shadow-card">
          {BILLING_CYCLES.map((c) => (
            <label
              key={c}
              className={cn(
                "relative flex min-h-10 cursor-pointer items-center gap-2 rounded-md px-4 button-sm transition-colors duration-300",
                "has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-ring",
                cycle === c ? "bg-primary text-on-primary" : "text-muted-foreground hover:text-foreground",
              )}
            >
              <input
                type="radio"
                name={groupName}
                value={c}
                checked={cycle === c}
                onChange={() => setCycle(c)}
                className="sr-only"
              />
              {cycleLabel[c]}
              {c === "annual" && (
                <span
                  className={cn(
                    "rounded-sm px-1.5 py-0.5 caption-3",
                    cycle === c ? "bg-on-primary text-primary" : "bg-success-subtle text-success",
                  )}
                >
                  {t("pricing.annualBadge")}
                </span>
              )}
            </label>
          ))}
        </div>
      </fieldset>

      <ul className="mt-10 grid gap-4 md:grid-cols-2 xl:grid-cols-4">
        {CARD_PLANS.map((id) => {
          const plan = PLANS.find((p) => p.id === id)!;
          const amount = id === "agency" ? agencyPrice(10, cycle) : planPrice(id, cycle)!;
          const isFree = amount.totalUsd === 0;
          return (
            <li
              key={id}
              data-plan={id}
              className={cn(
                "relative flex flex-col rounded-lg border bg-surface p-6 shadow-card",
                plan.highlighted ? "border-2 border-primary" : "border-border",
              )}
            >
              {plan.highlighted && (
                <span className="absolute -top-3 start-6 rounded-sm bg-primary px-2 py-0.5 caption-3 text-on-primary">
                  {t("pricing.mostPopular")}
                </span>
              )}
              <h3 className="heading-6 text-foreground">{t(nameKey(id))}</h3>
              <p className="mt-1 body-6 text-muted-foreground">{t(taglineKey(id))}</p>
              <p className="mt-6 flex items-baseline gap-2">
                <span className="heading-3 tabular-nums text-foreground" data-testid={`price-${id}`}>
                  {price(locale, amount.perMonthUsd)}
                </span>
                <span className="body-6 text-muted-foreground">{t("pricing.perMonth")}</span>
              </p>
              <p className="mt-1 min-h-5 caption-5 text-muted-foreground" data-testid={`billing-${id}`}>
                {isFree
                  ? t("pricing.freeForever")
                  : cycle === "annual"
                    ? t("pricing.billedYearly", { amount: price(locale, amount.totalUsd) })
                    : t("pricing.billedMonthly")}
              </p>
              <a
                href={signUpUrl}
                className={cn(
                  "mt-6 inline-flex min-h-11 items-center justify-center rounded-md px-4 button-md transition-colors duration-300 active:scale-[0.98]",
                  plan.highlighted
                    ? "bg-primary text-on-primary hover:bg-primary-hover"
                    : "border border-border-strong bg-surface text-foreground hover:bg-surface-muted",
                )}
              >
                {isFree ? t("pricing.ctaFree") : t("pricing.ctaTrial")}
              </a>
              <ul className="mt-6 space-y-2 border-t border-border pt-6">
                {limitLines(plan, locale, t).map((line) => (
                  <li key={line} className="body-6 font-medium text-foreground">
                    {line}
                  </li>
                ))}
              </ul>
              <p className="mt-6 caption-3 uppercase tracking-wide text-muted-foreground">{t("pricing.includes")}</p>
              <ul className="mt-3 space-y-2">
                {plan.features.map((f) => (
                  <li key={f} className="flex items-start gap-2 body-6 text-foreground">
                    <CheckIcon />
                    <span>{t(featureKey(f))}</span>
                  </li>
                ))}
              </ul>
            </li>
          );
        })}
      </ul>

      <div className="mt-4 flex flex-col gap-4 rounded-lg border border-border bg-surface p-6 shadow-card md:flex-row md:items-center">
        <div className="md:me-auto">
          <h3 className="title-2 text-foreground">{t("pricing.contactTitle")}</h3>
          <p className="mt-1 max-w-[680px] body-6 text-muted-foreground">{t("pricing.contactBody")}</p>
        </div>
        <a
          href={contactUrl}
          className="inline-flex min-h-11 shrink-0 items-center justify-center rounded-md border border-border-strong bg-surface px-4 button-md text-foreground transition-colors duration-300 hover:bg-surface-muted"
        >
          {t("pricing.ctaContact")}
        </a>
      </div>
    </div>
  );
}
