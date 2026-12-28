"use client";

// Alerts page body (ticket 23): every Alert of the Workspace, newest first, with its state
// (open, acknowledged, resolved), filters by state and type, and paging ("Show more").
// Titles and summaries come rendered from the backend in the UI locale. Each row opens
// the Alert detail with its Playbook. Flag `alerts`: `=== false` or a backend 403
// `feature_disabled` shows the "not available" state.
import { formatDateTime } from "@waba/i18n";
import { Badge, Button, Callout, Card, EmptyState, Field, Select, Spinner, type Tone } from "@waba/ui";
import { BellOff, CircleAlert, Info, ShieldAlert, TriangleAlert } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useCallback, useEffect, useState } from "react";
import { Link } from "@/i18n/navigation";
import {
  ALERT_STATES,
  ALERT_TYPES,
  type Alert,
  AlertApiError,
  type AlertErrorCode,
  type AlertSeverity,
  type AlertState,
  type AlertType,
  authorizedAlerts,
  listAlerts,
} from "@/lib/alerts-api";
import { useAuth } from "@/lib/auth/context";
import { useFeature } from "@/lib/features";
import { useWorkspaceZone } from "./template-monitor";
import { QualityBadge } from "./waba-summary";

export const STATE_TONE: Record<AlertState, Tone> = { open: "danger", acknowledged: "warning", resolved: "success" };

export const alertHref = (id: string) => `/alerts/view/?id=${encodeURIComponent(id)}`;

export function SeverityIcon({ severity }: { severity: AlertSeverity }) {
  if (severity === "critical") return <ShieldAlert aria-hidden="true" className="size-4 shrink-0 text-danger" />;
  if (severity === "warning") return <TriangleAlert aria-hidden="true" className="size-4 shrink-0 text-warning" />;
  return <Info aria-hidden="true" className="size-4 shrink-0 text-info" />;
}

export function StateBadge({ state }: { state: AlertState }) {
  const t = useTranslations("alerts.states");
  return <Badge tone={STATE_TONE[state]}>{t(state)}</Badge>;
}

/** Alerts are switched off for this Workspace. */
export function AlertsDisabled() {
  const t = useTranslations("alerts");
  return (
    <Callout tone="info" icon={<CircleAlert className="size-5" />} title={t("disabledTitle")} role="status">
      {t("disabledBody")}
    </Callout>
  );
}

/** A quality Alert's Phone Number (number, verified name) and its drop as rating badges. */
export function QualityDrop({ alert }: { alert: Alert }) {
  const t = useTranslations("alerts");
  const p = alert.phone_number;
  if (!p) return null;
  return (
    <span className="flex flex-wrap items-center gap-2 text-sm">
      <bdi className="font-mono">{p.display_phone_number ?? p.id}</bdi>
      {p.verified_name ? (
        <span className="text-muted-foreground">
          <bdi>{p.verified_name}</bdi>
        </span>
      ) : null}
      {alert.from_quality ? <QualityBadge rating={alert.from_quality} /> : null}
      {alert.from_quality ? <span className="text-muted-foreground">{t("qualityTo")}</span> : null}
      <QualityBadge rating={alert.to_quality} />
    </span>
  );
}

export const alertCodeOf = (e: unknown): AlertErrorCode => (e instanceof AlertApiError ? e.code : "generic");

export function AlertList() {
  const on = useFeature("alerts");
  const [refused, setRefused] = useState(false);
  // Stable, so the list does not load again when the flags arrive.
  const onDisabled = useCallback(() => setRefused(true), []);
  if (on === false || refused) return <AlertsDisabled />;
  return <List onDisabled={onDisabled} />;
}

function List({ onDisabled }: { onDisabled(): void }) {
  const t = useTranslations("alerts");
  const te = useTranslations("errors");
  const auth = useAuth();
  const locale = useLocale();
  const zone = useWorkspaceZone();
  const [state, setState] = useState<AlertState | "">("");
  const [type, setType] = useState<AlertType | "">("");
  const [alerts, setAlerts] = useState<Alert[] | null>(null);
  const [next, setNext] = useState<string | null>(null);
  const [error, setError] = useState<AlertErrorCode | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [attempt, setAttempt] = useState(0);

  const load = useCallback(
    async (cursor: string | null) => {
      try {
        const page = await authorizedAlerts(auth, (token) =>
          listAlerts(token, { state: state || undefined, type: type || undefined, cursor, locale }),
        );
        setAlerts((prev) => (cursor && prev ? [...prev, ...page.alerts] : page.alerts));
        setNext(page.next ?? null);
        setError(null);
      } catch (e) {
        const code = alertCodeOf(e);
        if (code === "feature_disabled") onDisabled();
        else setError(code);
      }
    },
    [auth, state, type, locale, onDisabled],
  );

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    setAlerts(null);
    void load(null);
  }, [auth.status, load, attempt]);

  const filters = (
    <Card className="mb-4 grid gap-4 sm:grid-cols-2">
      <Field id="alert-state" label={t("filters.state")}>
        <Select id="alert-state" value={state} onChange={(e) => setState(e.target.value as AlertState | "")}>
          <option value="">{t("filters.allStates")}</option>
          {ALERT_STATES.map((s) => (
            <option key={s} value={s}>
              {t(`states.${s}`)}
            </option>
          ))}
        </Select>
      </Field>
      <Field id="alert-type" label={t("filters.type")}>
        <Select id="alert-type" value={type} onChange={(e) => setType(e.target.value as AlertType | "")}>
          <option value="">{t("filters.allTypes")}</option>
          {ALERT_TYPES.map((k) => (
            <option key={k} value={k}>
              {t(`types.${k}`)}
            </option>
          ))}
        </Select>
      </Field>
    </Card>
  );

  let body;
  if (error)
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
  else if (!alerts) body = <Spinner label={t("loading")} />;
  else if (alerts.length === 0)
    body =
      state || type ? (
        <p className="text-sm text-muted-foreground">{t("emptyFiltered")}</p>
      ) : (
        <EmptyState title={t("emptyTitle")} body={t("emptyBody")} icon={<BellOff className="size-6" />} />
      );
  else
    body = (
      <Card className="space-y-3">
        <ul className="divide-y divide-border" aria-label={t("listLabel")}>
          {alerts.map((a) => (
            <li key={a.id} className="flex flex-wrap items-start justify-between gap-3 py-3">
              <div className="min-w-0 space-y-1">
                <p className="flex flex-wrap items-center gap-2 font-medium text-foreground">
                  <SeverityIcon severity={a.severity} />
                  <span>{a.title}</span>
                  <StateBadge state={a.state} />
                </p>
                <p className="text-sm text-muted-foreground">{a.summary}</p>
                {a.phone_number ? <QualityDrop alert={a} /> : null}
                <p className="text-xs text-muted-foreground">
                  {t("raised", { date: formatDateTime(locale, a.created_at * 1000, zone) })}
                  {a.repeats > 0 ? ` · ${t("repeats", { count: a.repeats })}` : null}
                </p>
              </div>
              <Link href={alertHref(a.id)} className="text-sm font-medium text-primary underline-offset-2 hover:underline">
                {t("open")}
                <span className="sr-only">
                  {" "}
                  {a.title}
                </span>
              </Link>
            </li>
          ))}
        </ul>
        {next ? (
          <Button
            variant="secondary"
            disabled={loadingMore}
            onClick={async () => {
              setLoadingMore(true);
              await load(next);
              setLoadingMore(false);
            }}
          >
            {t("loadMore")}
          </Button>
        ) : null}
      </Card>
    );

  return (
    <div>
      {filters}
      {body}
    </div>
  );
}
