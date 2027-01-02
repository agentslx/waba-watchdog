"use client";

// BSP Reconciliation (ticket 39): a three-step guided flow. Step 1 picks the
// invoice month, invoice currency and entry mode (CSV upload or typed totals);
// step 2 submits the rows; step 3 shows the comparison against Meta-Reported
// Spend and the Rate Card estimate, with honest states and a plain-language
// explanation of the columns and data limits. Advisory only: the product
// compares numbers and never claims a refund or acts on customer systems.
import { formatCurrency, formatDateTime, formatNumber, formatPercent } from "@waba/i18n";
import {
  Badge,
  Button,
  Callout,
  Card,
  Field,
  Input,
  Select,
  Spinner,
} from "@waba/ui";
import {
  ArrowLeft,
  CircleAlert,
  CircleCheck,
  FileUp,
  Plus,
  ShieldAlert,
  Trash2,
} from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type FormEvent, useCallback, useEffect, useId, useMemo, useState } from "react";
import { Link } from "@/i18n/navigation";
import { useAuth } from "@/lib/auth/context";
import { useFeature } from "@/lib/features";
import { useProfile } from "@/lib/profile";
import { currencyOptions } from "@/lib/settings-options";
import {
  authorizedSpend,
  BSP_CATEGORIES,
  type BspCategory,
  type BspComparison,
  type BspComparisonRow,
  type BspInvoiceRequest,
  type BspInvoiceRowInput,
  type InvoiceProblem,
  invoiceError,
  getBspReconciliation,
  MAX_INVOICE_CSV_BYTES,
  microsToAmount,
  SpendApiError,
  type SpendErrorCode,
  submitBspInvoice,
} from "@/lib/spend-api";

const linkClass =
  "inline-flex items-center gap-1 text-sm font-medium text-primary underline-offset-2 hover:underline";
const primaryLinkClass =
  "inline-flex min-h-10 items-center justify-center rounded-md bg-primary px-4 text-sm font-medium text-on-primary hover:bg-primary-hover";

type EntryMode = "upload" | "typed";
const ENTRY_MODES: readonly EntryMode[] = ["upload", "typed"];
type DraftRow = { category: BspCategory; market: string; volume: string; amount: string };

const EMPTY_ROW: DraftRow = { category: "marketing", market: "", volume: "", amount: "" };

function codeOf(e: unknown): SpendErrorCode {
  return e instanceof SpendApiError ? e.code : "generic";
}

/** Plain major-unit amount (`62.50`) -> integer micros, or null when invalid. */
function parseAmountToMicros(text: string): number | null {
  const s = text.trim();
  if (!/^\d+(\.\d{1,6})?$/.test(s)) return null;
  const [whole, frac = ""] = s.split(".");
  const micros = Number(whole) * 1_000_000 + Number((frac + "000000").slice(0, 6));
  return Number.isSafeInteger(micros) ? micros : null;
}

/** Non-negative whole number of messages, or null when invalid. */
function parseVolume(text: string): number | null {
  const s = text.trim();
  if (!/^\d{1,15}$/.test(s)) return null;
  const value = Number(s);
  return Number.isSafeInteger(value) ? value : null;
}

function money(locale: string, micros: number, currency: string): string {
  return formatCurrency(locale, microsToAmount(micros), currency, {
    minimumFractionDigits: 2,
    maximumFractionDigits: 6,
  });
}

function Disabled() {
  const t = useTranslations("bspReconciliation");
  return (
    <Callout tone="info" icon={<CircleAlert className="size-5" />} title={t("disabledTitle")} role="status">
      {t("disabledBody")}
    </Callout>
  );
}

