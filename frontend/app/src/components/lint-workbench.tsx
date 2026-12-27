"use client";

// Lint page body: paste a Template draft (header, body, footer, buttons) with a sample
// for each variable, run a Lint, see every finding highlighted in place with why it
// sounds like Marketing and a Utility-safe rewrite. Shows this month's Lint usage; a
// Plan without Lint or a used-up monthly Lint Entitlement is refused with an upgrade
// link. Advisory only: nothing is sent to Meta. Picking an existing Template comes
// once Templates are synced (ticket 22).
import { LOCALE_INFO, formatNumber } from "@waba/i18n";
import { Badge, Button, Callout, Card, cn, Field, Input, Select, Spinner, type Tone } from "@waba/ui";
import { CircleAlert, CircleCheck, Lightbulb, TriangleAlert } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type FormEvent, type TextareaHTMLAttributes, useEffect, useId, useMemo, useState } from "react";
import { Link } from "@/i18n/navigation";
import { useAuth } from "@/lib/auth/context";
import {
  authorizedLint,
  type Finding,
  getLintInfo,
  LINT_LANGUAGES,
  LintApiError,
  type LintErrorCode,
  type LintLanguage,
  type LintResult,
  type LintUsage,
  runLint,
  segments,
  type Severity,
  variablesOf,
} from "@/lib/lint-api";
import { PRICING_PATH } from "@/lib/plan-links";

const SEVERITY_TONE: Record<Severity, Tone> = { high: "danger", medium: "warning", low: "info" };
const MARK_CLASS: Record<Severity, string> = {
  high: "bg-danger-subtle text-danger underline decoration-2 underline-offset-2",
  medium: "bg-warning-subtle text-warning underline decoration-2 underline-offset-2",
  low: "bg-info-subtle text-info underline decoration-dotted underline-offset-2",
};
const RANK: Record<Severity, number> = { low: 0, medium: 1, high: 2 };

function Textarea({ className, "aria-invalid": invalid, ...props }: TextareaHTMLAttributes<HTMLTextAreaElement>) {
  return (
    <textarea
      className={cn(
        "block w-full min-w-0 rounded-md border bg-surface px-3 py-2 text-base text-foreground placeholder:text-muted-foreground sm:text-sm",
        invalid ? "border-danger" : "border-border-strong",
        className,
      )}
      aria-invalid={invalid}
      {...props}
    />
  );
}

const linkClass =
  "inline-flex min-h-10 items-center justify-center rounded-md bg-primary px-4 text-sm font-medium text-on-primary hover:bg-primary-hover";

function UsageLine({ usage }: { usage: LintUsage }) {
  const t = useTranslations("lint.usage");
  const locale = useLocale();
  const used = formatNumber(locale, usage.used);
  let text: string;
  if (usage.limit === null) text = t("notIncluded");
  else if (typeof usage.limit === "number")
    text = t("remaining", { remaining: formatNumber(locale, usage.remaining ?? 0), limit: formatNumber(locale, usage.limit) });
  else text = t("unlimited", { used });
  return (
    <p className="text-sm text-muted-foreground" data-testid="lint-usage">
      {text}
    </p>
  );
}

/** Text of one part with its findings highlighted; `marks` are indexes into `findings`. */
function Highlighted({ text, findings, marks }: { text: string; findings: Finding[]; marks: number[] }) {
  const t = useTranslations("lint");
  const spans = marks.map((i) => findings[i]!.location);
  return (
    <p className="whitespace-pre-wrap break-words text-sm text-foreground">
      {segments(text, spans).map((seg, i) => {
        if (seg.findings.length === 0) return <span key={i}>{seg.text}</span>;
        const covering = seg.findings.map((s) => findings[marks[s]!]!);
        const worst = covering.reduce((a, b) => (RANK[b.severity] > RANK[a.severity] ? b : a));
        return (
          <mark key={i} className={cn("rounded-sm px-0.5", MARK_CLASS[worst.severity])} title={t(`signals.${worst.signal}.label`)}>
            {seg.text}
          </mark>
        );
      })}
    </p>
  );
}

