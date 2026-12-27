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
import { browserTimeZone, canonicalTimeZone, currencyOptions, timeZoneOptions } from "@/lib/settings-options";

type FieldName = "timezone" | "currency" | "language";
const FIELD_OF: Partial<Record<ApiErrorCode, FieldName>> = {
  invalid_timezone: "timezone",
  invalid_currency: "currency",
  invalid_language: "language",
};

/**
 * Time zone and Workspace Currency; at onboarding also the UI language (later it
 * is on the Profile page). `onboarding` completes onboarding on submit.
 * At onboarding the time zone starts at the browser's (when it is a known zone,
 * else UTC) and the language at the UI locale; both stay changeable. In settings
 * the fields start at the saved values. `initialCurrency` (a connected WABA's Meta
 * currency) preselects the Workspace Currency at onboarding.
 */
export function WorkspaceSettingsForm({
  variant,
  initialCurrency,
}: {
  variant: "onboarding" | "settings";
  /** Onboarding: the first connected WABA's Meta currency, preselected. */
  initialCurrency?: string;
}) {
  const t = useTranslations("workspaceSettings");
  const te = useTranslations("errors");
  const locale = useLocale();
  const router = useRouter();
  const { profile, saveWorkspace, saveLanguage } = useProfile();
  const ws = profile.workspace;

  const onboarding = variant === "onboarding";
  const [timezone, setTimezone] = useState(() => (onboarding ? browserTimeZone() : canonicalTimeZone(ws.timezone)));
  const [currency, setCurrency] = useState(initialCurrency ?? ws.currency);
  const [language, setLanguage] = useState<AppLocale>(profile.user.language ?? locale);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);

  const zones = useMemo(() => timeZoneOptions(locale, [timezone, ws.timezone]), [locale, timezone, ws.timezone]);
  const currencies = useMemo(
    () => currencyOptions(locale, initialCurrency ? [ws.currency, initialCurrency] : [ws.currency]),
    [locale, ws.currency, initialCurrency],
  );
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
    currency: initialCurrency && currency === initialCurrency ? t("currencyFromWaba") : t("currencyHint"),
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
