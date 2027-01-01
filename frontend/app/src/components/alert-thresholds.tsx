"use client";

// Alert thresholds of the Workspace (ticket 40), a card on the settings page. One row per
// threshold the backend lists (`GET /alerts/settings`): label, description and choice
// labels come from the catalog (`alertThresholds.items.<key>`), the control from the
// threshold's kind (bool / choice / int). A threshold fixed to one value (min
// equals max, e.g. the Frequency-Cap window) renders read-only. Each row saves its own
// Workspace override (`PUT /alerts/settings/thresholds/{key}`) or clears it ("Use
// default"). A key without
// catalog strings (added by a later backend) is skipped, so a new entry needs only
// catalog strings. Only the Workspace owner may change them (`can_edit`).
import { formatNumber, formatPercent } from "@waba/i18n";
import { Badge, Button, Callout, Field, Input, Select, SettingsSection, Spinner } from "@waba/ui";
import { CircleAlert, CircleCheck, Lock, RotateCcw } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type FormEvent, useCallback, useEffect, useId, useState } from "react";
import {
  type AlertErrorCode,
  type AlertSettings,
  type AlertThreshold,
  authorizedAlerts,
  getAlertSettings,
  setAlertThreshold,
  type ThresholdValue,
} from "@/lib/alerts-api";
import { useAuth } from "@/lib/auth/context";
import { alertCodeOf } from "./alert-list";

/** Catalog lookup by a key the server decides (typed keys cannot name them). */
interface DynamicT {
  (key: string, values?: Record<string, string | number>): string;
  has(key: string): boolean;
}

function useThresholdText() {
  const t = useTranslations("alertThresholds") as unknown as DynamicT;
  const item = (key: string) => `items.${key}`;
  /** The catalog names the threshold (and every choice option). */
  const known = (th: AlertThreshold) =>
    t.has(`${item(th.key)}.label`) &&
    t.has(`${item(th.key)}.description`) &&
    (th.kind === "bool" || th.kind === "int" || th.kind === "choice") &&
    (th.kind !== "choice" || (th.options ?? []).every((o) => t.has(`${item(th.key)}.options.${o}`)));
  return { t, item, known };
}

export function AlertThresholds() {
  const t = useTranslations("alertThresholds");
  const te = useTranslations("errors");
  const auth = useAuth();
  const { known } = useThresholdText();
  const [settings, setSettings] = useState<AlertSettings | null>(null);
  const [error, setError] = useState<AlertErrorCode | null>(null);
  const [disabled, setDisabled] = useState(false);
  const [attempt, setAttempt] = useState(0);

  const load = useCallback(async () => {
    try {
      setSettings(await authorizedAlerts(auth, getAlertSettings));
      setError(null);
    } catch (e) {
      const code = alertCodeOf(e);
      if (code === "feature_disabled") setDisabled(true);
      else setError(code);
    }
  }, [auth]);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    void load();
  }, [auth.status, load, attempt]);

  const replace = (next: AlertThreshold) =>
    setSettings((s) => (s ? { ...s, thresholds: s.thresholds.map((th) => (th.key === next.key ? next : th)) } : s));

  let body;
  if (disabled)
    body = (
      <Callout tone="info" role="status" icon={<CircleAlert className="size-5" />}>
        {t("disabled")}
      </Callout>
    );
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
  else if (!settings) body = <Spinner label={t("loading")} />;
  else
    body = (
      <div className="space-y-5">
        {settings.can_edit ? null : (
          <Callout tone="info" role="status" icon={<Lock className="size-5" />}>
            {t("readOnly")}
          </Callout>
        )}
        <ul className="divide-y divide-border">
          {settings.thresholds.filter(known).map((th) => (
            <li key={th.key} className="py-5 first:pt-0 last:pb-0">
              <ThresholdRow
                threshold={th}
                canEdit={settings.can_edit}
                onChange={replace}
                onDisabled={() => setDisabled(true)}
              />
            </li>
          ))}
        </ul>
      </div>
    );

  return (
    <SettingsSection id="alert-thresholds" title={t("title")} description={t("description")}>
      {body}
    </SettingsSection>
  );
}

/** Draft of a control: the checkbox state, the chosen option or the typed number. */
type Draft = boolean | string;
const draftOf = (v: ThresholdValue): Draft => (typeof v === "boolean" ? v : String(v));

