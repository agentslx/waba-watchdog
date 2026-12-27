"use client";

// Appeal Pack (ticket 37): `/templates/appeal?id=<template id>&revision=<n>` (static
// export: query values). The backend assembles the pack from stored history; this page
// renders it printable (print CSS in globals.css: no shell, no buttons), with the 60-day
// countdown, snapshots before/after, Category history, Observations, the Lint evidence,
// the appeal text (fill-in, or AI-drafted when `appeal_pack_ai_text` is on and the Plan
// has AI Lints left), CSV/JSON downloads and the WhatsApp Manager filing guide.
// Advisory only: nothing is ever sent to Meta.
import { CopyButton } from "@waba/auth/two-step";
import { formatDate, formatDateTime } from "@waba/i18n";
import { Badge, Button, Callout, Card, Spinner } from "@waba/ui";
import { ArrowLeft, CalendarClock, CircleAlert, Download, Printer, Sparkles } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { Link } from "@/i18n/navigation";
import {
  type AppealDraft,
  AppealApiError,
  type AppealErrorCode,
  type AppealPack as Pack,
  appealPackCsv,
  authorizedAppeal,
  download,
  getAppealDraft,
  getAppealPack,
  startAppealDraft,
} from "@/lib/appeal-api";
import { useAuth } from "@/lib/auth/context";
import { useFeature } from "@/lib/features";
import { PRICING_PATH } from "@/lib/plan-links";
import { Snapshot } from "./template-detail";
import { CategoryBadge, StatusName, useCategoryLabel, useWorkspaceZone } from "./template-monitor";

const linkClass = "inline-flex items-center gap-1 text-sm font-medium text-primary underline-offset-2 hover:underline";
/** How often the page asks for a running AI draft. */
export const DRAFT_POLL_MS = 1500;
const MAX_POLLS = 120;

const codeOf = (e: unknown): AppealErrorCode => (e instanceof AppealApiError ? e.code : "generic");

/** Reads `?id=` and `?revision=` from the URL (static export: no dynamic route). */
function usePackQuery(): { id: string | null; revision: number | null } | undefined {
  const [q, setQ] = useState<{ id: string | null; revision: number | null } | undefined>(undefined);
  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const revision = Number(params.get("revision"));
    setQ({ id: params.get("id"), revision: Number.isInteger(revision) && revision > 0 ? revision : null });
  }, []);
  return q;
}

function Unavailable({ title, body, action }: { title: string; body: string; action?: ReactNode }) {
  return (
    <Callout tone="info" icon={<CircleAlert className="size-5" />} title={title} role="status">
      {body}
      {action ? <div className="mt-2">{action}</div> : null}
    </Callout>
  );
}

export function AppealPackView() {
  const t = useTranslations("appealPack");
  const on = useFeature("appeal_pack");
  const [refused, setRefused] = useState(false);
  const q = usePackQuery();
  if (on === false || refused) return <Unavailable title={t("disabledTitle")} body={t("disabledBody")} />;
  if (q === undefined) return null;
  return <PackLoader id={q.id} revision={q.revision} onDisabled={() => setRefused(true)} />;
}

function PackLoader({ id, revision, onDisabled }: { id: string | null; revision: number | null; onDisabled(): void }) {
  const t = useTranslations("appealPack");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [pack, setPack] = useState<Pack | null>(null);
  const [error, setError] = useState<AppealErrorCode | null>(id ? null : "reclassification_not_found");
  const [attempt, setAttempt] = useState(0);

  const load = useCallback(async () => {
    if (!id) return;
    try {
      setPack(await authorizedAppeal(auth, (token) => getAppealPack(token, id, revision)));
      setError(null);
    } catch (e) {
      const code = codeOf(e);
      if (code === "feature_disabled") onDisabled();
      else setError(code);
    }
  }, [auth, id, revision, onDisabled]);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    void load();
  }, [auth.status, load, attempt]);

  const back = (
    <Link href={id ? `/templates/view?id=${encodeURIComponent(id)}` : "/templates"} className={linkClass} data-print-hide="">
      <ArrowLeft aria-hidden="true" className="size-4 rtl:-scale-x-100" />
      {t("back")}
    </Link>
  );
  let body;
  if (error === "appeal_pack_not_in_plan")
    body = (
      <Unavailable
        title={t("notInPlanTitle")}
        body={t("notInPlanBody")}
        action={
          <Link href={PRICING_PATH} className={linkClass}>
            {t("upgrade")}
          </Link>
        }
      />
    );
  else if (error === "reclassification_not_found" || error === "template_not_found")
    body = <Unavailable title={t("notFoundTitle")} body={t("notFoundBody")} />;
  else if (error)
    body = (
      <div className="space-y-3">
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("loadFailed")}>
          {te(error)}
        </Callout>
        <Button variant="secondary" onClick={() => setAttempt((n) => n + 1)}>
          {t("retry")}
        </Button>
      </div>
    );
  else if (!pack) body = <Spinner label={t("loading")} />;
  else body = <PackBody pack={pack} />;
  return (
    <div className="space-y-4">
      {back}
      {body}
    </div>
  );
}