interface PartView {
  key: string;
  label: string;
  text: string;
  marks: number[];
}

function partsOf(result: LintResult, draft: DraftState, labels: (key: Finding["location"]["part"], values?: Record<string, string>) => string): PartView[] {
  const views: PartView[] = [];
  const add = (key: string, label: string, text: string, match: (f: Finding) => boolean) => {
    const marks = result.findings.flatMap((f, i) => (match(f) ? [i] : []));
    if (text.trim()) views.push({ key, label, text, marks });
  };
  add("header", labels("header"), draft.header, (f) => f.location.part === "header");
  add("body", labels("body"), draft.body, (f) => f.location.part === "body");
  add("footer", labels("footer"), draft.footer, (f) => f.location.part === "footer");
  buttonsOf(draft.buttons).forEach((b, index) =>
    add(`button-${index}`, labels("button", { number: String(index + 1) }), b, (f) => f.location.part === "button" && f.location.index === index),
  );
  for (const name of variablesOf(draft.header, draft.body, draft.buttons)) {
    add(`sample-${name}`, labels("sample", { name }), draft.samples[name] ?? "", (f) => f.location.part === "sample" && f.location.variable === name);
  }
  return views;
}

interface DraftState {
  header: string;
  body: string;
  footer: string;
  /** One button text per line. */
  buttons: string;
  samples: Record<string, string>;
}

const EMPTY: DraftState = { header: "", body: "", footer: "", buttons: "", samples: {} };

const buttonsOf = (text: string) =>
  text
    .split("\n")
    .map((b) => b.trim())
    .filter(Boolean);

function FindingItem({ finding }: { finding: Finding }) {
  const t = useTranslations("lint");
  const where =
    finding.location.part === "sample"
      ? t("where.sample", { name: finding.location.variable ?? "" })
      : finding.location.part === "button"
        ? t("where.button", { number: String((finding.location.index ?? 0) + 1) })
        : t(`where.${finding.location.part}`);
  return (
    <li className="space-y-2 py-4">
      <div className="flex flex-wrap items-center gap-2">
        <Badge tone={SEVERITY_TONE[finding.severity]}>{t(`severity.${finding.severity}`)}</Badge>
        <span className="font-medium text-foreground">{t(`signals.${finding.signal}.label`)}</span>
        <span className="text-xs text-muted-foreground">{where}</span>
      </div>
      <p className="text-sm text-foreground">
        <mark className={cn("rounded-sm px-0.5", MARK_CLASS[finding.severity])}>
          <bdi>{finding.text}</bdi>
        </mark>
      </p>
      <p className="text-sm text-muted-foreground">{t(`signals.${finding.signal}.why`)}</p>
      {finding.note ? <p className="text-sm text-muted-foreground">{finding.note}</p> : null}
      <div className="flex gap-2 rounded-md bg-surface-muted p-3 text-sm text-foreground">
        <Lightbulb aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-primary" />
        <p>
          <span className="font-medium">{t("rewriteLabel")} </span>
          <bdi>{finding.rewrite}</bdi>
        </p>
      </div>
    </li>
  );
}

const VERDICT: Record<LintResult["verdict"], { tone: "success" | "warning" | "danger"; icon: typeof CircleCheck }> = {
  looks_utility: { tone: "success", icon: CircleCheck },
  needs_review: { tone: "warning", icon: TriangleAlert },
  likely_marketing: { tone: "danger", icon: CircleAlert },
};

