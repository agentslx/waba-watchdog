"use client";

// Template detail (ticket 22): `/templates/view?id=<template id>` (static export: the id
// is a query value). Current Category, Reclassification flag, current content, and the
// history: one revision per change (first read, Category changed, Reclassification
// announced or withdrawn, status or content changed), each with its content snapshot.
// Read only.
import { formatDate, formatDateTime } from "@waba/i18n";
import { Badge, Button, Callout, Card, Spinner } from "@waba/ui";
import { ArrowLeft, CircleAlert, FileCheck, SearchCheck } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { Link } from "@/i18n/navigation";
import { appealPackPath } from "@/lib/appeal-api";
import { CostImpactView, TemplateVolumeLine } from "./cost-impact";
import { useAuth } from "@/lib/auth/context";
import { useFeature } from "@/lib/features";
import {
  authorizedTemplates,
  draftOf,
  getTemplate,
  TemplateApiError,
  type TemplateComponent,
  type TemplateDetail as Detail,
  type TemplateErrorCode,
} from "@/lib/templates-api";
import {
  CategoryBadge,
  CategoryName,
  FLAG_TONE,
  FlagLine,
  MonitoringDisabled,
  StatusName,
  useCategoryLabel,
  useWorkspaceZone,
} from "./template-monitor";

const linkClass = "inline-flex items-center gap-1 text-sm font-medium text-primary underline-offset-2 hover:underline";

export function Snapshot({ components }: { components: TemplateComponent[] | null }) {
  const t = useTranslations("templateDetail");
  const parts = draftOf(components);
  if (!parts.header && !parts.body && !parts.footer && parts.buttons.length === 0)
    return <p className="text-sm text-muted-foreground">{t("noContent")}</p>;
  const row = (label: string, text: string) =>
    text ? (
      <div>
        <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
        <dd className="whitespace-pre-wrap break-words text-sm text-foreground">
          <bdi>{text}</bdi>
        </dd>
      </div>
    ) : null;
  return (
    <dl className="space-y-2 rounded-md border border-border bg-surface-muted p-3">
      {row(t("parts.header"), parts.header)}
      {row(t("parts.body"), parts.body)}
      {row(t("parts.footer"), parts.footer)}
      {row(t("parts.buttons"), parts.buttons.join("\n"))}
    </dl>
  );
}

/** Reads `?id=` from the URL (static export: no dynamic route). */
function useTemplateId(): string | null | undefined {
  const [id, setId] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    setId(new URLSearchParams(window.location.search).get("id"));
  }, []);
  return id;
}

const codeOf = (e: unknown): TemplateErrorCode => (e instanceof TemplateApiError ? e.code : "generic");

export function TemplateDetail() {
  const on = useFeature("template_monitoring");
  const [refused, setRefused] = useState(false);
  const id = useTemplateId();
  if (on === false || refused) return <MonitoringDisabled />;
  if (id === undefined) return null;
  return <DetailView id={id} onDisabled={() => setRefused(true)} />;
}

function NotFound() {
  const t = useTranslations("templateDetail");
  return (
    <Callout tone="info" icon={<CircleAlert className="size-5" />} title={t("notFoundTitle")} role="status">
      {t("notFoundBody")}
    </Callout>
  );
}

