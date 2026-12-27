import { formatDate, formatNumber } from "@saas-template/i18n";
import { Badge, Callout, Card, Field, PageHeader, Select, Spinner } from "@saas-template/ui";
import { CircleCheck, CloudOff, TriangleAlert } from "lucide-react";
import { useCallback, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { ADMIN_TIME_ZONE, Mono } from "@/components/format";
import { ErrorCallout, Th } from "@/components/list-parts";
import { getHealth, type Health } from "@/lib/api";
import { useLocale } from "@/lib/locale";
import { useLoad } from "@/lib/use-load";

const PERIODS = [7, 14, 30] as const;
const KNOWN = ["delivery_failed", "dead_letter", "job_error", "poll_error", "event_error"] as const;

function CounterName({ name }: { name: string }) {
  const { t } = useTranslation();
  return (KNOWN as readonly string[]).includes(name) ? (
    <>{t(`health.counters.${name as (typeof KNOWN)[number]}`)}</>
  ) : (
    <Mono>{name}</Mono>
  );
}

function CountersTable({ health }: { health: Health }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const total = (c: string) => health.days.reduce((sum, d) => sum + (d.counters[c] ?? 0), 0);
  const unmeasured = (c: string) => health.not_connected.includes(c);
  const all = health.counters.filter((c) => !unmeasured(c)).reduce((sum, c) => sum + total(c), 0);
  const day = (d: string) => formatDate(locale, new Date(`${d}T00:00:00Z`), ADMIN_TIME_ZONE);
  return (
    <div className="space-y-3">
      {all === 0 ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-4" />}>
          {t("health.allClear")}
        </Callout>
      ) : (
        <Callout tone="warning" role="status" icon={<TriangleAlert className="size-4" />}>
          {t("health.issues", { count: all })}
        </Callout>
      )}
      <div className="overflow-x-auto rounded-lg border border-border bg-surface shadow-card">
        <table aria-label={t("health.tableLabel")} className="w-full text-sm">
          <thead className="border-b border-border bg-surface-muted text-xs font-medium text-muted-foreground">
            <tr>
              <Th>{t("health.counterColumn")}</Th>
              <Th className="text-end">{t("health.totalColumn")}</Th>
              {health.days.map((d) => (
                <Th key={d.day} className="text-end">
                  <time dateTime={d.day}>{day(d.day)}</time>
                </Th>
              ))}
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {health.counters.map((c) => (
              <tr key={c} className="hover:bg-surface-muted">
                <th scope="row" className="h-11 px-3 text-start font-medium whitespace-nowrap">
                  <CounterName name={c} />
                </th>
                {unmeasured(c) ? (
                  <td colSpan={health.days.length + 1} className="h-11 px-3 text-end">
                    <Badge tone="neutral">{t("health.notMeasured")}</Badge>
                  </td>
                ) : (
                  <>
                    <td className="h-11 px-3 text-end font-semibold tabular-nums">
                      {total(c) > 0 ? <Badge tone="warning">{formatNumber(locale, total(c))}</Badge> : formatNumber(locale, 0)}
                    </td>
                    {health.days.map((d) => (
                      <td key={d.day} className="h-11 px-3 text-end tabular-nums text-muted-foreground">
                        {formatNumber(locale, d.counters[c] ?? 0)}
                      </td>
                    ))}
                  </>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

export function HealthPage() {
  const { t } = useTranslation();
  const id = useId();
  const [days, setDays] = useState<(typeof PERIODS)[number]>(7);
  const load = useCallback((token: string | null) => getHealth(token, days), [days]);
  const health = useLoad(load, String(days));

  return (
    <>
      <PageHeader title={t("health.title")} description={t("health.description")} />
      <div className="space-y-6">
        <div className="max-w-xs">
          <Field id={`${id}-period`} label={t("health.periodLabel")}>
            <Select id={`${id}-period`} value={days} onChange={(e) => setDays(Number(e.target.value) as (typeof PERIODS)[number])}>
              {PERIODS.map((p) => (
                <option key={p} value={p}>
                  {t("health.period", { days: p })}
                </option>
              ))}
            </Select>
          </Field>
        </div>
        {health.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
        {health.kind === "failed" ? <ErrorCallout code={health.code} onRetry={health.reload} /> : null}
        {health.kind === "ok" ? <CountersTable health={health.data} /> : null}
        <Card className="p-4">
          <section aria-labelledby={`${id}-aws`} className="space-y-2">
            <div className="flex flex-wrap items-center gap-2">
              <h2 id={`${id}-aws`} className="text-base font-semibold">
                {t("health.freeTierTitle")}
              </h2>
              <Badge tone="neutral">
                <CloudOff aria-hidden="true" className="size-3.5" />
                {t("health.freeTierNotConnected")}
              </Badge>
            </div>
            <p className="text-sm text-muted-foreground">{t("health.freeTierBody")}</p>
          </section>
        </Card>
        <p className="text-xs text-muted-foreground">{t("common.timesInUtc")}</p>
      </div>
    </>
  );
}