function Results({ result, draft }: { result: LintResult; draft: DraftState }) {
  const t = useTranslations("lint");
  const headingId = useId();
  const parts = partsOf(result, draft, (key, values) => t(`parts.${key}`, values));
  const verdict = VERDICT[result.verdict];
  const Icon = verdict.icon;
  return (
    <section aria-labelledby={headingId} className="space-y-4">
      <h2 id={headingId} className="text-lg font-semibold text-foreground">
        {t("resultsTitle")}
      </h2>
      <Callout tone={verdict.tone} icon={<Icon className="size-5" />} title={t(`verdict.${result.verdict}.title`)} role="status">
        {t(`verdict.${result.verdict}.body`, { count: result.findings.length })}
      </Callout>
      {result.findings.length > 0 ? (
        <>
          <Card className="space-y-4">
            {parts.map((p) => (
              <div key={p.key} className="space-y-1">
                <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">{p.label}</h3>
                <Highlighted text={p.text} findings={result.findings} marks={p.marks} />
              </div>
            ))}
          </Card>
          <Card>
            <h3 className="text-sm font-semibold text-foreground">{t("findingsTitle", { count: result.findings.length })}</h3>
            <ul className="divide-y divide-border">
              {result.findings.map((f, i) => (
                <FindingItem key={i} finding={f} />
              ))}
            </ul>
          </Card>
        </>
      ) : null}
      <p className="text-xs text-muted-foreground">{t("advisory")}</p>
    </section>
  );
}

function Refused({ code }: { code: "lint_not_in_plan" | "lint_limit_reached" }) {
  const t = useTranslations();
  return (
    <Callout tone="warning" icon={<TriangleAlert className="size-5" />} title={t(`lint.refused.${code}.title`)} role="alert">
      <p className="mb-2">{t(`errors.${code}`)}</p>
      <Link href={PRICING_PATH} className={linkClass}>
        {t("lint.refused.upgrade")}
      </Link>
    </Callout>
  );
}