function Countdown({ pack }: { pack: Pack }) {
  const t = useTranslations("appealPack.countdown");
  const locale = useLocale();
  const zone = useWorkspaceZone();
  const r = pack.reclassification;
  const deadline = formatDate(locale, r.deadline * 1000, zone);
  if (r.expired)
    return (
      <Callout tone="danger" role="status" icon={<CalendarClock className="size-5" />} title={t("expiredTitle")}>
        {t("expiredBody", { date: deadline })}
      </Callout>
    );
  return (
    <Callout
      tone={r.days_left <= 7 ? "danger" : r.days_left <= 21 ? "warning" : "info"}
      role="status"
      icon={<CalendarClock className="size-5" />}
      title={t("daysLeft", { count: r.days_left })}
    >
      <p>{t("deadline", { date: deadline })}</p>
      <p className="text-sm">{t("note", { date: formatDate(locale, r.at * 1000, zone) })}</p>
    </Callout>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <Card className="space-y-3 break-inside-avoid print:shadow-none">
      <h2 className="text-lg font-semibold text-foreground">{title}</h2>
      {children}
    </Card>
  );
}

function PackBody({ pack }: { pack: Pack }) {
  const t = useTranslations("appealPack");
  const td = useTranslations("templateDetail");
  const tl = useTranslations("lint");
  const locale = useLocale();
  const zone = useWorkspaceZone();
  const label = useCategoryLabel();
  const lintOn = useFeature("lint_rules");
  const [text, setText] = useState(pack.draft?.state === "done" && pack.draft.text ? pack.draft.text : pack.appeal_text);
  const x = pack.template;
  const r = pack.reclassification;
  const date = (unix: number) => formatDate(locale, unix * 1000, zone);
  const dateTime = (unix: number) => formatDateTime(locale, unix * 1000, zone);
  const fileBase = `appeal-pack-${x.id}-r${r.revision}`;
  const fact = (name: string, value: ReactNode) => (
    <div>
      <dt className="text-xs font-medium text-muted-foreground">{name}</dt>
      <dd className="text-sm text-foreground">{value}</dd>
    </div>
  );
  const changeArgs = { name: x.name, to: label(r.to), date: date(r.at) };
  const labels = {
    waba: td("facts.waba"),
    language: td("facts.language"),
    none: td("facts.none"),
    category: td("facts.category"),
    status: td("facts.status"),
  };
  const revisionLine = (v: { revision: number; observed_at: number }) =>
    td("revision", { number: v.revision, date: dateTime(v.observed_at) });
  return (
    <div className="space-y-6">
      <div className="flex flex-wrap gap-2" data-print-hide="">
        <Button onClick={() => window.print()}>
          <Printer aria-hidden="true" className="size-4" />
          {t("actions.print")}
        </Button>
        <Button variant="secondary" onClick={() => download(`${fileBase}.csv`, "text/csv;charset=utf-8", appealPackCsv(pack, text))}>
          <Download aria-hidden="true" className="size-4" />
          {t("actions.csv")}
        </Button>
        <Button
          variant="secondary"
          onClick={() => download(`${fileBase}.json`, "application/json", JSON.stringify({ ...pack, appeal_text: text }, null, 2))}
        >
          <Download aria-hidden="true" className="size-4" />
          {t("actions.json")}
        </Button>
      </div>
      <Countdown pack={pack} />
      <Section title={t("summary.title")}>
        <p className="text-sm text-foreground">
          {r.from ? t("summary.changeLine", { ...changeArgs, from: label(r.from) }) : t("summary.changeLineUnknown", changeArgs)}
        </p>
        <dl className="grid gap-3 sm:grid-cols-3">
          {fact(t("summary.template"), <bdi>{x.name}</bdi>)}
          {fact(t("summary.templateId"), <bdi>{x.id}</bdi>)}
          {fact(labels.waba, <bdi>{x.waba_id}</bdi>)}
          {fact(labels.language, x.language ?? labels.none)}
          {fact(labels.category, <CategoryBadge category={x.category} />)}
          {fact(labels.status, <StatusName status={x.status} />)}
        </dl>
      </Section>
      <Section title={t("snapshots.title")}>
        {pack.content_unchanged !== null ? (
          <p className="text-sm text-foreground">{pack.content_unchanged ? t("snapshots.unchanged") : t("snapshots.changed")}</p>
        ) : null}
        <div className="grid gap-4 md:grid-cols-2">
          <div className="space-y-2">
            <h3 className="flex flex-wrap items-center gap-2 text-sm font-semibold text-foreground">
              {t("snapshots.before")}
              {pack.before ? <CategoryBadge category={pack.before.category} /> : null}
            </h3>
            {pack.before ? (
              <Snapshot components={pack.before.components} />
            ) : (
              <p className="text-sm text-muted-foreground">{t("snapshots.noBefore")}</p>
            )}
          </div>
          <div className="space-y-2">
            <h3 className="flex flex-wrap items-center gap-2 text-sm font-semibold text-foreground">
              {t("snapshots.after")}
              <CategoryBadge category={pack.after.category} />
            </h3>
            <Snapshot components={pack.after.components} />
          </div>
        </div>
      </Section>
      <Section title={t("history.title")}>
        <ol className="space-y-2">
          {pack.category_history.map((s) => (
            <li key={s.revision} className="flex flex-wrap items-center gap-2 border-s-2 border-border ps-3 text-sm">
              <span className="text-muted-foreground">{dateTime(s.at)}</span>
              <CategoryBadge category={s.category} />
              {s.correct_category ? <span>{t("history.announced", { category: label(s.correct_category) })}</span> : null}
              {s.changes.map((c) => (
                <Badge key={c} tone={c === "category_applied" ? "danger" : c === "impending" ? "warning" : "neutral"}>
                  {td(`changes.${c}`)}
                </Badge>
              ))}
            </li>
          ))}
        </ol>
      </Section>
      <Section title={t("observations.title")}>
        {pack.observations.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t("observations.empty")}</p>
        ) : (
          <ul className="space-y-1 text-sm text-foreground">
            {pack.observations.map((o) => (
              <li key={`${o.observed_at}-${o.category}-${o.correct_category}`}>
                {o.correct_category
                  ? t("observations.lineAnnounced", {
                      date: dateTime(o.observed_at),
                      category: label(o.category),
                      correct: label(o.correct_category),
                    })
                  : t("observations.line", { date: dateTime(o.observed_at), category: label(o.category) })}
              </li>
            ))}
          </ul>
        )}
      </Section>
      <Section title={t("timeline.title")}>
        <ol className="space-y-1 text-sm">
          {pack.timeline.map((v) => (
            <li key={v.revision} className="flex flex-wrap items-center gap-2">
              <span className="text-muted-foreground">{revisionLine(v)}</span>
              {v.changes.map((c) => (
                <span key={c}>{td(`changes.${c}`)}</span>
              ))}
            </li>
          ))}
        </ol>
      </Section>
      <Section title={t("evidence.title")}>
        {pack.evidence.unavailable === "no_content" ? (
          <p className="text-sm text-muted-foreground">{t("evidence.noContent")}</p>
        ) : pack.evidence.unavailable === "language_unsupported" || !pack.evidence.verdict ? (
          <p className="text-sm text-muted-foreground">{t("evidence.languageUnsupported")}</p>
        ) : (
          <div className="space-y-2">
            <p className="text-sm text-muted-foreground">{t("evidence.intro")}</p>
            <p className="text-sm font-semibold text-foreground">{tl(`verdict.${pack.evidence.verdict}.title`)}</p>
            {pack.evidence.findings.length ? (
              <ul className="space-y-1 text-sm">
                {pack.evidence.findings.map((f) => (
                  <li key={`${f.location.part}-${f.location.index ?? ""}-${f.location.variable ?? ""}-${f.location.start}`}>
                    <Badge tone={f.severity === "high" ? "danger" : "warning"}>{tl(`severity.${f.severity}`)}</Badge>{" "}
                    <bdi className="font-medium">{f.text}</bdi> {tl(`signals.${f.signal}.label`)}
                  </li>
                ))}
              </ul>
            ) : (
              <p className="text-sm text-foreground">{t("evidence.clean")}</p>
            )}
            {lintOn !== false ? (
              <Link href={`/templates/lint?template=${encodeURIComponent(x.id)}`} className={linkClass} data-print-hide="">
                {t("evidence.lintLink")}
              </Link>
            ) : null}
          </div>
        )}
      </Section>
      <AppealText pack={pack} text={text} onText={setText} />
      <Section title={t("guide.title")}>
        <p className="text-sm text-muted-foreground">{t("guide.intro")}</p>
        <ol className="list-decimal space-y-1 ps-5 text-sm text-foreground">
          <li>{t("guide.s1")}</li>
          <li>{t("guide.s2", { name: x.name })}</li>
          <li>{t("guide.s3")}</li>
          <li>{t("guide.s4")}</li>
          <li>{t("guide.s5", { date: date(r.deadline) })}</li>
        </ol>
        <p className="text-sm text-muted-foreground">{t("advisory")}</p>
      </Section>
      <p className="text-xs text-muted-foreground">{t("generatedAt", { date: dateTime(pack.generated_at) })}</p>
    </div>
  );
}

