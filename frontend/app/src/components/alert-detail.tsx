"use client";

// Alert detail (ticket 23): `/alerts/view?id=<alert id>` (static export: the id is a query
// value). The Alert with its Playbook (what happened, why it matters, next steps with deep
// links to the Template detail and Lint), its facts, who acknowledged or resolved it, and
// the delivery per Channel (pending / delivered / failed). Acknowledge and resolve here.
// Quality Alerts (ticket 27) show the Phone Number and the rating drop instead of the
// Template; they resolve by themselves when the rating recovers.
// Advisory only: nothing changes in the customer's WhatsApp account.
import { formatCurrency, formatDate, formatDateTime, formatPercent } from "@waba/i18n";
import { Button, Callout, Card, Spinner } from "@waba/ui";
import { ArrowLeft, Check, CheckCheck, CircleAlert, Mail, MessageSquare, TriangleAlert } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { Link } from "@/i18n/navigation";
import {
  type AlertDetail as Detail,
  type AlertErrorCode,
  authorizedAlerts,
  changeAlert,
  getAlert,
} from "@/lib/alerts-api";
import { useAuth } from "@/lib/auth/context";
import { useFeature } from "@/lib/features";
import { microsToAmount } from "@/lib/spend-api";
import { CostImpactView } from "./cost-impact";
import { CHANNELS_PATH } from "./alert-channels";
import { AlertsDisabled, alertCodeOf, alertHref, SeverityIcon, StateBadge } from "./alert-list";
import { CategoryName, useWorkspaceZone } from "./template-monitor";
import { QualityBadge } from "./waba-summary";

/** "Resolved automatically on <date>: the Quality Rating recovered to <rating>." */
function RecoveredLine({ at, rating }: { at: string; rating: string | null }) {
  const t = useTranslations("alertDetail.history");
  const tq = useTranslations("connections.quality");
  if (rating === "GREEN" || rating === "YELLOW" || rating === "RED")
    return <>{t("recovered", { date: at, rating: tq(rating) })}</>;
  return <>{t("recoveredUnknown", { date: at })}</>;
}

const linkClass = "inline-flex items-center gap-1 text-sm font-medium text-primary underline-offset-2 hover:underline";

/** Reads `?id=` from the URL (static export: no dynamic route). */
function useAlertId(): string | null | undefined {
  const [id, setId] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    const read = () => setId(new URLSearchParams(window.location.search).get("id"));
    read();
    window.addEventListener("popstate", read);
    return () => window.removeEventListener("popstate", read);
  }, []);
  return id;
}

export function AlertDetail() {
  const on = useFeature("alerts");
  const [refused, setRefused] = useState(false);
  const id = useAlertId();
  if (on === false || refused) return <AlertsDisabled />;
  if (id === undefined) return null;
  return <DetailView key={id ?? ""} id={id} onDisabled={() => setRefused(true)} />;
}

function NotFound() {
  const t = useTranslations("alertDetail");
  return (
    <Callout tone="info" icon={<CircleAlert className="size-5" />} title={t("notFoundTitle")} role="status">
      {t("notFoundBody")}
    </Callout>
  );
}

