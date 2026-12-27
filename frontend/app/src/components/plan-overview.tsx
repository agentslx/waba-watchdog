"use client";

// Body of the Plan page: current Plan, trial and paid Subscription (Paddle), usage
// against each Entitlement this month, included features. Over a limit shows an
// upgrade prompt only: the Workspace never stops working. Back from a Paddle checkout
// (`?checkout=success`) it confirms the payment while the webhook updates the Plan.
import { formatCurrency, formatDate, formatNumber, formatPercent } from "@saas-template/i18n";
import { TRIAL_PLAN } from "@saas-template/plans";
import { Badge, Button, Callout, Card, cn, Spinner } from "@saas-template/ui";
import { Check, CircleAlert, CircleCheck, TriangleAlert } from "lucide-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useEffect, useId, useState } from "react";
import { Link } from "@/i18n/navigation";
import type { Billing, LimitValue, MeteredEntitlement } from "@/lib/api";
import { useBilling } from "@/lib/billing";
import { featureIds, PRICING_PATH } from "@/lib/plan-links";
import { ManageBillingButton } from "./manage-billing";
import { useWorkspaceTimeZone } from "./plan-status";

type RowKey = "projects" | "integrations" | "meteredUsage" | "aiCredits" | "members";

interface Row {
  key: RowKey;
  used: number;
  limit: LimitValue;
  over: boolean;
  money: boolean;
}

const METERED: readonly { key: RowKey; entitlement: MeteredEntitlement; usage: keyof Omit<Billing["usage"], "period"> }[] =
  [
    { key: "projects", entitlement: "projects", usage: "projects" },
    { key: "integrations", entitlement: "integrations", usage: "integrations" },
    { key: "meteredUsage", entitlement: "metered_usage_usd", usage: "metered_usage_usd" },
    { key: "aiCredits", entitlement: "ai_credits_per_month", usage: "ai_credits" },
    { key: "members", entitlement: "members", usage: "members" },
  ];

const rowsOf = (billing: Billing): Row[] =>
  METERED.map(({ key, entitlement, usage }) => ({
    key,
    used: billing.usage[usage],
    limit: billing.entitlements.limits[entitlement],
    over: billing.over_limit[entitlement],
    money: key === "meteredUsage",
  }));

function useFormatValue() {
  const locale = useLocale();
  return (row: Row, value: number) => (row.money ? formatCurrency(locale, value, "USD") : formatNumber(locale, value));
}

const linkClass =
  "inline-flex min-h-10 items-center justify-center rounded-md px-4 text-sm font-medium transition-colors";

function OverLimitPrompt({ rows }: { rows: Row[] }) {
  const t = useTranslations("plan");
  const format = useFormatValue();
  const titleId = useId();
  return (
    <section aria-labelledby={titleId} className="mb-6 rounded-md border border-warning bg-warning-subtle p-4 text-sm">
      <div className="flex gap-3">
        <TriangleAlert aria-hidden="true" className="mt-0.5 size-5 shrink-0 text-warning" />
        <div className="min-w-0 flex-1 space-y-2 text-foreground">
          <h2 id={titleId} className="font-semibold">
            {t("overLimit.title")}
          </h2>
          <p>{t("overLimit.body")}</p>
          <ul className="list-disc space-y-1 ps-5">
            {rows.map((row) => (
              <li key={row.key}>
                {t("overLimit.item", {
                  entitlement: t(`usage.${row.key}`),
                  used: format(row, row.used),
                  limit: typeof row.limit === "number" ? format(row, row.limit) : t(`usage.${row.limit}`),
                })}
              </li>
            ))}
          </ul>
          <Link href={PRICING_PATH} className={cn(linkClass, "bg-primary text-on-primary hover:bg-primary-hover")}>
            {t("upgrade")}
          </Link>
        </div>
      </div>
    </section>
  );
}

