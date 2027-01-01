"use client";

// Per-template analytics consent (ticket 38, Workspace settings): Meta's
// per-WABA opt-in is permanent once confirmed, so nothing is enabled without
// an explicit, checked confirmation that says so. Consents are stored by the
// `templates` API with who/when; the UI lists each connected WABA. Only
// owners get the Enable control: the API answers 403 to members.
import { formatDate } from "@waba/i18n";
import { Badge, Button, Callout, SettingsSection, Spinner } from "@waba/ui";
import { CircleAlert, CircleCheck, ShieldAlert } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type FormEvent, useCallback, useEffect, useState } from "react";
import { useAuth } from "@/lib/auth/context";
import { useFeature } from "@/lib/features";
import { useProfile } from "@/lib/profile";
import { type ApiErrorCode, authorized, listConnections, type MetaConnection } from "@/lib/api";
import {
  type AnalyticsConsent,
  authorizedTemplates,
  giveAnalyticsConsent,
  listAnalyticsConsents,
  TemplateApiError,
  type TemplateErrorCode,
} from "@/lib/templates-api";

const codeOf = (e: unknown): TemplateErrorCode =>
  e instanceof TemplateApiError
    ? e.code
    : e && typeof e === "object" && "code" in e
      ? ((e as { code: TemplateErrorCode }).code ?? "generic")
      : "generic";

interface WabaRow {
  connectionId: string;
  wabaId: string;
  name: string;
}

export function TemplateAnalyticsConsent() {
  const t = useTranslations("templateAnalytics");
  const te = useTranslations("errors");
  const auth = useAuth();
  const { profile } = useProfile();
  const featureOn = useFeature("template_monitoring");
  // The API refuses members (403): the permanent opt-in stays owner-only.
  const canEnable = profile.member.role === "owner";
  const [connections, setConnections] = useState<MetaConnection[] | null>(null);
  const [consents, setConsents] = useState<AnalyticsConsent[] | null>(null);
  const [error, setError] = useState<TemplateErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);

  const load = useCallback(async () => {
    if (auth.status !== "signedIn") return;
    try {
      const [nextConnections, nextConsents] = await Promise.all([
        authorized(auth, listConnections),
        authorizedTemplates(auth, listAnalyticsConsents),
      ]);
      setConnections(nextConnections);
      setConsents(nextConsents.consents);
      setError(null);
    } catch (e) {
      setError(codeOf(e));
    }
  }, [auth]);

  useEffect(() => {
    void load();
  }, [load, attempt]);

  const onConsented = (consent: AnalyticsConsent) =>
    setConsents((list) => [...(list ?? []).filter((c) => c.waba_id !== consent.waba_id), consent]);

  if (featureOn === false) return null;

  let body;
  if (error && error !== "feature_disabled") {
    body = (
      <div className="space-y-3">
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("loadFailed")}>
          {te(error as ApiErrorCode)}
        </Callout>
        <Button variant="secondary" onClick={() => setAttempt((n) => n + 1)}>
          {t("retry")}
        </Button>
      </div>
    );
  } else if (!connections || !consents) {
    body = <Spinner label={t("loading")} />;
  } else {
    const rows: WabaRow[] = connections.flatMap((c) =>
      c.wabas.map((w) => ({ connectionId: c.id, wabaId: w.id, name: w.name ?? w.id })),
    );
    body =
      rows.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t("noWabas")}</p>
      ) : (
        <ul className="space-y-4">
          {rows.map((row) => {
            const consent = consents.find((c) => c.waba_id === row.wabaId);
            return (
              <li key={`${row.connectionId}:${row.wabaId}`}>
                <ConsentRow
                  row={row}
                  consent={consent}
                  canEnable={canEnable}
                  onConsented={onConsented}
                />
              </li>
            );
          })}
        </ul>
      );
  }

  return (
    <SettingsSection
      id="template-analytics"
      title={t("sectionTitle")}
      description={t("sectionDescription")}
    >
      {body}
    </SettingsSection>
  );
}

function ConsentRow({
  row,
  consent,
  canEnable,
  onConsented,
}: {
  row: WabaRow;
  consent: AnalyticsConsent | undefined;
  /** Owners only: the API answers 403 to members. */
  canEnable: boolean;
  onConsented(consent: AnalyticsConsent): void;
}) {
  const t = useTranslations("templateAnalytics");
  const te = useTranslations("errors");
  const locale = useLocale();
  const auth = useAuth();
  const [confirming, setConfirming] = useState(false);
  const [agree, setAgree] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<TemplateErrorCode | null>(null);
  const [notice, setNotice] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!agree) return;
    setBusy(true);
    setError(null);
    try {
      const saved = await authorizedTemplates(auth, (token) =>
        giveAnalyticsConsent(token, row.connectionId, row.wabaId),
      );
      onConsented(saved.consent);
      setConfirming(false);
      setNotice(true);
    } catch (e) {
      setError(codeOf(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-3 rounded-md border border-border p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="space-y-0.5">
          <p className="font-medium text-foreground">
            <bdi>{row.name}</bdi>
          </p>
          <p className="text-xs text-muted-foreground">
            <bdi>{t("waba", { id: row.wabaId })}</bdi>
          </p>
        </div>
        {consent ? <Badge tone="success">{t("enabledShort")}</Badge> : null}
      </div>

      {consent ? (
        <p className="text-sm text-muted-foreground">
          {t("enabledBy", {
            date: formatDate(locale, consent.consented_at * 1000, "UTC"),
            email: consent.consented_by_email,
          })}
        </p>
      ) : notice ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />}>
          {t("enabled")}
        </Callout>
      ) : confirming ? (
        <form onSubmit={submit} className="space-y-3">
          <Callout tone="warning" icon={<ShieldAlert className="size-5" />} title={t("consentTitle")}>
            <p>{t("consentBody")}</p>
          </Callout>
          <p className="text-sm font-medium text-foreground">{t("consentPermanent")}</p>
          <label className="flex items-start gap-2 text-sm text-foreground">
            <input
              type="checkbox"
              className="mt-0.5 size-4"
              checked={agree}
              onChange={(e) => setAgree(e.target.checked)}
            />
            <span>{t("consentCheckbox")}</span>
          </label>
          {error ? (
            <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
              {te(error as ApiErrorCode)}
            </Callout>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Button type="submit" disabled={!agree || busy}>
              {busy ? t("enabling") : t("confirm")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              disabled={busy}
              onClick={() => {
                setConfirming(false);
                setAgree(false);
                setError(null);
              }}
            >
              {t("cancel")}
            </Button>
          </div>
        </form>
      ) : canEnable ? (
        <Button variant="secondary" onClick={() => setConfirming(true)}>
          {t("enable")}
        </Button>
      ) : null}
    </div>
  );
}