/** The comparison cell of one Meta-Reported Spend row. */
function MetaCell({ row }: { row: BspComparisonRow }) {
  const t = useTranslations("bspReconciliation");
  const locale = useLocale();
  const meta = row.meta;
  const volume =
    meta.volume !== null
      ? t("metaVolume", { volume: formatNumber(locale, meta.volume) })
      : null;
  const volumeGap =
    meta.volume_gap !== null
      ? t("metaVolumeGap", { gap: formatNumber(locale, meta.volume_gap) })
      : null;
  if (meta.state === "compared" && meta.cost_micros !== null && meta.currency) {
    return (
      <div className="space-y-1">
        <span className="font-medium tabular-nums text-foreground">
          <bdi>{money(locale, meta.cost_micros, meta.currency)}</bdi>
        </span>
        {volume ? <span className="block text-xs text-muted-foreground">{volume}</span> : null}
        {volumeGap ? (
          <span className="block text-xs text-muted-foreground">{volumeGap}</span>
        ) : null}
        {meta.converted && meta.rate_date ? (
          <span className="block text-xs text-muted-foreground">
            {t("converted", { date: meta.rate_date })}
          </span>
        ) : null}
      </div>
    );
  }
  return (
    <div className="space-y-1">
      <span className="text-foreground">{t(`metaStates.${meta.state}`)}</span>
      {volume ? <span className="block text-xs text-muted-foreground">{volume}</span> : null}
      {volumeGap ? (
        <span className="block text-xs text-muted-foreground">{volumeGap}</span>
      ) : null}
    </div>
  );
}

/** The Rate Card estimate cell of one row. */
function RateCardCell({ row }: { row: BspComparisonRow }) {
  const t = useTranslations("bspReconciliation");
  const locale = useLocale();
  const rc = row.rate_card;
  if (rc.state === "estimated" && rc.estimate_micros !== null && rc.currency) {
    return (
      <div className="space-y-1">
        <span className="font-medium tabular-nums text-foreground">
          <bdi>{money(locale, rc.estimate_micros, rc.currency)}</bdi>
        </span>
        {rc.converted && rc.rate_date ? (
          <span className="block text-xs text-muted-foreground">
            {t("converted", { date: rc.rate_date })}
          </span>
        ) : null}
      </div>
    );
  }
  return <span className="text-muted-foreground">{t(`rateCardStates.${rc.state}`)}</span>;
}

function GapCell({
  gapMicros,
  gapPercent,
  invoiceCurrency,
  otherCurrency,
  state,
}: {
  gapMicros: number | null;
  gapPercent: number | null;
  invoiceCurrency: string;
  otherCurrency: string | null;
  state: string;
}) {
  const t = useTranslations("bspReconciliation");
  const locale = useLocale();
  if (gapMicros !== null) {
    const tone: "warning" | "success" | "neutral" =
      gapMicros > 0 ? "warning" : gapMicros < 0 ? "success" : "neutral";
    return (
      <Badge tone={tone} className="flex-col items-start gap-0 whitespace-normal">
        <bdi className="tabular-nums">{money(locale, gapMicros, invoiceCurrency)}</bdi>
        <bdi className="tabular-nums">
          {gapPercent !== null ? formatPercent(locale, gapPercent) : t("notAvailable")}
        </bdi>
      </Badge>
    );
  }
  if (state === "compared" && otherCurrency && otherCurrency !== invoiceCurrency) {
    return <span className="text-xs text-muted-foreground">{t("notComparable")}</span>;
  }
  return <span className="text-muted-foreground">{t("notAvailable")}</span>;
}