function UsageRow({ row }: { row: Row }) {
  const t = useTranslations("plan.usage");
  const format = useFormatValue();
  const textId = useId();
  const label = t(row.key);
  const numeric = typeof row.limit === "number" && row.limit > 0 ? row.limit : null;

  let text: string;
  if (row.limit === "unlimited" || row.limit === "custom") text = t("used", { used: format(row, row.used) });
  else if (numeric === null) text = t("notIncluded");
  else text = t("ofLimit", { used: format(row, row.used), limit: format(row, numeric) });

  return (
    <li className="py-3">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1">
        <span className="font-medium text-foreground">{label}</span>
        <span className="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
          <span id={textId} className="tabular-nums">
            {text}
          </span>
          {row.limit === "unlimited" || row.limit === "custom" ? <Badge>{t(row.limit)}</Badge> : null}
          {row.over ? (
            <Badge tone="danger">
              <CircleAlert aria-hidden="true" className="size-3.5" />
              {t("overLimit")}
            </Badge>
          ) : null}
        </span>
      </div>
      {numeric !== null ? (
        <div
          role="meter"
          aria-label={label}
          aria-describedby={textId}
          aria-valuemin={0}
          aria-valuemax={numeric}
          aria-valuenow={Math.min(row.used, numeric)}
          aria-valuetext={text}
          className="mt-2 h-2 overflow-hidden rounded-full bg-surface-muted"
        >
          <div
            className={cn("h-full rounded-full", row.over ? "bg-danger" : "bg-primary")}
            style={{ inlineSize: `${Math.min(100, (row.used / numeric) * 100)}%` }}
          />
        </div>
      ) : null}
    </li>
  );
}

function SubscriptionDetails({ billing }: { billing: Billing }) {
  const t = useTranslations("plan.subscription");
  const tp = useTranslations("plan");
  const locale = useLocale();
  const timeZone = useWorkspaceTimeZone();
  const s = billing.subscription;
  const founding = billing.founding_offer;
  const foundingText = founding?.member ? tp("foundingMember", { percent: formatPercent(locale, founding.percent_off / 100) }) : null;
  if (!s) return null;
  const date = s.current_period_ends_at ? formatDate(locale, s.current_period_ends_at * 1000, timeZone) : null;
  let status: string;
  if (s.status === "past_due") status = t("pastDue");
  else if (s.status === "canceled") status = t("canceled");
  else if (s.status === "paused") status = t("paused");
  else if (s.cancel_at_period_end && date) status = t("endsOn", { date });
  else status = date ? t("renewsOn", { date }) : t("active");
  return (
    <section className="mt-6 space-y-2 border-t border-border pt-4 text-sm text-foreground">
      <h3 className="font-medium text-muted-foreground">{t("title")}</h3>
      {s.status !== "canceled" ? (
        <p>
          {t(s.cycle === "annual" ? "billedAnnually" : "billedMonthly")}
          {s.plan === "agency" ? <span className="block">{t("projects", { count: s.projects })}</span> : null}
        </p>
      ) : null}
      {foundingText && s.status !== "canceled" ? <p className="text-success">{foundingText}</p> : null}
      <p className={s.status === "past_due" ? "flex items-start gap-2 font-medium text-warning" : undefined}>
        {s.status === "past_due" ? <TriangleAlert aria-hidden="true" className="mt-0.5 size-4 shrink-0" /> : null}
        <span>{status}</span>
      </p>
      <ManageBillingButton label={t("manage")} />
    </section>
  );
}