function AppealText({ pack, text, onText }: { pack: Pack; text: string; onText(text: string): void }) {
  const t = useTranslations("appealPack.text");
  const tai = useTranslations("lint.ai");
  const auth = useAuth();
  const aiOn = useFeature("appeal_pack_ai_text");
  const [draft, setDraft] = useState<AppealDraft | null>(pack.draft);
  const [state, setState] = useState(pack.ai.state);
  const [usage, setUsage] = useState(pack.ai.usage);
  const [busy, setBusy] = useState(false);
  const id = pack.template.id;
  const revision = pack.reclassification.revision;
  const running = draft?.state === "pending" || draft?.state === "running";

  useEffect(() => {
    if (!running) return;
    let polls = 0;
    let cancelled = false;
    const timer = window.setInterval(async () => {
      polls += 1;
      if (polls > MAX_POLLS) window.clearInterval(timer);
      try {
        const res = await authorizedAppeal(auth, (token) => getAppealDraft(token, id, revision));
        if (cancelled) return;
        setUsage(res.usage);
        if (res.draft) {
          setDraft(res.draft);
          if (res.draft.state === "done" && res.draft.text) onText(res.draft.text);
        }
      } catch {
        // Keep polling; a lasting failure ends at MAX_POLLS.
      }
    }, DRAFT_POLL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [auth, id, revision, running, onText]);

  const start = async () => {
    setBusy(true);
    try {
      const res = await authorizedAppeal(auth, (token) => startAppealDraft(token, id, revision));
      setUsage(res.usage);
      if (res.draft) setDraft(res.draft);
      else if (res.state !== "none" && res.state !== "pending" && res.state !== "running" && res.state !== "done" && res.state !== "failed")
        setState(res.state);
    } catch {
      setDraft({ id: "", state: "failed", failure: "provider_error", text: null, created_at: 0 });
    } finally {
      setBusy(false);
    }
  };

  const showAi = aiOn === true && state !== "disabled";
  const usageLine =
    usage.limit === null
      ? null
      : usage.remaining === null
        ? tai("usage.unlimited", { used: usage.used })
        : tai("usage.remaining", { remaining: usage.remaining, limit: String(usage.limit) });
  return (
    <Section title={t("title")}>
      <p className="text-sm text-muted-foreground">{t("fillIn")}</p>
      {showAi ? (
        <div className="space-y-2" data-print-hide="">
          {state === "available" ? (
            <div className="flex flex-wrap items-center gap-3">
              <Button variant="secondary" disabled={busy || running} onClick={() => void start()}>
                <Sparkles aria-hidden="true" className="size-4" />
                {draft?.state === "done" ? t("aiRedo") : t("aiButton")}
              </Button>
              {usageLine ? <span className="text-sm text-muted-foreground">{usageLine}</span> : null}
            </div>
          ) : (
            <p className="text-sm text-muted-foreground" role="status">
              {t(`aiState.${state}`)}
            </p>
          )}
          {running ? <Spinner label={t("aiRunning")} /> : null}
          {draft?.state === "done" ? (
            <p className="text-sm text-foreground" role="status">
              {t("aiDone")}
            </p>
          ) : null}
          {draft?.state === "failed" ? (
            <p className="text-sm text-danger" role="alert">
              {t("aiFailed")}
            </p>
          ) : null}
          {draft?.state === "done" && text !== pack.appeal_text ? (
            <Button variant="secondary" onClick={() => onText(pack.appeal_text)}>
              {t("useTemplate")}
            </Button>
          ) : null}
        </div>
      ) : null}
      <label className="block space-y-1">
        <span className="text-sm font-medium text-foreground">{t("label")}</span>
        <textarea
          className="min-h-80 w-full rounded-md border border-border bg-surface p-3 font-mono text-sm text-foreground print:hidden"
          value={text}
          onChange={(e) => onText(e.target.value)}
        />
      </label>
      <pre className="hidden whitespace-pre-wrap break-words text-sm text-foreground print:block">{text}</pre>
      <div data-print-hide="">
        <CopyButton text={text} label={t("copy")} copiedLabel={t("copied")} />
      </div>
    </Section>
  );
}
