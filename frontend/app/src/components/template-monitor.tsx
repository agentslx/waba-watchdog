"use client";

// Templates page body (ticket 22): the flagged-templates view (Impending Reclassification:
// Meta's `correct_category` differs; Applied: Meta changed the Category, with the 60-day
// appeal deadline) and every Template of the Workspace with its Category. Each row opens
// the Template detail (history + snapshots). Read only. Flag `template_monitoring`:
// `=== false` or a backend 403 `feature_disabled` shows the "not available" state.
import { formatDate } from "@waba/i18n";
import { Badge, Button, Callout, Card, EmptyState, Spinner, type Tone } from "@waba/ui";
import { CircleAlert, FileText, ShieldAlert, TriangleAlert } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useCallback, useEffect, useState } from "react";
import { Link } from "@/i18n/navigation";
import { useAuth } from "@/lib/auth/context";
import { appealPackPath } from "@/lib/appeal-api";
import { useFeature } from "@/lib/features";
import { useOptionalProfile } from "@/lib/profile";
import {
  authorizedTemplates,
  categoryKey,
  listTemplates,
  TemplateApiError,
  type TemplateErrorCode,
  type TemplateFlag,
  type TemplateSummary,
} from "@/lib/templates-api";

export const FLAG_TONE: Record<TemplateFlag, Tone> = { impending: "warning", applied: "danger" };
const CATEGORY_TONE: Record<string, Tone> = { marketing: "warning", utility: "info", authentication: "success", service: "neutral" };

export const detailHref = (id: string) => `/templates/view?id=${encodeURIComponent(id)}`;

export function useWorkspaceZone(): string {
  return useOptionalProfile()?.profile.workspace.timezone ?? "UTC";
}

/** Meta's Category as its (never translated) name; unknown values as Meta sent them. */
export function CategoryName({ category }: { category: string | null }) {
  const t = useTranslations("templates");
  const key = categoryKey(category);
  if (key) return <>{t(`categories.${key}`)}</>;
  return <>{category ?? t("monitor.unknownCategory")}</>;
}

const STATUSES = ["approved", "pending", "rejected", "paused", "disabled", "in_appeal"] as const;

/** Meta's Template status, translated when known (`APPROVED`, `PAUSED`, ...). */
export function StatusName({ status }: { status: string | null }) {
  const t = useTranslations("templates.monitor");
  const key = STATUSES.find((s) => s === status?.toLowerCase());
  if (key) return <>{t(`status.${key}`)}</>;
  return <>{status ?? t("unknownStatus")}</>;
}

export function CategoryBadge({ category }: { category: string | null }) {
  const key = categoryKey(category);
  return (
    <Badge tone={key ? CATEGORY_TONE[key] : "neutral"}>
      <CategoryName category={category} />
    </Badge>
  );
}

export function useCategoryLabel() {
  const t = useTranslations("templates");
  return (category: string | null) => {
    const key = categoryKey(category);
    return key ? t(`categories.${key}`) : (category ?? t("monitor.unknownCategory"));
  };
}

/** One sentence on what Meta is doing with the Template. */
export function FlagLine({ template }: { template: TemplateSummary }) {
  const t = useTranslations("templates.monitor");
  const locale = useLocale();
  const zone = useWorkspaceZone();
  const label = useCategoryLabel();
  const date = (unix: number) => formatDate(locale, unix * 1000, zone);
  if (template.flag === "impending" && template.correct_category)
    return (
      <>
        {t("impendingLine", {
          from: label(template.category),
          to: label(template.correct_category),
          date: date(template.impending_since ?? template.changed_at),
        })}
      </>
    );
  if (template.flag === "applied" && template.applied) {
    const a = template.applied;
    const args = { to: label(a.to), date: date(a.at), deadline: date(a.appeal_until) };
    return <>{a.from ? t("appliedLine", { ...args, from: label(a.from) }) : t("appliedLineUnknown", args)}</>;
  }
  return null;
}

/** Template monitoring is switched off for this Workspace. */
export function MonitoringDisabled() {
  const t = useTranslations("templates.monitor");
  return (
    <Callout tone="info" icon={<CircleAlert className="size-5" />} title={t("disabledTitle")} role="status">
      {t("disabledBody")}
    </Callout>
  );
}

const codeOf = (e: unknown): TemplateErrorCode => (e instanceof TemplateApiError ? e.code : "generic");

export function TemplateMonitor() {
  const on = useFeature("template_monitoring");
  const [refused, setRefused] = useState(false);
  if (on === false || refused) return <MonitoringDisabled />;
  return <Monitor onDisabled={() => setRefused(true)} />;
}

