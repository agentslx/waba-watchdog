"use client";

import { APP_LOCALES, type AppLocale, LOCALE_INFO } from "@waba/i18n";
import { Button, Callout, describedBy, Field, Select } from "@waba/ui";
import { CircleAlert, CircleCheck } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type FormEvent, useMemo, useState } from "react";
import { useRouter } from "@/i18n/navigation";
import { useProfile } from "@/lib/profile";
import { track } from "@/lib/analytics";
import { ApiError, type ApiErrorCode } from "@/lib/api";
import { browserTimeZone, currencyOptions, timeZoneOptions } from "@/lib/settings-options";

type FieldName = "timezone" | "currency" | "language";
const FIELD_OF: Partial<Record<ApiErrorCode, FieldName>> = {
  invalid_timezone: "timezone",
  invalid_currency: "currency",
  invalid_language: "language",
};

/**
 * Time zone and Workspace Currency; at onboarding also the UI language (later it
 * is on the Profile page). `onboarding` completes onboarding on submit.
 * The time zone starts at the Workspace's (UTC for a new one, spec story 15);
 * a one-click button offers the browser's zone when it differs.
 */
export function WorkspaceSettingsForm({ variant }: { variant: "onboarding" | "settings" }) {
  const t = useTranslations("workspaceSettings");
  const te = useTranslations("errors");
  const locale = useLocale();
  const router = useRouter();
  const { profile, saveWorkspace, saveLanguage } = useProfile();
  const ws = profile.workspace;

  const [timezone, setTimezone] = useState(ws.timezone);
  const [browserZone] = useState(() => browserTimeZone());
  const onboarding = variant === "onboarding";
  const [currency, setCurrency] = useState(ws.currency);
  const [language, setLanguage] = useState<AppLocale>(profile.user.language ?? locale);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);

  const zones = useMemo(() => timeZoneOptions(locale, [timezone, ws.timezone, browserZone]), [locale, timezone, ws.timezone, browserZone]);
  const currencies = useMemo(() => currencyOptions(locale, [ws.currency]), [locale, ws.currency]);
  const errorField = error ? FIELD_OF[error] : undefined;
  const fieldError = (name: FieldName) => (errorField === name ? te(error!) : undefined);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setSaving(true);
    setSaved(false);
    setError(null);
    try {
      await saveWorkspace({
        timezone,
        // Send the currency only when chosen, so the default can follow the first WABA.
        ...(currency !== ws.currency ? { currency } : {}),
        ...(onboarding ? { onboarding_completed: true } : {}),
      });
      if (onboarding && language !== profile.user.language) await saveLanguage(language);
      if (onboarding) {
        track("onboarding_completed", { locale: language });
        router.replace("/", { locale: language });
      } else {
        setSaved(true);
        setSaving(false);
      }
    } catch (e) {
      setError(e instanceof ApiError ? e.code : "generic");
      setSaving(false);
    }
  }

  const hints = {
    timezone: t("timezoneHint"),
    currency: t("currencyHint"),
    language: t("languageHint"),
  };

  return (
    <form onSubmit={submit} noValidate className="space-y-5">
      {error && !errorField ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
          {te(error)}
        </Callout>
      ) : null}

      <Field id="timezone" label={t("timezoneLabel")} hint={hints.timezone} error={fieldError("timezone")}>
        <Select
          id="timezone"
          name="timezone"
          value={timezone}
          onChange={(e) => setTimezone(e.target.value)}
          aria-invalid={errorField === "timezone" || undefined}
          aria-describedby={describedBy("timezone", hints.timezone, fieldError("timezone"))}
        >
          {zones.map((z) => (
            <option key={z.value} value={z.value}>
              {z.label}
            </option>
          ))}
        </Select>
      </Field>
      {browserZone && browserZone !== timezone ? (
        <div className="-mt-3">
          <Button variant="ghost" className="min-h-9 px-2 text-primary" onClick={() => setTimezone(browserZone)}>
            {t("useBrowserZone", { zone: zones.find((z) => z.value === browserZone)?.label ?? browserZone })}
          </Button>
        </div>
      ) : null}

      <Field id="currency" label={t("currencyLabel")} hint={hints.currency} error={fieldError("currency")}>
        <Select
          id="currency"
          name="currency"
          value={currency}
          onChange={(e) => setCurrency(e.target.value)}
          aria-invalid={errorField === "currency" || undefined}
          aria-describedby={describedBy("currency", hints.currency, fieldError("currency"))}
        >
          {currencies.map((c) => (
            <option key={c.value} value={c.value}>
              {c.label}
            </option>
          ))}
        </Select>
      </Field>

      {onboarding ? (
        <Field id="language" label={t("languageLabel")} hint={hints.language} error={fieldError("language")}>
          <Select
            id="language"
            name="language"
            value={language}
            onChange={(e) => setLanguage(e.target.value as AppLocale)}
            aria-invalid={errorField === "language" || undefined}
            aria-describedby={describedBy("language", hints.language, fieldError("language"))}
          >
            {APP_LOCALES.map((l) => (
              <option key={l} value={l} lang={l}>
                {LOCALE_INFO[l].autonym}
              </option>
            ))}
          </Select>
        </Field>
      ) : null}

      {saved ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />}>
          {t("saved")}
        </Callout>
      ) : null}

      <div className="flex justify-end pt-1">
        <Button type="submit" disabled={saving} className="w-full sm:w-auto">
          {saving ? t("saving") : onboarding ? t("submitOnboarding") : t("submitSettings")}
        </Button>
      </div>
    </form>
  );
}