function DetailView({ id, onDisabled }: { id: string | null; onDisabled(): void }) {
  const t = useTranslations("templateDetail");
  const ta = useTranslations("templateAnalytics");
  const tm = useTranslations("templates.monitor");
  const te = useTranslations("errors");
  const auth = useAuth();
  const locale = useLocale();
  const zone = useWorkspaceZone();
  const lintOn = useFeature("lint_rules");
  const appealOn = useFeature("appeal_pack");
  const appealLabel = useTranslations("appealPack")("open");
  const volumeTitle = ta("volumeTitle");
  const costTitle = ta("costTitle");
  const label = useCategoryLabel();
  const [detail, setDetail] = useState<Detail | null>(null);
  const [error, setError] = useState<TemplateErrorCode | null>(id ? null : "template_not_found");
  const [attempt, setAttempt] = useState(0);

  const load = useCallback(async () => {
    if (!id) return;
    try {
      setDetail(await authorizedTemplates(auth, (token) => getTemplate(token, id)));
      setError(null);
    } catch (e) {
      const code = codeOf(e);
      if (code === "feature_disabled") onDisabled();
      else setError(code);
    }
  }, [auth, id, onDisabled]);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    void load();
  }, [auth.status, load, attempt]);

  const back = (
    <Link href="/templates" className={linkClass}>
      <ArrowLeft aria-hidden="true" className="size-4 rtl:-scale-x-100" />
      {t("back")}
    </Link>
  );

  let body;
  if (error === "template_not_found") body = <NotFound />;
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
  else if (!detail) body = <Spinner label={t("loading")} />;
  else {
    const x = detail.template;
    const fact = (label: string, value: ReactNode) => (
      <div>
        <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
        <dd className="text-sm text-foreground">{value}</dd>
      </div>
    );
    body = (
      <div className="space-y-6">
        <Card className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <h2 className="flex flex-wrap items-center gap-2 text-lg font-semibold text-foreground">
              <bdi>{x.name}</bdi>
              {x.flag ? <Badge tone={FLAG_TONE[x.flag]}>{tm(`flag.${x.flag}`)}</Badge> : null}
            </h2>
            <div className="flex flex-wrap gap-3">
            {x.flag === "applied" && appealOn !== false ? (
              <Link href={appealPackPath(x.id)} className={linkClass}>
                <FileCheck aria-hidden="true" className="size-4" />
                {appealLabel}
              </Link>
            ) : null}
            {lintOn !== false ? (
              <Link href={`/templates/lint?template=${encodeURIComponent(x.id)}`} className={linkClass}>
                <SearchCheck aria-hidden="true" className="size-4" />
                {t("lintLink")}
              </Link>
            ) : null}
            </div>
          </div>
          {x.flag ? (
            <p className="text-sm text-foreground">
              <FlagLine template={x} />
            </p>
          ) : null}
          <dl className="grid gap-3 sm:grid-cols-3">
            {fact(t("facts.category"), <CategoryBadge category={x.category} />)}
            {fact(t("facts.correctCategory"), x.correct_category ? <CategoryName category={x.correct_category} /> : t("facts.none"))}
            {fact(t("facts.status"), <StatusName status={x.status} />)}
            {fact(t("facts.language"), x.language ?? t("facts.none"))}
            {fact(t("facts.waba"), <bdi>{x.waba_id}</bdi>)}
            {fact(t("facts.firstSeen"), formatDate(locale, x.first_seen_at * 1000, zone))}
          </dl>
          <div className="space-y-2">
            <h3 className="text-sm font-semibold text-foreground">{t("contentTitle")}</h3>
            <Snapshot components={detail.components} />
          </div>
        </Card>
        <Card className="space-y-3">
          <h2 className="text-lg font-semibold text-foreground">{volumeTitle}</h2>
          <TemplateVolumeLine volume={detail.volume ?? null} />
          {x.flag ? (
            <>
              <h2 className="text-lg font-semibold text-foreground">{costTitle}</h2>
              <CostImpactView impact={detail.cost_impact ?? null} volume={detail.volume ?? null} />
            </>
          ) : null}
        </Card>
        <Card className="space-y-3">
          <h2 className="text-lg font-semibold text-foreground">{t("historyTitle")}</h2>
          <ol className="space-y-4">
            {detail.history.map((r) => (
              <li key={r.revision} className="space-y-2 border-s-2 border-border ps-4">
                <p className="text-sm font-medium text-foreground">
                  {t("revision", { number: r.revision, date: formatDateTime(locale, r.observed_at * 1000, zone) })}
                </p>
                <ul className="flex flex-wrap gap-2">
                  {r.changes.map((c) => (
                    <li key={c}>
                      <Badge tone={c === "category_applied" ? "danger" : c === "impending" ? "warning" : "neutral"}>
                        {t(`changes.${c}`)}
                      </Badge>
                    </li>
                  ))}
                </ul>
                <p className="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
                  {r.changes.includes("category_applied") && r.previous_category ? (
                    <>
                      <CategoryName category={r.previous_category} />
                      <ArrowLeft aria-hidden="true" className="size-4 rotate-180 rtl:rotate-0" />
                    </>
                  ) : null}
                  <CategoryBadge category={r.category} />
                  {r.correct_category ? (
                    <span>{t("upcoming", { category: label(r.correct_category) })}</span>
                  ) : null}
                  <span>
                    <StatusName status={r.status} />
                  </span>
                </p>
                <details>
                  <summary className="cursor-pointer text-sm text-primary">{t("snapshotTitle")}</summary>
                  <div className="mt-2">
                    <Snapshot components={r.components} />
                  </div>
                </details>
              </li>
            ))}
          </ol>
        </Card>
      </div>
    );
  }
  return (
    <div className="space-y-4">
      {back}
      {body}
    </div>
  );
}
