"use client";

// Spend dashboard (ticket 29): Estimated Spend at list rate from webhook message
// statuses. Loads today per currency, the last 7 days and one breakdown for today
// (WABA, Phone Number, Market or Category), plus the daily Meta vs estimate check
// (ticket 31). Rows are shown in the Workspace Currency when a daily FX rate exists
// (converted rows are labelled). Amounts stay per currency and are never summed
// across currencies; unpriced messages are shown separately. No feature flag: this
// is core product.
import { formatCurrency, formatDate, formatNumber, formatPercent } from "@waba/i18n";
import { Button, Callout, Card, EmptyState, Field, Select, Spinner } from "@waba/ui";
import { CircleAlert, Info, TriangleAlert, Wallet } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import { useAuth } from "@/lib/auth/context";
import {
  authorizedSpend,
  getSpendBreakdown,
  getSpendDays,
  getSpendReconcile,
  getSpendToday,
  microsToAmount,
  SPEND_DIMENSIONS,
  SpendApiError,
  type SpendBreakdown,
  type SpendDay,
  type SpendDimension,
  type SpendErrorCode,
  type SpendReconcileDay,
  type SpendToday,
  type SpendTotals,
} from "@/lib/spend-api";
import { BspReconciliationCard } from "./bsp-reconciliation";

const codeOf = (e: unknown): SpendErrorCode => (e instanceof SpendApiError ? e.code : "generic");

const isZero = (row: SpendTotals) =>
  row.micros === 0 && row.messages === 0 && row.free_messages === 0 && row.unpriced_messages === 0;

const SPEND_CATEGORIES = [
  "marketing",
  "utility",
  "authentication",
  "authentication_international",
  "service",
] as const;
type SpendCategory = (typeof SPEND_CATEGORIES)[number];
const spendCategoryKey = (value: string): SpendCategory | null =>
  SPEND_CATEGORIES.find((category) => category === value) ?? null;

const DAY_PATTERN = /^(\d{4})-(\d{2})-(\d{2})$/;

/** `YYYY-MM-DD` shifted by whole days in UTC calendar arithmetic (no local time zone). */
function shiftDay(date: string, days: number): string {
  const match = DAY_PATTERN.exec(date);
  if (!match) return date;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const base = new Date(Date.UTC(year, month - 1, day));
  if (
    Number.isNaN(base.getTime()) ||
    base.getUTCFullYear() !== year ||
    base.getUTCMonth() !== month - 1 ||
    base.getUTCDate() !== day
  )
    return date;
  const shifted = new Date(Date.UTC(year, month - 1, day + days));
  return Number.isNaN(shifted.getTime()) ? date : shifted.toISOString().slice(0, 10);
}