function ComparisonView({ comparison, onAgain }: { comparison: BspComparison; onAgain(): void }) {
  const t = useTranslations("bspReconciliation");
  const ts = useTranslations("spend");
  const locale = useLocale();
  const { profile } = useProfile();
  const sub = comparison.submission;
  const submitted = formatDateTime(locale, sub.submitted_at * 1000, profile.workspace.timezone);

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="space-y-1">
          <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
            {t("stepOf", { current: 3, total: 3 })}
          </p>
          <h2 className="text-lg font-semibold text-foreground">{t("step3.title")}</h2>
          <p className="max-w-3xl text-sm text-muted-foreground">{t("step3.description")}</p>
        </div>
        <Button variant="secondary" onClick={onAgain}>
          {t("again")}
        </Button>
      </div>

      <Card className="grid gap-3 sm:grid-cols-4">
        <div>
          <p className="text-xs text-muted-foreground">{t("submission.period")}</p>
          <p className="font-medium text-foreground">
            <bdi>{sub.period}</bdi>
          </p>
        </div>
        <div>
          <p className="text-xs text-muted-foreground">{t("submission.currency")}</p>
          <p className="font-medium text-foreground">
            <bdi>{sub.currency}</bdi>
          </p>
        </div>
        <div>
          <p className="text-xs text-muted-foreground">{t("submission.submittedAt")}</p>
          <p className="font-medium text-foreground">
            <time dateTime={new Date(sub.submitted_at * 1000).toISOString()}>{submitted}</time>
          </p>
        </div>
        <div>
          <p className="text-xs text-muted-foreground">{t("submission.rows")}</p>
          <p className="font-medium tabular-nums text-foreground">{formatNumber(locale, sub.row_count)}</p>
        </div>
      </Card>

      <Card className="space-y-3">
        <h3 className="text-base font-semibold text-foreground">{t("explain.title")}</h3>
        <ul className="space-y-2 text-sm text-muted-foreground">
          <li>{t("explain.bsp")}</li>
          <li>{t("explain.meta")}</li>
          <li>{t("explain.rateCard")}</li>
          <li>{t("explain.limits")}</li>
        </ul>
        <Callout tone="info" icon={<ShieldAlert className="size-5" />} role="status">
          {t("explain.advisory")}
        </Callout>
      </Card>

      <section aria-labelledby="bsp-comparison-title">
        <Card className="space-y-3">
          <h2 id="bsp-comparison-title" className="text-lg font-semibold text-foreground">
            {t("table.title")}
          </h2>
          <div className="overflow-x-auto">
            <table aria-label={t("table.label")} className="w-full text-sm">
              <thead>
                <tr className="border-b border-border text-start text-muted-foreground">
                  <th className="py-2 pe-3 text-start font-medium">{t("table.category")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.market")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.volume")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.bsp")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.meta")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.metaGap")}</th>
                  <th className="py-2 pe-3 text-start font-medium">{t("table.rateCard")}</th>
                  <th className="py-2 text-start font-medium">{t("table.rateCardGap")}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {comparison.rows.map((row, index) => (
                  <tr key={`${row.category}-${row.market ?? ""}-${index}`}>
                    <th scope="row" className="py-3 pe-3 text-start font-medium text-foreground">
                      {ts(`categories.${row.category}`)}
                    </th>
                    <td className="py-3 pe-3 text-foreground">
                      <bdi>{row.market ?? t("allMarkets")}</bdi>
                    </td>
                    <td className="py-3 pe-3 tabular-nums text-foreground">
                      <bdi>{formatNumber(locale, row.volume)}</bdi>
                    </td>
                    <td className="py-3 pe-3 font-medium tabular-nums text-foreground">
                      <bdi>{money(locale, row.bsp_amount_micros, sub.currency)}</bdi>
                    </td>
                    <td className="py-3 pe-3 align-top">
                      <MetaCell row={row} />
                    </td>
                    <td className="py-3 pe-3 align-top">
                      <GapCell
                        gapMicros={row.meta.gap_micros}
                        gapPercent={row.meta.gap_percent}
                        invoiceCurrency={sub.currency}
                        otherCurrency={row.meta.currency}
                        state={row.meta.state}
                      />
                    </td>
                    <td className="py-3 pe-3 align-top">
                      <RateCardCell row={row} />
                    </td>
                    <td className="py-3 align-top">
                      <GapCell
                        gapMicros={row.rate_card.gap_micros}
                        gapPercent={row.rate_card.gap_percent}
                        invoiceCurrency={sub.currency}
                        otherCurrency={row.rate_card.currency}
                        state={row.rate_card.state}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      </section>
    </div>
  );
}

function Flow({ onDisabled }: { onDisabled(): void }) {
  const t = useTranslations("bspReconciliation");
  const ts = useTranslations("spend");
  const te = useTranslations("errors");
  const locale = useLocale();
  const auth = useAuth();
  const { profile } = useProfile();

  const [initializing, setInitializing] = useState(true);
  const [loadError, setLoadError] = useState<SpendErrorCode | null>(null);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [comparison, setComparison] = useState<BspComparison | null>(null);

  const [period, setPeriod] = useState("");
  const [currency, setCurrency] = useState(profile.workspace.currency);
  const [mode, setMode] = useState<EntryMode>("upload");
  const [step1Errors, setStep1Errors] = useState<{ period?: string; currency?: string }>({});
  const [file, setFile] = useState<File | null>(null);
  const [rows, setRows] = useState<DraftRow[]>([{ ...EMPTY_ROW }]);
  const [submitting, setSubmitting] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [serverError, setServerError] = useState<
    { kind: "invoice"; line: number; problem: InvoiceProblem } | { kind: "code"; code: SpendErrorCode } | null
  >(null);
  const fileId = useId();

  const currencies = useMemo(
    () => currencyOptions(locale, [profile.workspace.currency, currency]),
    [locale, profile.workspace.currency, currency],
  );

  const textForServerError = useCallback(
    (value: typeof serverError): string | null => {
      if (!value) return null;
      if (value.kind === "invoice") {
        const problem = t(`csv.problems.${value.problem}`);
        return value.line > 0 ? t("csv.line", { line: value.line, problem }) : problem;
      }
      return te(value.code);
    },
    [t, te],
  );

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    let cancelled = false;
    void (async () => {
      try {
        const latest = await authorizedSpend(auth, (token) => getBspReconciliation(token));
        if (cancelled) return;
        setComparison(latest);
        setStep(3);
        setLoadError(null);
      } catch (e) {
        if (cancelled) return;
        const code = codeOf(e);
        if (code === "not_found") {
          setComparison(null);
          setStep(1);
          setLoadError(null);
        } else if (code === "feature_disabled") {
          onDisabled();
        } else {
          setLoadError(code);
        }
      } finally {
        if (!cancelled) setInitializing(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [auth, loadAttempt, onDisabled]);

  const step1Submit = (event: FormEvent) => {
    event.preventDefault();
    const errors: { period?: string; currency?: string } = {};
    if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(period.trim())) errors.period = t("fields.periodRequired");
    if (!/^[A-Za-z]{3}$/.test(currency.trim())) errors.currency = t("fields.currencyRequired");
    setStep1Errors(errors);
    if (Object.keys(errors).length > 0) return;
    setServerError(null);
    setFormError(null);
    setStep(2);
  };

  const submit = async (request: BspInvoiceRequest) => {
    setSubmitting(true);
    setFormError(null);
    setServerError(null);
    try {
      const result = await authorizedSpend(auth, (token) => submitBspInvoice(token, request));
      setComparison(result);
      setStep(3);
    } catch (e) {
      const inv = invoiceError(e);
      if (inv) setServerError({ kind: "invoice", ...inv });
      else {
        const code = codeOf(e);
        if (code === "feature_disabled") onDisabled();
        else setServerError({ kind: "code", code });
      }
    } finally {
      setSubmitting(false);
    }
  };

  const submitUpload = async (event: FormEvent) => {
    event.preventDefault();
    if (!file) {
      setServerError(null);
      setFormError(t("csv.fileRequired"));
      return;
    }
    if (file.size > MAX_INVOICE_CSV_BYTES) {
      setFormError(null);
      setServerError({ kind: "invoice", line: 0, problem: "too_large" });
      return;
    }
    setFormError(null);
    const csv = await file.text();
    await submit({ period: period.trim(), currency: currency.trim().toUpperCase(), csv });
  };

  const submitTyped = async (event: FormEvent) => {
    event.preventDefault();
    const parsed: BspInvoiceRowInput[] = [];
    for (let i = 0; i < rows.length; i += 1) {
      const row = rows[i]!;
      const volume = parseVolume(row.volume);
      const amount = parseAmountToMicros(row.amount);
      if (volume === null || amount === null) {
        setServerError(null);
        setFormError(t("typed.invalidRow", { number: i + 1 }));
        return;
      }
      parsed.push({
        category: row.category,
        market: row.market.trim() ? row.market.trim() : null,
        volume,
        amount_micros: amount,
      });
    }
    setFormError(null);
    await submit({ period: period.trim(), currency: currency.trim().toUpperCase(), rows: parsed });
  };

  if (initializing) return <Spinner label={t("loading")} />;
  if (loadError) {
    return (
      <div className="space-y-3">
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("loadFailed")}>
          {te(loadError)}
        </Callout>
        <Button variant="secondary" onClick={() => setLoadAttempt((n) => n + 1)}>
          {t("retry")}
        </Button>
      </div>
    );
  }

  if (step === 3 && comparison) {
    return <ComparisonView comparison={comparison} onAgain={() => setStep(1)} />;
  }

  const serverText = textForServerError(serverError);

  if (step === 1) {
    return (
      <form onSubmit={step1Submit} noValidate className="max-w-2xl space-y-5">
        <div className="space-y-1">
          <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
            {t("stepOf", { current: 1, total: 3 })}
          </p>
          <h2 className="text-lg font-semibold text-foreground">{t("step1.title")}</h2>
          <p className="text-sm text-muted-foreground">{t("step1.description")}</p>
        </div>
        <Field
          id="bsp-period"
          label={t("fields.period")}
          hint={t("fields.periodHint")}
          error={step1Errors.period}
        >
          <Input
            id="bsp-period"
            type="month"
            value={period}
            aria-invalid={!!step1Errors.period}
            onChange={(e) => setPeriod(e.target.value)}
          />
        </Field>
        <Field
          id="bsp-currency"
          label={t("fields.currency")}
          hint={t("fields.currencyHint")}
          error={step1Errors.currency}
        >
          <Select
            id="bsp-currency"
            value={currency}
            aria-invalid={!!step1Errors.currency}
            onChange={(e) => setCurrency(e.target.value)}
          >
            {currencies.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </Select>
        </Field>
        <fieldset className="space-y-2">
          <legend className="text-sm font-medium text-foreground">{t("mode.label")}</legend>
          <div className="flex flex-wrap gap-4">
            {ENTRY_MODES.map((value) => (
              <label key={value} className="flex min-h-10 cursor-pointer items-center gap-2 text-sm text-foreground">
                <input
                  type="radio"
                  name="bsp-entry-mode"
                  value={value}
                  checked={mode === value}
                  onChange={() => setMode(value)}
                />
                {t(`mode.${value}`)}
              </label>
            ))}
          </div>
        </fieldset>
        <div className="flex flex-wrap gap-2">
          <Button type="submit">{t("next")}</Button>
        </div>
      </form>
    );
  }

  return (
    <div className="max-w-4xl space-y-5">
      <div className="space-y-1">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
          {t("stepOf", { current: 2, total: 3 })}
        </p>
        <h2 className="text-lg font-semibold text-foreground">
          {mode === "upload" ? t("step2.uploadTitle") : t("step2.typedTitle")}
        </h2>
        <p className="text-sm text-muted-foreground">
          {mode === "upload" ? t("step2.uploadDescription") : t("step2.typedDescription")}
        </p>
      </div>

      {mode === "upload" ? (
        <form onSubmit={(e) => void submitUpload(e)} noValidate className="space-y-5">
          <Field id={fileId} label={t("csv.label")} hint={t("csv.hint")} error={formError ?? undefined}>
            <Input
              id={fileId}
              type="file"
              accept=".csv,text/csv"
              aria-invalid={!!formError}
              onChange={(e) => {
                setFile(e.target.files?.[0] ?? null);
                setFormError(null);
                setServerError(null);
              }}
            />
          </Field>
          <p className="text-xs text-muted-foreground">
            <code>{t("csv.format")}</code>
          </p>
          {serverText ? (
            <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
              {serverText}
            </Callout>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Button type="submit" disabled={submitting}>
              <FileUp aria-hidden="true" className="size-4" />
              {submitting ? t("submitting") : t("submit")}
            </Button>
            <Button variant="secondary" disabled={submitting} onClick={() => setStep(1)}>
              {t("step2.back")}
            </Button>
          </div>
        </form>
      ) : (
        <form onSubmit={(e) => void submitTyped(e)} noValidate className="space-y-5">
          <ul aria-label={t("typed.rowsLabel")} className="space-y-4">
            {rows.map((row, index) => {
              const number = index + 1;
              return (
                <li key={index}>
                  <fieldset aria-label={t("typed.rowLabel", { number })} className="grid gap-3 rounded-md border border-border p-4 sm:grid-cols-2 lg:grid-cols-4">
                    <Field id={`bsp-row-${index}-category`} label={t("typed.category", { number })}>
                      <Select
                        id={`bsp-row-${index}-category`}
                        value={row.category}
                        onChange={(e) =>
                          setRows((current) =>
                            current.map((r, i) =>
                              i === index ? { ...r, category: e.target.value as BspCategory } : r,
                            ),
                          )
                        }
                      >
                        {BSP_CATEGORIES.map((category) => (
                          <option key={category} value={category}>
                            {ts(`categories.${category}`)}
                          </option>
                        ))}
                      </Select>
                    </Field>
                    <Field id={`bsp-row-${index}-market`} label={t("typed.market", { number })}>
                      <Input
                        id={`bsp-row-${index}-market`}
                        value={row.market}
                        placeholder={t("typed.marketPlaceholder")}
                        onChange={(e) =>
                          setRows((current) =>
                            current.map((r, i) => (i === index ? { ...r, market: e.target.value } : r)),
                          )
                        }
                      />
                    </Field>
                    <Field id={`bsp-row-${index}-volume`} label={t("typed.volume", { number })}>
                      <Input
                        id={`bsp-row-${index}-volume`}
                        inputMode="numeric"
                        value={row.volume}
                        onChange={(e) =>
                          setRows((current) =>
                            current.map((r, i) => (i === index ? { ...r, volume: e.target.value } : r)),
                          )
                        }
                      />
                    </Field>
                    <Field id={`bsp-row-${index}-amount`} label={t("typed.amount", { number })}>
                      <Input
                        id={`bsp-row-${index}-amount`}
                        inputMode="decimal"
                        value={row.amount}
                        placeholder={t("typed.amountPlaceholder")}
                        onChange={(e) =>
                          setRows((current) =>
                            current.map((r, i) => (i === index ? { ...r, amount: e.target.value } : r)),
                          )
                        }
                      />
                    </Field>
                    <div className="sm:col-span-2 lg:col-span-4">
                      <Button
                        variant="ghost"
                        aria-label={t("typed.remove", { number })}
                        disabled={rows.length === 1}
                        onClick={() => setRows((current) => current.filter((_, i) => i !== index))}
                      >
                        <Trash2 aria-hidden="true" className="size-4" />
                        {t("typed.remove", { number })}
                      </Button>
                    </div>
                  </fieldset>
                </li>
              );
            })}
          </ul>
          <Button variant="secondary" onClick={() => setRows((current) => [...current, { ...EMPTY_ROW }])}>
            <Plus aria-hidden="true" className="size-4" />
            {t("typed.add")}
          </Button>
          {formError ? (
            <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
              {formError}
            </Callout>
          ) : null}
          {serverText ? (
            <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
              {serverText}
            </Callout>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Button type="submit" disabled={submitting}>
              <CircleCheck aria-hidden="true" className="size-4" />
              {submitting ? t("submitting") : t("submit")}
            </Button>
            <Button variant="secondary" disabled={submitting} onClick={() => setStep(1)}>
              {t("step2.back")}
            </Button>
          </div>
        </form>
      )}
    </div>
  );
}

export function BspReconciliation() {
  const t = useTranslations("bspReconciliation");
  const featureOn = useFeature("bsp_reconciliation");
  const [refused, setRefused] = useState(false);
  const onDisabled = useCallback(() => setRefused(true), []);
  if (featureOn === false || refused) return <Disabled />;
  return (
    <div className="space-y-4">
      <Link href="/spend" className={linkClass}>
        <ArrowLeft aria-hidden="true" className="size-4 rtl:-scale-x-100" />
        {t("back")}
      </Link>
      <Flow onDisabled={onDisabled} />
    </div>
  );
}

export function BspReconciliationCard() {
  const t = useTranslations("bspReconciliation");
  const on = useFeature("bsp_reconciliation");
  if (on === false) return null;
  return (
    <Card className="flex flex-wrap items-center justify-between gap-3">
      <div className="space-y-1">
        <h2 className="text-base font-semibold text-foreground">{t("title")}</h2>
        <p className="text-sm text-muted-foreground">{t("description")}</p>
      </div>
      <Link href="/spend/reconciliation" className={primaryLinkClass}>
        {t("open")}
      </Link>
    </Card>
  );
}
