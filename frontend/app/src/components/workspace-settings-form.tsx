"use client";

import { APP_LOCALES, type AppLocale, LOCALE_INFO } from "@waba/i18n";
import { Button, Callout, describedBy, Field, Select } from "@waba/ui";
import { CircleAlert, CircleCheck } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type FormEvent, useMemo, useState } from "react";
import { usePathname, useRouter } from "@/i18n/navigation";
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

/** Time zone, Workspace Currency and UI language. `onboarding` completes onboarding on submit. */
export function WorkspaceSettingsForm({ variant }: { variant: "onboarding" | "settings" }) {
  const t = useTranslations("workspaceSettings");
  const te = useTranslations("errors");
  const locale = useLocale();
  const router = useRouter();
  const pathname = usePathname();
  const { profile, saveWorkspace, saveLanguage } = useProfile();
  const ws = profile.workspace;

  const [timezone, setTimezone] = useState(() =>
    variant === "onboarding" && !ws.onboarding_completed && ws.timezone === "UTC" ? browserTimeZone() : ws.timezone,
  );
  const [currency, setCurrency] = useState(ws.currency);
  const [language, setLanguage] = useState<AppLocale>(profile.user.language ?? locale);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);

  const zones = useMemo(() => timeZoneOptions(locale, [timezone, ws.timezone]), [locale, timezone, ws.timezone]);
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
        ...(variant === "onboarding" ? { onboarding_completed: true } : {}),
      });
      if (language !== profile.user.language) await saveLanguage(language);
      if (variant === "onboarding") {
        track("onboarding_completed", { locale: language });
        router.replace("/", { locale: language });
      } else if (language !== locale) {
        router.replace(pathname, { locale: language });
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

      {saved ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />}>
          {t("saved")}
        </Callout>
      ) : null}

      <div className="flex justify-end pt-1">
        <Button type="submit" disabled={saving} className="w-full sm:w-auto">
          {saving ? t("saving") : variant === "onboarding" ? t("submitOnboarding") : t("submitSettings")}
        </Button>
      </div>
    </form>
  );
}
