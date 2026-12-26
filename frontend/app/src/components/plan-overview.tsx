"use client";

// Body of the Plan page: current Plan and trial, usage against each Entitlement
// this month, included features. Over a limit shows an upgrade prompt only:
// monitoring and Alerts never stop.
import { formatCurrency, formatDate, formatNumber } from "@waba/i18n";
import { TRIAL_PLAN } from "@waba/plans";
import { Badge, Button, Callout, Card, cn, Spinner } from "@waba/ui";
import { Check, CircleAlert, TriangleAlert } from "lucide-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useId } from "react";
import type { Billing, LimitValue, MeteredEntitlement } from "@/lib/api";
import { useBilling } from "@/lib/billing";
import { featureIds, pricingUrl } from "@/lib/plan-links";
import { useWorkspaceTimeZone } from "./plan-status";

type RowKey = "wabas" | "phoneNumbers" | "monitoredSpend" | "llmLints" | "members";

interface Row {
  key: RowKey;
  used: number;
  limit: LimitValue;
  over: boolean;
  money: boolean;
}

const METERED: readonly { key: RowKey; entitlement: MeteredEntitlement; usage: keyof Omit<Billing["usage"], "period"> }[] =
  [
    { key: "wabas", entitlement: "wabas", usage: "wabas" },
    { key: "phoneNumbers", entitlement: "phone_numbers", usage: "phone_numbers" },
    { key: "monitoredSpend", entitlement: "monitored_spend_usd", usage: "monitored_spend_usd" },
    { key: "llmLints", entitlement: "llm_lints_per_month", usage: "llm_lints" },
    { key: "members", entitlement: "members", usage: "members" },
  ];

const rowsOf = (billing: Billing): Row[] =>
  METERED.map(({ key, entitlement, usage }) => ({
    key,
    used: billing.usage[usage],
    limit: billing.entitlements.limits[entitlement],
    over: billing.over_limit[entitlement],
    money: key === "monitoredSpend",
  }));

function useFormatValue() {
  const locale = useLocale();
  return (row: Row, value: number) => (row.money ? formatCurrency(locale, value, "USD") : formatNumber(locale, value));
}

const linkClass =
  "inline-flex min-h-10 items-center justify-center rounded-md px-4 text-sm font-medium transition-colors";

function OverLimitPrompt({ rows }: { rows: Row[] }) {
  const t = useTranslations("plan");
  const locale = useLocale();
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
          <a href={pricingUrl(locale)} className={cn(linkClass, "bg-primary text-on-primary hover:bg-primary-hover")}>
            {t("upgrade")}
          </a>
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
          <a
            href={pricingUrl(locale)}
            className={cn(linkClass, "mt-4 border border-border-strong bg-surface text-foreground hover:bg-surface-muted")}
          >
            {t("comparePlans")}
          </a>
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