function ThresholdRow({
  threshold: th,
  canEdit,
  onChange,
  onDisabled,
}: {
  threshold: AlertThreshold;
  canEdit: boolean;
  onChange(next: AlertThreshold): void;
  onDisabled(): void;
}) {
  const { t, item } = useThresholdText();
  const te = useTranslations("errors");
  const locale = useLocale();
  const auth = useAuth();
  const id = useId();
  const [draft, setDraft] = useState<Draft>(() => draftOf(th.value));
  const [busy, setBusy] = useState<"save" | "clear" | null>(null);
  const [status, setStatus] = useState<"saved" | "cleared" | null>(null);
  const [error, setError] = useState<AlertErrorCode | null>(null);

  const label = t(`${item(th.key)}.label`);
  const description = t(`${item(th.key)}.description`);

  const show = (v: ThresholdValue): string => {
    if (typeof v === "boolean") return v ? t("on") : t("off");
    if (th.kind === "choice") return t(`${item(th.key)}.options.${String(v)}`);
    const n = Number(v);
    if (th.unit === "percent") return formatPercent(locale, n / 100);
    const number = formatNumber(locale, n);
    return th.unit === "minutes" || th.unit === "hours" ? `${number} ${t(`unitLabel.${th.unit}`)}` : number;
  };

  const valueOf = (d: Draft): ThresholdValue | null => {
    if (th.kind === "bool") return d === true;
    if (th.kind === "choice") return String(d);
    const n = Number(d);
    if (String(d).trim() === "" || !Number.isInteger(n)) return null;
    if ((th.min !== undefined && n < th.min) || (th.max !== undefined && n > th.max)) return null;
    return n;
  };

  const send = async (value: ThresholdValue | null, kind: "save" | "clear") => {
    setBusy(kind);
    setStatus(null);
    setError(null);
    try {
      const { threshold } = await authorizedAlerts(auth, (token) => setAlertThreshold(token, th.key, value));
      onChange(threshold);
      setDraft(draftOf(threshold.value));
      setStatus(kind === "save" ? "saved" : "cleared");
    } catch (e) {
      const code = alertCodeOf(e);
      if (code === "feature_disabled") onDisabled();
      else setError(code);
    } finally {
      setBusy(null);
    }
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const value = valueOf(draft);
    if (value === null) {
      setStatus(null);
      setError("threshold_invalid_value");
      return;
    }
    void send(value, "save");
  };

  const changed = draft !== draftOf(th.value);
  const hintId = `${id}-hint`;
  const readOnly = !canEdit || busy !== null;
  // A threshold whose range is a single value (the Frequency-Cap window is
  // fixed at 15 minutes) is read-only: the API accepts no other value, so
  // the control is disabled and there is nothing to save or clear.
  const fixed = th.kind === "int" && th.min !== undefined && th.min === th.max;
  const hint = !fixed && th.kind === "int" && th.min !== undefined && th.max !== undefined
    ? `${description} ${t("range", { min: show(th.min), max: show(th.max) })}`
    : description;

  let control;
  if (th.kind === "bool")
    control = (
      <div className="space-y-1.5">
        <label htmlFor={id} className="flex items-center gap-2 text-sm font-medium text-foreground">
          <input
            id={id}
            type="checkbox"
            className="size-4 cursor-pointer accent-primary disabled:cursor-not-allowed"
            checked={draft === true}
            disabled={readOnly}
            aria-describedby={hintId}
            onChange={(e) => {
              setDraft(e.target.checked);
              setStatus(null);
            }}
          />
          {label}
        </label>
        <p id={hintId} className="text-xs text-muted-foreground">
          {description}
        </p>
      </div>
    );
  else
    control = (
      <Field id={id} label={label} hint={hint}>
        {th.kind === "choice" ? (
          <Select
            id={id}
            value={String(draft)}
            disabled={readOnly}
            aria-describedby={hintId}
            onChange={(e) => {
              setDraft(e.target.value);
              setStatus(null);
            }}
          >
            {(th.options ?? []).map((o) => (
              <option key={o} value={o}>
                {t(`${item(th.key)}.options.${o}`)}
              </option>
            ))}
          </Select>
        ) : (
          <div className="flex items-center gap-2">
            <Input
              id={id}
              type="number"
              inputMode="numeric"
              step={1}
              min={th.min}
              max={th.max}
              value={String(draft)}
              disabled={readOnly || fixed}
              aria-describedby={hintId}
              className="max-w-40"
              onChange={(e) => {
                setDraft(e.target.value);
                setStatus(null);
              }}
            />
            {th.unit === "minutes" || th.unit === "hours" || th.unit === "percent" ? (
              <span className="text-sm text-muted-foreground">{t(`unitLabel.${th.unit}`)}</span>
            ) : null}
          </div>
        )}
      </Field>
    );

  const overridden = th.override !== null;
  return (
    <form onSubmit={submit} noValidate aria-label={label} className="space-y-3">
      {control}
      <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <Badge tone={overridden ? "info" : "neutral"}>
          {overridden ? t("source.workspace") : t("source.default")}
        </Badge>
        <span>{t("defaultValue", { value: show(th.default) })}</span>
      </div>
      {error ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("saveFailed")}>
          {te(error)}
        </Callout>
      ) : null}
      {status ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />}>
          {status === "saved" ? t("saved") : t("cleared")}
        </Callout>
      ) : null}
      {canEdit && !fixed ? (
        <div className="flex flex-wrap gap-2">
          <Button type="submit" disabled={busy !== null || !changed} className="w-full sm:w-auto">
            {busy === "save" ? t("saving") : t("save")}
          </Button>
          {overridden ? (
            <Button
              variant="secondary"
              disabled={busy !== null}
              className="w-full sm:w-auto"
              onClick={() => void send(null, "clear")}
            >
              <RotateCcw aria-hidden="true" className="size-4" />
              {busy === "clear" ? t("saving") : t("useDefault")}
            </Button>
          ) : null}
        </div>
      ) : null}
    </form>
  );
}
