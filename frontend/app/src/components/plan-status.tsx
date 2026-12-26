"use client";

// Header Plan badge, the trial banner and the past-due banner. They render nothing
// until billing is loaded, and nothing at all when it failed (billing never blocks
// the app).
import { formatDate } from "@waba/i18n";
import { Badge, cn } from "@waba/ui";
import { CircleAlert, Clock, TriangleAlert } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useId } from "react";
import { Link } from "@/i18n/navigation";
import { useOptionalAccount } from "@/lib/account";
import { useBilling } from "@/lib/billing";
import { PRICING_PATH } from "@/lib/plan-links";
import { ManageBillingButton } from "./manage-billing";

/** From this many days left the banner uses the warning tone. */
const WARN_DAYS = 3;

/** Workspace time zone for dates (UTC outside the gate). */
export function useWorkspaceTimeZone(): string {
  return useOptionalAccount()?.account.workspace.timezone ?? "UTC";
}

export function PlanBadge() {
  const t = useTranslations("plan");
  const billing = useBilling();
  if (billing?.status !== "ready") return null;
  const { plan, trial } = billing.billing;
  const label = trial ? t("badgeTrial", { plan: t(`names.${trial.plan}`) }) : t(`names.${plan}`);
  return (
    <Link href="/plan" aria-label={t("badgeLabel", { plan: label })} className="shrink-0 rounded-sm">
      <Badge tone={trial ? "info" : "neutral"} className="whitespace-nowrap">
        {label}
      </Badge>
    </Link>
  );
}

export function TrialBanner() {
  const t = useTranslations("plan");
  const locale = useLocale();
  const timeZone = useWorkspaceTimeZone();
  const billing = useBilling();
  const titleId = useId();
  if (billing?.status !== "ready" || !billing.billing.trial) return null;
  const { trial, base_plan: basePlan } = billing.billing;
  const warn = trial.days_left <= WARN_DAYS;
  const Icon = warn ? CircleAlert : Clock;

  return (
    <div className="mx-auto max-w-content px-4 pt-4 lg:px-8">
      <section
        aria-labelledby={titleId}
        className={cn(
          "flex flex-wrap items-center gap-x-4 gap-y-2 rounded-md border p-3 text-sm",
          warn ? "border-warning bg-warning-subtle" : "border-info bg-info-subtle",
        )}
      >
        <Icon aria-hidden="true" className={cn("size-5 shrink-0", warn ? "text-warning" : "text-info")} />
        <div className="min-w-0 flex-1 basis-56">
          <p id={titleId} className="font-semibold text-foreground">
            {t("trialDaysLeft", { days: trial.days_left, plan: t(`names.${trial.plan}`) })}
          </p>
          <p className="text-foreground">
            {t("trialEnds", {
              date: formatDate(locale, trial.ends_at * 1000, timeZone),
              basePlan: t(`names.${basePlan}`),
            })}
          </p>
        </div>
        <Link
          href={PRICING_PATH}
          className="inline-flex min-h-9 items-center rounded-md border border-border-strong bg-surface px-3 font-medium text-foreground hover:bg-surface-muted"
        >
          {t("comparePlans")}
        </Link>
      </section>
    </div>
  );
}

/** A renewal payment failed: the Plan stays while Paddle retries; ask to fix the payment method. */
export function PastDueBanner() {
  const t = useTranslations("plan.pastDueBanner");
  const tp = useTranslations("plan");
  const billing = useBilling();
  const titleId = useId();
  if (billing?.status !== "ready" || billing.billing.subscription?.status !== "past_due") return null;
  const { plan } = billing.billing.subscription;
  return (
    <div className="mx-auto max-w-content px-4 pt-4 lg:px-8">
      <section
        aria-labelledby={titleId}
        className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-md border border-warning bg-warning-subtle p-3 text-sm"
      >
        <TriangleAlert aria-hidden="true" className="size-5 shrink-0 text-warning" />
        <div className="min-w-0 flex-1 basis-56">
          <p id={titleId} className="font-semibold text-foreground">
            {t("title")}
          </p>
          <p className="text-foreground">{t("body", { plan: tp(`names.${plan}`) })}</p>
        </div>
        <ManageBillingButton label={t("action")} />
      </section>
    </div>
  );
}