function Monitor({ onDisabled }: { onDisabled(): void }) {
  const t = useTranslations("templates.monitor");
  const appealLabel = useTranslations("appealPack")("open");
  const appealOn = useFeature("appeal_pack");
  const tTemplates = useTranslations("templates");
  const te = useTranslations("errors");
  const auth = useAuth();
  const locale = useLocale();
  const zone = useWorkspaceZone();
  const [templates, setTemplates] = useState<TemplateSummary[] | null>(null);
  const [error, setError] = useState<TemplateErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);

  const load = useCallback(async () => {
    try {
      const list = await authorizedTemplates(auth, (token) => listTemplates(token));
      setTemplates(list);
      setError(null);
    } catch (e) {
      const code = codeOf(e);
      if (code === "feature_disabled") onDisabled();
      else setError(code);
    }
  }, [auth, onDisabled]);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    void load();
  }, [auth.status, load, attempt]);

  if (error)
    return (
      <div className="space-y-3">
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("loadFailed")}>
          {te(error)}
        </Callout>
        <Button variant="secondary" onClick={() => setAttempt((n) => n + 1)}>
          {t("retry")}
        </Button>
      </div>
    );
  if (!templates) return <Spinner label={t("loading")} />;
  const empty = { title: tTemplates("emptyTitle"), body: tTemplates("emptyBody") };
  if (templates.length === 0)
    return <EmptyState title={empty.title} body={empty.body} icon={<FileText className="size-6" />} />;

  const flagged = templates
    .filter((x) => x.flag)
    .sort((a, b) => (a.flag === b.flag ? b.changed_at - a.changed_at : a.flag === "impending" ? -1 : 1));
  const all = [...templates].sort((a, b) => a.name.localeCompare(b.name, locale));

  return (
    <div className="space-y-6">
      <Card className="space-y-3">
        <div className="space-y-1">
          <h2 className="text-lg font-semibold text-foreground">{t("flaggedTitle")}</h2>
          <p className="text-sm text-muted-foreground">{t("flaggedDescription")}</p>
        </div>
        {flagged.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t("flaggedEmpty")}</p>
        ) : (
          <ul className="divide-y divide-border">
            {flagged.map((x) => (
              <li key={x.id} className="flex flex-wrap items-start justify-between gap-3 py-3">
                <div className="min-w-0 space-y-1">
                  <p className="flex flex-wrap items-center gap-2 font-medium text-foreground">
                    {x.flag === "impending" ? (
                      <TriangleAlert aria-hidden="true" className="size-4 text-warning" />
                    ) : (
                      <ShieldAlert aria-hidden="true" className="size-4 text-danger" />
                    )}
                    <bdi>{x.name}</bdi>
                    <Badge tone={FLAG_TONE[x.flag!]}>{t(`flag.${x.flag!}`)}</Badge>
                  </p>
                  <p className="text-sm text-muted-foreground">
                    <FlagLine template={x} />
                  </p>
                </div>
                <div className="flex flex-wrap gap-3">
                  {x.flag === "applied" && appealOn !== false ? (
                    <Link href={appealPackPath(x.id)} className="text-sm font-medium text-primary underline-offset-2 hover:underline">
                      {appealLabel}
                      <span className="sr-only">
                        {" "}
                        <bdi>{x.name}</bdi>
                      </span>
                    </Link>
                  ) : null}
                  <Link href={detailHref(x.id)} className="text-sm font-medium text-primary underline-offset-2 hover:underline">
                    {t("open")}
                    <span className="sr-only">
                      {" "}
                      <bdi>{x.name}</bdi>
                    </span>
                  </Link>
                </div>
              </li>
            ))}
          </ul>
        )}
      </Card>
      <Card className="space-y-3">
        <div className="flex flex-wrap items-baseline justify-between gap-2">
          <h2 className="text-lg font-semibold text-foreground">{t("allTitle")}</h2>
          <p className="text-sm text-muted-foreground">{t("allCount", { count: all.length })}</p>
        </div>
        <p className="text-sm text-muted-foreground">{t("checkedNote")}</p>
        <div className="overflow-x-auto">
          <table className="w-full min-w-[32rem] text-start text-sm">
            <thead className="text-muted-foreground">
              <tr className="border-b border-border">
                <th scope="col" className="py-2 pe-3 text-start font-medium">
                  {t("columns.name")}
                </th>
                <th scope="col" className="py-2 pe-3 text-start font-medium">
                  {t("columns.category")}
                </th>
                <th scope="col" className="py-2 pe-3 text-start font-medium">
                  {t("columns.status")}
                </th>
                <th scope="col" className="py-2 text-start font-medium">
                  {t("columns.changed")}
                </th>
              </tr>
            </thead>
            <tbody>
              {all.map((x) => (
                <tr key={x.id} className="border-b border-border last:border-0">
                  <td className="py-2 pe-3">
                    <Link href={detailHref(x.id)} className="font-medium text-primary underline-offset-2 hover:underline">
                      <bdi>{x.name}</bdi>
                    </Link>
                    {x.language ? <span className="ms-2 text-xs text-muted-foreground">{x.language}</span> : null}
                  </td>
                  <td className="py-2 pe-3">
                    <span className="flex flex-wrap items-center gap-1">
                      <CategoryBadge category={x.category} />
                      {x.flag ? <Badge tone={FLAG_TONE[x.flag]}>{t(`flag.${x.flag}`)}</Badge> : null}
                    </span>
                  </td>
                  <td className="py-2 pe-3 text-muted-foreground">
                    <StatusName status={x.status} />
                  </td>
                  <td className="py-2 text-muted-foreground">{formatDate(locale, x.changed_at * 1000, zone)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Card>
    </div>
  );
}
