// Rate Card versions (`spend` admin routes, product-only): the version history
// with the status of each version now, one version's Markets and rates, and the
// upload of a new version (CSV file + effective date). `?open=new` opens the
// upload form, `?open=<id>` a version.
import { formatCurrency, formatDate } from "@waba/i18n";
import { Badge, Button, Callout, Card, Field, Input, PageHeader, Spinner } from "@waba/ui";
import { CircleCheck, Info, Plus, ReceiptText, TriangleAlert, Upload } from "lucide-react";
import { type FormEvent, useCallback, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { ADMIN_TIME_ZONE, DateTime, Mono } from "@/components/format";
import { DetailList, Drawer, ErrorCallout, RowButton, Td, Th } from "@/components/list-parts";
import {
  ApiError,
  authorized,
  getRateCard,
  listRateCards,
  type MarketRate,
  type RateCardDetail,
  type RateCardProblem,
  type RateCardStatus,
  type RateCardVersion,
  rateCardCsvError,
  uploadRateCard,
} from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { useLocale } from "@/lib/locale";
import { useRouter } from "@/lib/router";
import { useDetail } from "@/lib/use-detail";
import { useLoad } from "@/lib/use-load";

const NEW = "new";
/** Same limit as the backend (`MAX_CSV_BYTES`). */
const MAX_CSV_BYTES = 128 * 1024;
const REASON_MAX = 500;

const STATUS_TONE: Record<RateCardStatus, "success" | "info" | "neutral"> = {
  active: "success",
  scheduled: "info",
  superseded: "neutral",
  past: "neutral",
};

function useDay() {
  const { locale } = useLocale();
  return (day: string) => formatDate(locale, new Date(`${day}T00:00:00Z`), ADMIN_TIME_ZONE);
}

function StatusBadge({ status }: { status: RateCardStatus }) {
  const { t } = useTranslation();
  return (
    <Badge tone={STATUS_TONE[status]}>
      {status === "active" ? <CircleCheck aria-hidden="true" className="size-3.5" /> : null}
      {t(`rateCards.status.${status}`)}
    </Badge>
  );
}

function Rate({ value, currency }: { value: string | null; currency: string }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  if (value === null) return <span className="text-muted-foreground">{t("rateCards.noRate")}</span>;
  return <>{formatCurrency(locale, Number(value), currency, { minimumFractionDigits: 2, maximumFractionDigits: 6 })}</>;
}

function Countries({ market }: { market: MarketRate }) {
  const { t } = useTranslation();
  if (market.every_other_country) return <span className="text-muted-foreground">{t("rateCards.everyOtherCountry")}</span>;
  return <Mono>{market.countries.join(" ")}</Mono>;
}

function RatesTable({ card }: { card: RateCardDetail }) {
  const { t } = useTranslation();
  return (
    <div className="overflow-x-auto rounded-lg border border-border">
      <table aria-label={t("rateCards.ratesLabel")} className="w-full text-sm">
        <thead className="border-b border-border bg-surface-muted text-xs font-medium text-muted-foreground">
          <tr>
            <Th>{t("rateCards.rateColumns.market")}</Th>
            <Th>{t("rateCards.rateColumns.countries")}</Th>
            <Th className="text-end">{t("rateCards.rateColumns.marketing")}</Th>
            <Th className="text-end">{t("rateCards.rateColumns.utility")}</Th>
            <Th className="text-end">{t("rateCards.rateColumns.authentication")}</Th>
            <Th className="text-end">{t("rateCards.rateColumns.authenticationInternational")}</Th>
          </tr>
        </thead>
        <tbody className="divide-y divide-border">
          {card.rates.map((m) => (
            <tr key={m.market}>
              <th scope="row" className="h-10 px-3 text-start font-medium whitespace-nowrap">
                {m.market}
              </th>
              <Td className="max-w-48 [overflow-wrap:anywhere]">
                <Countries market={m} />
              </Td>
              <Td className="text-end tabular-nums whitespace-nowrap">
                <Rate value={m.marketing} currency={m.currency} />
              </Td>
              <Td className="text-end tabular-nums whitespace-nowrap">
                <Rate value={m.utility} currency={m.currency} />
              </Td>
              <Td className="text-end tabular-nums whitespace-nowrap">
                <Rate value={m.authentication} currency={m.currency} />
              </Td>
              <Td className="text-end tabular-nums whitespace-nowrap">
                <Rate value={m.authentication_international} currency={m.currency} />
              </Td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function VersionDetail({ id, notice }: { id: string; notice: string | null }) {
  const { t } = useTranslation();
  const day = useDay();
  const load = useCallback((token: string | null, versionId: string) => getRateCard(token, versionId), []);
  const detail = useDetail(load, id);
  if (detail.kind === "loading") return <Spinner label={t("common.loading")} />;
  if (detail.kind === "failed") return <ErrorCallout code={detail.code} />;
  const c = detail.data;
  return (
    <div className="space-y-4">
      {notice ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-4" />}>
          {notice}
        </Callout>
      ) : null}
      <DetailList
        rows={[
          { label: t("rateCards.fields.effectiveFrom"), value: <time dateTime={c.effective_from}>{day(c.effective_from)}</time> },
          { label: t("rateCards.fields.status"), value: <StatusBadge status={c.status} /> },
          { label: t("rateCards.fields.source"), value: t(`rateCards.source.${c.source}`) },
          { label: t("rateCards.fields.uploadedAt"), value: <DateTime seconds={c.uploaded_at} /> },
          { label: t("rateCards.fields.uploadedBy"), value: c.uploaded_by ? <bdi>{c.uploaded_by.email}</bdi> : t("rateCards.fields.system") },
          ...(c.reason ? [{ label: t("rateCards.fields.reason"), value: c.reason }] : []),
          {
            label: t("rateCards.fields.markets"),
            value: t("rateCards.marketsCount", { markets: c.markets, countries: c.countries }),
          },
          { label: t("rateCards.fields.currencies"), value: c.currencies.join(", ") },
        ]}
      />
      <RatesTable card={c} />
    </div>
  );
}

type FormErrors = { date?: string; file?: string };

function UploadForm({ onUploaded }: { onUploaded(v: RateCardVersion): void }) {
  const { t } = useTranslation();
  const auth = useAuth();
  const id = useId();
  const [date, setDate] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [reason, setReason] = useState("");
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [serverError, setServerError] = useState<string | null>(null);

  const errors: FormErrors = {
    date: /^\d{4}-\d{2}-\d{2}$/.test(date) ? undefined : t("rateCards.dateRequired"),
    file: !file ? t("rateCards.fileRequired") : file.size > MAX_CSV_BYTES ? t("rateCards.problems.too_large") : undefined,
  };
  const shown = (e?: string) => (tried ? e : undefined);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (errors.date || errors.file || !file) return;
    setBusy(true);
    setServerError(null);
    try {
      const csv = await file.text();
      const v = await authorized(auth, (token) =>
        uploadRateCard(token, { effective_from: date, csv, reason: reason.trim() || null }),
      );
      onUploaded(v);
    } catch (e) {
      const csvError = rateCardCsvError(e);
      const problem = (p: RateCardProblem) => t(`rateCards.problems.${p}`);
      setServerError(
        csvError
          ? csvError.line > 0
            ? t("rateCards.csvLine", { line: csvError.line, problem: problem(csvError.problem) })
            : problem(csvError.problem)
          : t(`errors.${e instanceof ApiError ? e.code : "generic"}`),
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="space-y-4" onSubmit={(e) => void submit(e)} noValidate>
      {serverError ? (
        <Callout tone="danger" role="alert" icon={<TriangleAlert className="size-4" />}>
          {serverError}
        </Callout>
      ) : null}
      <Field id={`${id}-date`} label={t("rateCards.dateLabel")} hint={t("rateCards.dateHint")} error={shown(errors.date)}>
        <Input
          id={`${id}-date`}
          type="date"
          value={date}
          aria-invalid={!!shown(errors.date)}
          onChange={(e) => setDate(e.target.value)}
        />
      </Field>
      <Field id={`${id}-file`} label={t("rateCards.fileLabel")} hint={t("rateCards.fileHint")} error={shown(errors.file)}>
        <Input
          id={`${id}-file`}
          type="file"
          accept=".csv,text/csv"
          aria-invalid={!!shown(errors.file)}
          onChange={(e) => setFile(e.target.files?.[0] ?? null)}
        />
      </Field>
      <Field id={`${id}-reason`} label={t("rateCards.reasonLabel")} hint={t("rateCards.reasonHint")}>
        <Input id={`${id}-reason`} value={reason} maxLength={REASON_MAX} onChange={(e) => setReason(e.target.value)} />
      </Field>
      <Button type="submit" disabled={busy} aria-busy={busy}>
        <Upload aria-hidden="true" className="size-4" />
        {t("rateCards.submit")}
      </Button>
    </form>
  );
}

function HistoryTable({ items, onOpen }: { items: RateCardVersion[]; onOpen(id: string): void }) {
  const { t } = useTranslation();
  const day = useDay();
  return (
    <div className="overflow-x-auto rounded-lg border border-border bg-surface shadow-card">
      <table aria-label={t("rateCards.tableLabel")} className="w-full text-sm">
        <thead className="border-b border-border bg-surface-muted text-xs font-medium text-muted-foreground">
          <tr>
            <Th>{t("rateCards.columns.effectiveFrom")}</Th>
            <Th>{t("rateCards.columns.status")}</Th>
            <Th className="hidden md:table-cell">{t("rateCards.columns.source")}</Th>
            <Th className="hidden md:table-cell">{t("rateCards.columns.markets")}</Th>
            <Th>{t("rateCards.columns.uploaded")}</Th>
          </tr>
        </thead>
        <tbody className="divide-y divide-border">
          {items.map((v) => (
            <tr key={v.id} className="hover:bg-surface-muted">
              <Td>
                <RowButton label={t("rateCards.openDetail", { date: day(v.effective_from) })} onClick={() => onOpen(v.id)}>
                  <span className="inline-flex items-center gap-2">
                    <ReceiptText aria-hidden="true" className="size-4 shrink-0" />
                    <time dateTime={v.effective_from}>{day(v.effective_from)}</time>
                  </span>
                </RowButton>
              </Td>
              <Td>
                <StatusBadge status={v.status} />
              </Td>
              <Td className="hidden md:table-cell">{t(`rateCards.source.${v.source}`)}</Td>
              <Td className="hidden whitespace-nowrap md:table-cell">
                {t("rateCards.marketsCount", { markets: v.markets, countries: v.countries })}
              </Td>
              <Td className="text-muted-foreground">
                <DateTime seconds={v.uploaded_at} />
                {v.uploaded_by ? (
                  <span className="block text-xs">
                    <bdi>{v.uploaded_by.email}</bdi>
                  </span>
                ) : null}
              </Td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function RateCardsPage() {
  const { t } = useTranslation();
  const day = useDay();
  const { route, navigate } = useRouter();
  const open = route.params.get("open");
  // Bumped after an upload: reloads the history.
  const [version, setVersion] = useState(0);
  const [notice, setNotice] = useState<string | null>(null);
  const load = useCallback((token: string | null) => listRateCards(token), []);
  const history = useLoad(load, `rate-cards-${version}`);

  const openVersion = (next: string | null, message: string | null = null) => {
    setNotice(message);
    navigate("rate-cards", { open: next });
  };

  return (
    <>
      <PageHeader
        title={t("rateCards.title")}
        description={t("rateCards.description")}
        actions={
          <Button onClick={() => openVersion(NEW)}>
            <Plus aria-hidden="true" className="size-4" />
            {t("rateCards.upload")}
          </Button>
        }
      />
      <div className="space-y-6">
        <Card className="p-4">
          <div className="flex gap-3">
            <Info aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
            <div className="space-y-1">
              <h2 className="text-sm font-semibold">{t("rateCards.rulesTitle")}</h2>
              <p className="text-sm text-muted-foreground">{t("rateCards.rulesBody")}</p>
            </div>
          </div>
        </Card>
        {history.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
        {history.kind === "failed" ? <ErrorCallout code={history.code} onRetry={history.reload} /> : null}
        {history.kind === "ok" && history.data.items.length === 0 ? (
          <Card className="p-6 text-center">
            <h2 className="text-base font-semibold">{t("rateCards.emptyTitle")}</h2>
            <p className="mt-1 text-sm text-muted-foreground">{t("rateCards.emptyBody")}</p>
          </Card>
        ) : null}
        {history.kind === "ok" && history.data.items.length > 0 ? (
          <HistoryTable items={history.data.items} onOpen={(id) => openVersion(id)} />
        ) : null}
        <p className="text-xs text-muted-foreground">{t("rateCards.timesInUtc")}</p>
      </div>
      <Drawer
        title={open === NEW ? t("rateCards.uploadTitle") : t("rateCards.detailTitle")}
        open={!!open}
        onClose={() => openVersion(null)}
      >
        {open === NEW ? (
          <UploadForm
            onUploaded={(v) => {
              setVersion((n) => n + 1);
              openVersion(v.id, t("rateCards.uploaded", { date: day(v.effective_from) }));
            }}
          />
        ) : open ? (
          <VersionDetail key={open} id={open} notice={notice} />
        ) : null}
      </Drawer>
    </>
  );
}