function DetailView({ id, onDisabled }: { id: string | null; onDisabled(): void }) {
  const t = useTranslations("alertDetail");
  const ta = useTranslations("templateAnalytics");
  const costTitle = ta("costTitle");
  const tk = useTranslations("alertChannels.kinds");
  const te = useTranslations("errors");
  const auth = useAuth();
  const locale = useLocale();
  const zone = useWorkspaceZone();
  const [detail, setDetail] = useState<Detail | null>(null);
  const [error, setError] = useState<AlertErrorCode | null>(id ? null : "alert_not_found");
  const [actionError, setActionError] = useState<AlertErrorCode | null>(null);
  const [busy, setBusy] = useState<"acknowledge" | "resolve" | null>(null);
  const [attempt, setAttempt] = useState(0);

  const load = useCallback(async () => {
    if (!id) return;
    try {
      setDetail(await authorizedAlerts(auth, (token) => getAlert(token, id, locale)));
      setError(null);
    } catch (e) {
      const code = alertCodeOf(e);
      if (code === "feature_disabled") onDisabled();
      else setError(code);
    }
  }, [auth, id, locale, onDisabled]);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    void load();
  }, [auth.status, load, attempt]);

  const act = async (action: "acknowledge" | "resolve") => {
    if (!id || !detail) return;
    setBusy(action);
    setActionError(null);
    try {
      const { alert } = await authorizedAlerts(auth, (token) => changeAlert(token, id, action, locale));
      setDetail({ ...detail, alert });
    } catch (e) {
      const code = alertCodeOf(e);
      setActionError(code);
      if (code === "alert_resolved") void load();
    } finally {
      setBusy(null);
    }
  };

  const date = (unix: number) => formatDate(locale, unix * 1000, zone);
  const dateTime = (unix: number) => formatDateTime(locale, unix * 1000, zone);
  const back = (
    <Link href="/alerts" className={linkClass}>
      <ArrowLeft aria-hidden="true" className="size-4 rtl:-scale-x-100" />
      {t("back")}
    </Link>
  );

  let body;
  if (error === "alert_not_found") body = <NotFound />;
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
    const { alert: a, playbook, deliveries } = detail;
    const fact = (label: string, value: ReactNode) => (
      <div>
        <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
        <dd className="text-sm text-foreground">{value}</dd>
      </div>
    );
    const active = a.state !== "resolved";
    body = (
      <div className="space-y-6">
        <Card className="space-y-4">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <h2 className="flex flex-wrap items-center gap-2 text-lg font-semibold text-foreground">
              <SeverityIcon severity={a.severity} />
              <span>{a.title}</span>
              <StateBadge state={a.state} />
            </h2>
            {active ? (
              <div className="flex flex-wrap gap-2">
                {a.state === "open" ? (
                  <Button variant="secondary" disabled={busy !== null} onClick={() => void act("acknowledge")}>
                    <Check aria-hidden="true" className="size-4" />
                    {busy === "acknowledge" ? t("acknowledging") : t("acknowledge")}
                  </Button>
                ) : null}
                <Button disabled={busy !== null} onClick={() => void act("resolve")}>
                  <CheckCheck aria-hidden="true" className="size-4" />
                  {busy === "resolve" ? t("resolving") : t("resolve")}
                </Button>
              </div>
            ) : null}
          </div>
          <p className="text-sm text-foreground">{a.summary}</p>
          {actionError ? (
            <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("actionFailed")}>
              {te(actionError)}
            </Callout>
          ) : null}
          {a.first_seen ? (
            <p className="text-sm text-muted-foreground">{a.phone_number ? t("notEmailedQuality") : t("notEmailed")}</p>
          ) : null}
          <dl className="grid gap-3 sm:grid-cols-3">
            {a.template ? (
              <>
                {fact(t("facts.template"), <bdi>{a.template.name}</bdi>)}
                {fact(t("facts.waba"), <bdi>{a.template.waba_id}</bdi>)}
                {fact(t("facts.language"), a.template.language ?? t("facts.none"))}
                {fact(t("facts.from"), <CategoryName category={a.from_category} />)}
                {fact(t("facts.to"), <CategoryName category={a.to_category} />)}
                {fact(
                  costTitle,
                  <CostImpactView
                    impact={a.cost_impact ?? null}
                    unknownReason={a.cost_impact_unknown ?? null}
                  />,
                )}
              </>
            ) : null}
            {a.phone_number ? (
              <>
                {fact(
                  t("facts.phoneNumber"),
                  <bdi className="font-mono">{a.phone_number.display_phone_number ?? a.phone_number.id}</bdi>,
                )}
                {fact(
                  t("facts.verifiedName"),
                  a.phone_number.verified_name ? <bdi>{a.phone_number.verified_name}</bdi> : t("facts.none"),
                )}
                {fact(t("facts.waba"), <bdi>{a.phone_number.waba_id}</bdi>)}
                {fact(t("facts.fromQuality"), a.from_quality ? <QualityBadge rating={a.from_quality} /> : t("facts.notKnown"))}
                {fact(t("facts.toQuality"), <QualityBadge rating={a.to_quality} />)}
              </>
            ) : null}
            {a.budget ? (
              <>
                {fact(
                  t("facts.budgetScope"),
                  a.budget.scope === "waba" && a.budget.waba_id ? (
                    <bdi>{`WABA ${a.budget.waba_id}`}</bdi>
                  ) : (
                    t("facts.budgetWorkspace")
                  ),
                )}
                {fact(t("facts.budgetDate"), <bdi>{a.budget.local_date}</bdi>)}
                {fact(t("facts.budgetPercent"), formatPercent(locale, a.budget.threshold_percent / 100))}
                {fact(
                  t("facts.budgetSpent"),
                  <bdi>{formatCurrency(locale, microsToAmount(a.budget.spent_micros), a.budget.currency)}</bdi>,
                )}
                {fact(
                  t("facts.budgetAmount"),
                  <bdi>{formatCurrency(locale, microsToAmount(a.budget.budget_micros), a.budget.currency)}</bdi>,
                )}
                {a.budget.conversion_missing ? (
                  <p className="text-xs text-muted-foreground sm:col-span-3">{t("facts.budgetConversion")}</p>
                ) : null}
              </>
            ) : null}
            {fact(t("facts.detected"), dateTime(a.detected_at))}
            {a.applies_at ? fact(t("facts.appliesAt"), date(a.applies_at)) : null}
            {a.appeal_until ? fact(t("facts.appealUntil"), date(a.appeal_until)) : null}
          </dl>
        </Card>

        <Card className="space-y-4">
          <h2 className="text-lg font-semibold text-foreground">{t("playbookTitle")}</h2>
          <section className="space-y-1">
            <h3 className="text-sm font-semibold text-foreground">{t("whatTitle")}</h3>
            <p className="text-sm text-foreground">{playbook.what}</p>
          </section>
          <section className="space-y-1">
            <h3 className="text-sm font-semibold text-foreground">{t("whyTitle")}</h3>
            <p className="text-sm text-foreground">{playbook.why}</p>
          </section>
          <section className="space-y-2">
            <h3 className="text-sm font-semibold text-foreground">{t("stepsTitle")}</h3>
            <ol className="list-decimal space-y-2 ps-5">
              {playbook.steps.map((s) => (
                <li key={s.text} className="text-sm text-foreground">
                  <span>{s.text}</span>
                  {s.link ? (
                    <>
                      {" "}
                      <Link href={s.link.path} className={linkClass}>
                        {s.link.label}
                      </Link>
                    </>
                  ) : null}
                </li>
              ))}
            </ol>
          </section>
          <p className="text-xs text-muted-foreground">{t("advisory")}</p>
        </Card>

        <Card className="space-y-3">
          <h2 className="text-lg font-semibold text-foreground">{t("deliveriesTitle")}</h2>
          {deliveries.some((d) => d.status === "failed") ? (
            <Callout tone="warning" role="status" icon={<TriangleAlert className="size-5" />} title={t("deliveryFailedTitle")}>
              {t("deliveryFailedBody")}{" "}
              <Link href={CHANNELS_PATH} className={linkClass}>
                {t("manageChannels")}
              </Link>
            </Callout>
          ) : null}
          {deliveries.length === 0 ? (
            <p className="text-sm text-muted-foreground">{t("deliveriesEmpty")}</p>
          ) : (
            <ul className="divide-y divide-border">
              {deliveries.map((d) => (
                <li key={d.channel_id} className="flex flex-wrap items-center justify-between gap-2 py-2 text-sm">
                  <span className="flex items-center gap-2 text-foreground">
                    {d.channel === "email" ? (
                      <Mail aria-hidden="true" className="size-4" />
                    ) : (
                      <MessageSquare aria-hidden="true" className="size-4" />
                    )}
                    {d.channel_id === "owner-email" ? (
                      t("channels.email")
                    ) : (
                      <>
                        <bdi>{d.channel_name ?? tk(d.channel)}</bdi>
                        {d.channel_name ? <span className="text-muted-foreground">{` · ${tk(d.channel)}`}</span> : null}
                      </>
                    )}
                  </span>
                  <span className={d.status === "failed" ? "font-medium text-danger" : "text-muted-foreground"}>
                    {t(`delivery.${d.status}`)}
                    {d.status === "delivered" && d.delivered_at ? ` · ${dateTime(d.delivered_at)}` : null}
                    {d.status === "pending" && d.next_attempt_at
                      ? ` · ${t("nextAttempt", { date: dateTime(d.next_attempt_at) })}`
                      : null}
                    {d.attempts > 1 ? ` · ${t("attempts", { count: d.attempts })}` : null}
                  </span>
                  {d.status === "failed" ? (
                    <div className="w-full space-y-0.5 text-xs text-danger">
                      <p>{t("failedHint")}</p>
                      {d.last_error ? <p className="break-all">{t("lastError", { reason: d.last_error })}</p> : null}
                    </div>
                  ) : null}
                </li>
              ))}
            </ul>
          )}
        </Card>

        <Card className="space-y-3">
          <h2 className="text-lg font-semibold text-foreground">{t("historyTitle")}</h2>
          <ol className="space-y-2 border-s-2 border-border ps-4 text-sm text-foreground">
            <li>{t("history.raised", { date: dateTime(a.created_at) })}</li>
            {a.repeats > 0 ? <li>{t("history.repeats", { count: a.repeats })}</li> : null}
            {a.acknowledged ? (
              <li>
                {t("history.acknowledged", { email: a.acknowledged.by, date: dateTime(a.acknowledged.at) })}
              </li>
            ) : null}
            {a.resolved ? (
              <li>
                {a.resolved.reason === "recovered" ? (
                  <RecoveredLine at={dateTime(a.resolved.at)} rating={a.resolved.recovered_to ?? null} />
                ) : a.resolved.reason === "superseded" || !a.resolved.by ? (
                  t(a.phone_number ? "history.supersededQuality" : "history.superseded", { date: dateTime(a.resolved.at) })
                ) : (
                  t("history.resolved", { email: a.resolved.by, date: dateTime(a.resolved.at) })
                )}
                {a.resolved.superseded_by ? (
                  <>
                    {" "}
                    <a href={`/${locale}${alertHref(a.resolved.superseded_by)}`} className={linkClass}>
                      {t("history.openNewer")}
                    </a>
                  </>
                ) : null}
              </li>
            ) : null}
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