export function LintWorkbench() {
  const t = useTranslations("lint");
  const tErrors = useTranslations("errors");
  const auth = useAuth();
  const locale = useLocale();
  const ids = { language: useId(), header: useId(), body: useId(), footer: useId(), buttons: useId(), samples: useId() };
  const [language, setLanguage] = useState<LintLanguage>(
    (LINT_LANGUAGES as readonly string[]).includes(locale) ? (locale as LintLanguage) : "en",
  );
  const [draft, setDraft] = useState<DraftState>(EMPTY);
  const [usage, setUsage] = useState<LintUsage | null>(null);
  const [result, setResult] = useState<{ draft: DraftState; result: LintResult } | null>(null);
  const [error, setError] = useState<LintErrorCode | null>(null);
  const [busy, setBusy] = useState(false);
  const [bodyMissing, setBodyMissing] = useState(false);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    let cancelled = false;
    authorizedLint(auth, getLintInfo)
      .then((info) => !cancelled && setUsage(info.usage))
      .catch(() => {
        // Usage is a hint only; the Lint itself reports errors.
      });
    return () => {
      cancelled = true;
    };
  }, [auth]);

  const variables = useMemo(() => variablesOf(draft.header, draft.body, draft.buttons), [draft.header, draft.body, draft.buttons]);
  const set = (key: keyof Omit<DraftState, "samples">) => (value: string) => setDraft((d) => ({ ...d, [key]: value }));

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!draft.body.trim()) {
      setBodyMissing(true);
      return;
    }
    setBodyMissing(false);
    setBusy(true);
    setError(null);
    const snapshot = { ...draft, samples: { ...draft.samples } };
    const samples = Object.fromEntries(variables.map((v) => [v, snapshot.samples[v] ?? ""]));
    try {
      const res = await authorizedLint(auth, (token) =>
        runLint(token, {
          language,
          draft: {
            header: snapshot.header || undefined,
            body: snapshot.body,
            footer: snapshot.footer || undefined,
            buttons: buttonsOf(snapshot.buttons),
          },
          samples,
        }),
      );
      setResult({ draft: snapshot, result: res });
      setUsage(res.usage);
    } catch (err) {
      const code = err instanceof LintApiError ? err.code : "generic";
      setError(code);
      setResult(null);
      if (code === "lint_not_in_plan" || code === "lint_limit_reached")
        authorizedLint(auth, getLintInfo)
          .then((info) => setUsage(info.usage))
          .catch(() => undefined);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="grid gap-6 lg:grid-cols-2">
      <form onSubmit={submit} noValidate className="space-y-4" aria-label={t("formLabel")}>
        <Card className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-lg font-semibold text-foreground">{t("draftTitle")}</h2>
            {usage ? <UsageLine usage={usage} /> : null}
          </div>
          <p className="text-sm text-muted-foreground">{t("pickLater")}</p>
          <Field id={ids.language} label={t("languageLabel")} hint={t("languageHint")}>
            <Select id={ids.language} value={language} onChange={(e) => setLanguage(e.target.value as LintLanguage)}>
              {LINT_LANGUAGES.map((l) => (
                <option key={l} value={l}>
                  {LOCALE_INFO[l].autonym}
                </option>
              ))}
            </Select>
          </Field>
          <Field id={ids.header} label={t("headerLabel")}>
            <Input id={ids.header} value={draft.header} maxLength={60} onChange={(e) => set("header")(e.target.value)} />
          </Field>
          <Field id={ids.body} label={t("bodyLabel")} hint={t("bodyHint")} error={bodyMissing ? t("bodyRequired") : undefined}>
            <Textarea
              id={ids.body}
              rows={7}
              value={draft.body}
              maxLength={1024}
              aria-invalid={bodyMissing || undefined}
              aria-describedby={`${ids.body}-hint${bodyMissing ? ` ${ids.body}-error` : ""}`}
              onChange={(e) => set("body")(e.target.value)}
            />
          </Field>
          <Field id={ids.footer} label={t("footerLabel")}>
            <Input id={ids.footer} value={draft.footer} maxLength={60} onChange={(e) => set("footer")(e.target.value)} />
          </Field>
          <Field id={ids.buttons} label={t("buttonsLabel")} hint={t("buttonsHint")}>
            <Textarea
              id={ids.buttons}
              rows={3}
              value={draft.buttons}
              aria-describedby={`${ids.buttons}-hint`}
              onChange={(e) => set("buttons")(e.target.value)}
            />
          </Field>
        </Card>
        <Card className="space-y-4">
          <h2 className="text-lg font-semibold text-foreground">{t("samplesTitle")}</h2>
          {variables.length === 0 ? (
            <p className="text-sm text-muted-foreground">{t("samplesEmpty")}</p>
          ) : (
            variables.map((name) => (
              <Field key={name} id={`${ids.samples}-${name}`} label={t("sampleLabel", { name })}>
                <Input
                  id={`${ids.samples}-${name}`}
                  value={draft.samples[name] ?? ""}
                  maxLength={200}
                  onChange={(e) => {
                    const value = e.target.value;
                    setDraft((d) => ({ ...d, samples: { ...d.samples, [name]: value } }));
                  }}
                />
              </Field>
            ))
          )}
        </Card>
        <div className="flex items-center gap-3">
          <Button type="submit" disabled={busy}>
            {t("submit")}
          </Button>
          {busy ? <Spinner label={t("running")} /> : null}
        </div>
      </form>
      <div className="space-y-4" aria-live="polite">
        {error === "lint_not_in_plan" || error === "lint_limit_reached" ? <Refused code={error} /> : null}
        {error && error !== "lint_not_in_plan" && error !== "lint_limit_reached" ? (
          <Callout tone="danger" icon={<CircleAlert className="size-5" />} role="alert">
            {tErrors(error)}
          </Callout>
        ) : null}
        {result ? <Results result={result.result} draft={result.draft} /> : null}
        {!result && !error ? (
          <Card>
            <p className="text-sm text-muted-foreground">{t("emptyResults")}</p>
          </Card>
        ) : null}
      </div>
    </div>
  );
}
