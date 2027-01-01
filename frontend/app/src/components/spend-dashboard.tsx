"use client";

// Spend dashboard (ticket 29): Estimated Spend at list rate from webhook message
// statuses. Loads today per currency, the last 7 days and one breakdown for today
// (WABA, Phone Number, Market or Category). Amounts stay per currency and are never
// summed across currencies; unpriced messages are shown separately. No feature flag:
// this is core product.
import { formatCurrency, formatDate, formatNumber } from "@waba/i18n";
import { Button, Callout, Card, EmptyState, Field, Select, Spinner } from "@waba/ui";
import { CircleAlert, Info, TriangleAlert, Wallet } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import { useAuth } from "@/lib/auth/context";
import {
  authorizedSpend,
  getSpendBreakdown,
  getSpendDays,
  getSpendToday,
  microsToAmount,
  SPEND_DIMENSIONS,
  SpendApiError,
  type SpendBreakdown,
  type SpendDay,
  type SpendDimension,
  type SpendErrorCode,
  type SpendToday,
  type SpendTotals,
} from "@/lib/spend-api";

const codeOf = (e: unknown): SpendErrorCode => (e instanceof SpendApiError ? e.code : "generic");

const isZero = (row: SpendTotals) =>
  row.micros === 0 && row.messages === 0 && row.free_messages === 0 && row.unpriced_messages === 0;

/** `YYYY-MM-DD` shifted by whole days in UTC calendar arithmetic (no local time zone). */
function shiftDay(date: string, days: number): string {
  const [year, month, day] = date.split("-").map(Number);
  const shift = new Date(Date.UTC(year ?? 1970, (month ?? 1) - 1, (day ?? 1) + days));
  return shift.toISOString().slice(0, 10);
}

export function SpendDashboard() {
  const t = useTranslations("spend");
  const te = useTranslations("errors");
  const auth = useAuth();
  const locale = useLocale();
  const [dimension, setDimension] = useState<SpendDimension>("waba");
  const [today, setToday] = useState<SpendToday | null>(null);
  const [days, setDays] = useState<SpendDay[] | null>(null);
  const [breakdown, setBreakdown] = useState<SpendBreakdown | null>(null);
  const [error, setError] = useState<SpendErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    let cancelled = false;
    void (async () => {
      try {
        const current = await authorizedSpend(auth, (token) => getSpendToday(token));
        const from = shiftDay(current.date, -6);
        const [dayResult, breakdownResult] = await Promise.all([
          authorizedSpend(auth, (token) => getSpendDays(token, from, current.date)),
          authorizedSpend(auth, (token) => getSpendBreakdown(token, current.date, dimension)),
        ]);
        if (cancelled) return;
        setToday(current);
        setDays(dayResult.days);
        setBreakdown(breakdownResult);
        setError(null);
      } catch (e) {
        if (!cancelled) setError(codeOf(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [auth, dimension, attempt]);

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
  if (!today || !days || !breakdown) return <Spinner label={t("loading")} />;

  const noTotals = today.totals.length === 0 || today.totals.every(isZero);
  if (noTotals && days.length === 0 && breakdown.rows.length === 0)
    return <EmptyState title={t("emptyTitle")} body={t("emptyBody")} icon={<Wallet className="size-6" />} />;

  const dateLabel = (date: string) => formatDate(locale, `${date}T00:00:00Z`, "UTC");
  const amountLabel = (row: SpendTotals) =>
    formatCurrency(locale, microsToAmount(row.micros), row.currency);

  return (
    <div className="space-y-6">
      <Callout tone="info" icon={<Info className="size-5" />} role="status">
        {t("estimateNote")}
      </Callout>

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
                {today.totals.map((row) => (
                  <tr key={row.currency}>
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
                {days.map((row) => (
                  <tr key={`${row.date}-${row.currency}`}>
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
                  breakdown.rows.map((row) => (
                    <tr key={`${row.value}-${row.currency}`}>
                      <td className="py-2 pe-3 font-medium text-foreground">
                        <bdi>{row.value}</bdi>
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
        </Card>
      </section>
    </div>
  );
}