export function SpendDashboard() {
  const t = useTranslations("spend");
  const te = useTranslations("errors");
  const auth = useAuth();
  const locale = useLocale();
  const [dimension, setDimension] = useState<SpendDimension>("waba");
  const [today, setToday] = useState<SpendToday | null>(null);
  const [days, setDays] = useState<SpendDay[] | null>(null);
  const [reconcile, setReconcile] = useState<SpendReconcileDay[] | null>(null);
  const [breakdown, setBreakdown] = useState<SpendBreakdown | null>(null);
  const [error, setError] = useState<SpendErrorCode | null>(null);
  const [breakdownError, setBreakdownError] = useState<SpendErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [breakdownAttempt, setBreakdownAttempt] = useState(0);
  const date = today?.date;

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    let cancelled = false;
    void (async () => {
      try {
        const current = await authorizedSpend(auth, (token) => getSpendToday(token));
        const from = shiftDay(current.date, -6);
        const dayResult = await authorizedSpend(auth, (token) => getSpendDays(token, from, current.date));
        const reconcileResult = await authorizedSpend(auth, (token) =>
          getSpendReconcile(token, from, current.date),
        );
        if (cancelled) return;
        setToday(current);
        setDays(dayResult.days);
        setReconcile(reconcileResult.days);
        setError(null);
      } catch (e) {
        if (!cancelled) setError(codeOf(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [auth, attempt]);

  useEffect(() => {
    if (auth.status !== "signedIn" || !date) return;
    let cancelled = false;
    setBreakdownError(null);
    setBreakdown(null);
    void (async () => {
      try {
        const result = await authorizedSpend(auth, (token) => getSpendBreakdown(token, date, dimension));
        if (!cancelled) {
          setBreakdown(result);
          setBreakdownError(null);
        }
      } catch (e) {
        if (!cancelled) setBreakdownError(codeOf(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [auth, date, dimension, breakdownAttempt]);

  if (error)
    return (
      <div className="space-y-3">
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
          {te(error)}
        </Callout>
        <Button variant="secondary" onClick={() => setAttempt((n) => n + 1)}>
          {t("retry")}
        </Button>
      </div>
    );
  if (!today || !days) return <Spinner label={t("loading")} />;

  const noTotals = today.totals.length === 0 || today.totals.every(isZero);
  if (noTotals && days.length === 0 && breakdown !== null && breakdown.rows.length === 0)
    return <EmptyState title={t("emptyTitle")} body={t("emptyBody")} icon={<Wallet className="size-6" />} />;

  const dateLabel = (date: string) => formatDate(locale, `${date}T00:00:00Z`, "UTC");
  const amountLabel = (row: SpendTotals) =>
    formatCurrency(locale, microsToAmount(row.micros), row.currency);
  const breakdownLabel = (value: string) => {
    if (dimension !== "category") return value;
    const key = spendCategoryKey(value);
    return key ? t(`categories.${key}`) : value;
  };

  return (
    <div className="space-y-6">
      <BspReconciliationCard />
      <Callout tone="info" icon={<Info className="size-5" />} role="status">
        {t("estimateNote")}
      </Callout>
      <p className="text-xs text-muted-foreground">{t("convertedNote")}</p>

      <section aria-labelledby="spend-today-title">
        <Card className="space-y-3">
          <h2 id="spend-today-title" className="text-lg font-semibold text-foreground">
            {t("todayTitle")}
          </h2>
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead>
                <tr className="border-b border-border text-start text-muted-foreground">
                  <th className="py-2 pe-3 text-start font-medium">{t("table.amount")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.messages")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.free")}</th>
                  <th className="py-2 text-start font-medium">{t("table.unpriced")}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {today.totals.map((row, index) => (
                  <tr key={`${row.currency}-${index}`}>
                    <td className="py-2 pe-3 font-medium tabular-nums text-foreground">
                      <bdi>{amountLabel(row)}</bdi>
                    </td>
                    <td className="py-2 pe-3 tabular-nums">
                      <bdi>{formatNumber(locale, row.messages)}</bdi>
                    </td>
                    <td className="py-2 pe-3 tabular-nums">
                      <bdi>{formatNumber(locale, row.free_messages)}</bdi>
                    </td>
                    <td className="py-2 tabular-nums">
                      <bdi>{formatNumber(locale, row.unpriced_messages)}</bdi>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <Callout tone="warning" icon={<TriangleAlert className="size-5" />} role="status">
            {t("unpricedNote")}
          </Callout>
        </Card>
      </section>

      <section aria-labelledby="spend-days-title">
        <Card className="space-y-3">
          <h2 id="spend-days-title" className="text-lg font-semibold text-foreground">
            {t("daysTitle")}
          </h2>
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead>
                <tr className="border-b border-border text-start text-muted-foreground">
                  <th className="py-2 pe-3 text-start font-medium">{t("table.day")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.amount")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.messages")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.free")}</th>
                  <th className="py-2 text-start font-medium">{t("table.unpriced")}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {days.map((row, index) => (
                  <tr key={`${row.date}-${row.currency}-${index}`}>
                    <td className="py-2 pe-3 text-foreground">
                      <bdi>{dateLabel(row.date)}</bdi>
                    </td>
                    <td className="py-2 pe-3 font-medium tabular-nums text-foreground">
                      <bdi>{amountLabel(row)}</bdi>
                    </td>
                    <td className="py-2 pe-3 tabular-nums">
                      <bdi>{formatNumber(locale, row.messages)}</bdi>
                    </td>
                    <td className="py-2 pe-3 tabular-nums">
                      <bdi>{formatNumber(locale, row.free_messages)}</bdi>
                    </td>
                    <td className="py-2 tabular-nums">
                      <bdi>{formatNumber(locale, row.unpriced_messages)}</bdi>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      </section>

      <section aria-labelledby="spend-reconcile-title">
        <Card className="space-y-3">
          <div className="space-y-1">
            <h2 id="spend-reconcile-title" className="text-lg font-semibold text-foreground">
              {t("reconcileTitle")}
            </h2>
            <p className="text-sm text-muted-foreground">{t("reconcileNote")}</p>
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead>
                <tr className="border-b border-border text-start text-muted-foreground">
                  <th className="py-2 pe-3 text-start font-medium">{t("table.day")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.estimated")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.meta")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.metaVolume")}</th>
                  <th className="py-2 text-start font-medium">{t("table.accuracy")}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {!reconcile || reconcile.length === 0 ? (
                  <tr>
                    <td colSpan={5} className="py-3 text-sm text-muted-foreground">
                      {t("reconcileEmpty")}
                    </td>
                  </tr>
                ) : (
                  reconcile.map((row) => (
                    <tr key={`${row.date}-${row.currency}`}>
                      <td className="py-2 pe-3 text-foreground">
                        <bdi>{dateLabel(row.date)}</bdi>
                      </td>
                      <td className="py-2 pe-3 font-medium tabular-nums text-foreground">
                        <bdi>{row.estimated ? amountLabel(row.estimated) : t("notAvailable")}</bdi>
                      </td>
                      <td className="py-2 pe-3 tabular-nums">
                        {row.meta && row.meta.cost_micros !== null ? (
                          <bdi>
                            {formatCurrency(locale, microsToAmount(row.meta.cost_micros), row.currency)}
                          </bdi>
                        ) : (
                          t(`reconcileStates.${row.state}`)
                        )}
                      </td>
                      <td className="py-2 pe-3 tabular-nums">
                        <bdi>
                          {row.meta ? formatNumber(locale, row.meta.volume) : t("notAvailable")}
                        </bdi>
                      </td>
                      <td className="py-2 tabular-nums">
                        {row.accuracy !== null ? (
                          <bdi>{formatPercent(locale, row.accuracy)}</bdi>
                        ) : (
                          t("notAvailable")
                        )}
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        </Card>
      </section>

      <section aria-labelledby="spend-breakdown-title">
        <Card className="space-y-4">
          <div className="flex flex-wrap items-end justify-between gap-4">
            <h2 id="spend-breakdown-title" className="text-lg font-semibold text-foreground">
              {t("breakdownTitle")}
            </h2>
            <Field id="spend-dimension" label={t("breakdownBy")}>
              <Select
                id="spend-dimension"
                value={dimension}
                onChange={(e) => setDimension(e.target.value as SpendDimension)}
              >
                {SPEND_DIMENSIONS.map((d) => (
                  <option key={d} value={d}>
                    {t(`dimensions.${d}`)}
                  </option>
                ))}
              </Select>
            </Field>
          </div>
          {breakdownError ? (
            <div className="space-y-3">
              <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
                {te(breakdownError)}
              </Callout>
              <Button variant="secondary" onClick={() => setBreakdownAttempt((n) => n + 1)}>
                {t("retry")}
              </Button>
            </div>
          ) : !breakdown ? (
            <Spinner label={t("loading")} />
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full text-sm">
                <thead>
                  <tr className="border-b border-border text-start text-muted-foreground">
                    <th className="py-2 pe-3 text-start font-medium">{t(`dimensions.${dimension}`)}</th>
                    <th className="py-2 pe-3 text-start font-medium">{t("table.amount")}</th>
                    <th className="py-2 pe-3 text-start font-medium">{t("table.messages")}</th>
                    <th className="py-2 pe-3 text-start font-medium">{t("table.free")}</th>
                    <th className="py-2 text-start font-medium">{t("table.unpriced")}</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {breakdown.rows.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="py-3 text-sm text-muted-foreground">
                        {t("breakdownEmpty")}
                      </td>
                    </tr>
                  ) : (
                    breakdown.rows.map((row, index) => (
                      <tr key={`${row.value}-${row.currency}-${index}`}>
                        <td className="py-2 pe-3 font-medium text-foreground">
                          <bdi>{breakdownLabel(row.value)}</bdi>
                        </td>
                        <td className="py-2 pe-3 tabular-nums">
                          <bdi>{amountLabel(row)}</bdi>
                        </td>
                        <td className="py-2 pe-3 tabular-nums">
                          <bdi>{formatNumber(locale, row.messages)}</bdi>
                        </td>
                        <td className="py-2 pe-3 tabular-nums">
                          <bdi>{formatNumber(locale, row.free_messages)}</bdi>
                        </td>
                        <td className="py-2 tabular-nums">
                          <bdi>{formatNumber(locale, row.unpriced_messages)}</bdi>
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      </section>
    </div>
  );
}