/** Shown once after Paddle sends the user back from a paid checkout. */
function CheckoutReturned() {
  const t = useTranslations("plan");
  const billing = useBilling();
  const [returned, setReturned] = useState(false);
  useEffect(() => {
    const url = new URL(window.location.href);
    if (url.searchParams.get("checkout") !== "success") return;
    setReturned(true);
    // Shown once: a reload or a shared link must not confirm the payment again.
    url.searchParams.delete("checkout");
    window.history.replaceState(window.history.state, "", url.pathname + url.search + url.hash);
    // The webhook usually lands within seconds: read the Plan again.
    const timer = setTimeout(() => void billing?.refresh(), 3000);
    return () => clearTimeout(timer);
    // Once, on the return from Paddle (the address is read and cleaned here).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  if (!returned) return null;
  return (
    <div className="mb-6">
      <Callout tone="success" role="status" title={t("checkoutSuccessTitle")} icon={<CircleCheck className="size-5" />}>
        {t("checkoutSuccess")}
      </Callout>
    </div>
  );
}

function PlanDetails({ billing }: { billing: Billing }) {
  const t = useTranslations("plan");
  const locale = useLocale();
  const format = useFormatter();
  const timeZone = useWorkspaceTimeZone();
  const rows = rowsOf(billing);
  const over = rows.filter((r) => r.over);
  const { trial, trial_ended_at: trialEndedAt } = billing;
  const date = (unixSeconds: number) => formatDate(locale, unixSeconds * 1000, timeZone);
  const [year, month] = billing.usage.period.split("-").map(Number);
  const period = format.dateTime(new Date(Date.UTC(year ?? 1970, (month ?? 1) - 1, 1)), {
    year: "numeric",
    month: "long",
    timeZone: "UTC",
  });
  const history = billing.entitlements.limits.history_days;
  const features = featureIds(billing.entitlements.features);

  return (
    <>
      <CheckoutReturned />
      {billing.any_over_limit && over.length > 0 ? <OverLimitPrompt rows={over} /> : null}

      <div className="grid gap-6 lg:grid-cols-3">
        <Card className="p-6 lg:col-span-1 lg:self-start">
          <h2 className="text-sm font-medium text-muted-foreground">{t("current.title")}</h2>
          <p className="mt-1 flex flex-wrap items-center gap-2 text-2xl font-semibold text-foreground">
            {t(`names.${billing.plan}`)}
            {trial ? <Badge tone="info">{t("current.trialStatus")}</Badge> : null}
            {!trial && trialEndedAt ? <Badge>{t("current.trialEndedStatus")}</Badge> : null}
          </p>
          {trial ? (
            <p className="mt-3 text-sm text-foreground">
              {t("current.trialActive", {
                plan: t(`names.${trial.plan}`),
                date: date(trial.ends_at),
                basePlan: t(`names.${billing.base_plan}`),
              })}
            </p>
          ) : null}
          {!trial && trialEndedAt ? (
            <p className="mt-3 text-sm text-foreground">
              {t("current.trialEnded", {
                plan: t(`names.${TRIAL_PLAN}`),
                date: date(trialEndedAt),
                basePlan: t(`names.${billing.plan}`),
              })}
            </p>
          ) : null}
          <Link
            href={PRICING_PATH}
            className={cn(linkClass, "mt-4 border border-border-strong bg-surface text-foreground hover:bg-surface-muted")}
          >
            {billing.subscription && billing.subscription.status !== "canceled" ? t("changePlan") : t("comparePlans")}
          </Link>
          <SubscriptionDetails billing={billing} />
        </Card>

        <Card className="p-6 lg:col-span-2">
          <h2 className="text-base font-semibold text-foreground">{t("usage.title")}</h2>
          <p className="mt-1 text-sm text-muted-foreground">{t("usage.period", { month: period })}</p>
          <ul className="mt-2 divide-y divide-border">
            {rows.map((row) => (
              <UsageRow key={row.key} row={row} />
            ))}
            <li className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-3">
              <span className="font-medium text-foreground">{t("usage.history")}</span>
              <span className="text-sm text-muted-foreground">
                {typeof history === "number" ? t("usage.historyDays", { count: history }) : t(`usage.${history}`)}
              </span>
            </li>
          </ul>
        </Card>
      </div>

      <Card className="mt-6 p-6">
        <h2 className="text-base font-semibold text-foreground">{t("featuresTitle")}</h2>
        <ul className="mt-3 grid gap-2 text-sm text-foreground sm:grid-cols-2">
          {features.map((id) => (
            <li key={id} className="flex items-start gap-2">
              <Check aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-success" />
              <span>{t(`features.${id}`)}</span>
            </li>
          ))}
        </ul>
      </Card>
    </>
  );
}

export function PlanOverview() {
  const t = useTranslations();
  const billing = useBilling();
  if (!billing || billing.status === "loading") return <Spinner label={t("auth.loading")} />;
  if (billing.status === "error") {
    return (
      <div className="max-w-2xl">
        <Callout tone="danger" role="alert" title={t("plan.loadFailed")} icon={<CircleAlert className="size-5" />}>
          {t(`errors.${billing.code}`)}
        </Callout>
        <Button className="mt-4" onClick={billing.retry}>
          {t("errors.retry")}
        </Button>
      </div>
    );
  }
  return <PlanDetails billing={billing.billing} />;
}
