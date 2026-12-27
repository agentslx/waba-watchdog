"use client";

// UI language. Signed in, the choice is saved to the Profile first (the app then
// opens in it next time); when that save fails the app stays in the current
// language and says why, instead of switching and being switched back.
// `compact`: the select in the header of the sign-in and onboarding pages.
// `field`: a labelled form field (Profile page).
import { APP_LOCALES, type AppLocale, LOCALE_INFO } from "@saas-template/i18n";
import { cn, describedBy, Field, Select } from "@saas-template/ui";
import { Languages } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useState, useTransition } from "react";
import { usePathname, useRouter } from "@/i18n/navigation";
import { ApiError, type ApiErrorCode } from "@/lib/api";
import { useOptionalProfile } from "@/lib/profile";

function useLanguageChange() {
  const locale = useLocale();
  const pathname = usePathname();
  const router = useRouter();
  const profile = useOptionalProfile();
  const [pending, startTransition] = useTransition();
  const [error, setError] = useState<ApiErrorCode | null>(null);

  const change = (next: AppLocale) => {
    if (next === locale) return;
    setError(null);
    startTransition(async () => {
      if (profile && profile.profile.user.language !== next) {
        try {
          await profile.saveLanguage(next);
        } catch (e) {
          setError(e instanceof ApiError ? e.code : "generic");
          return;
        }
      }
      router.replace(pathname, { locale: next });
    });
  };
  return { locale, pending, error, change };
}

const OPTIONS = APP_LOCALES.map((l) => (
  <option key={l} value={l} lang={l}>
    {LOCALE_INFO[l].autonym}
  </option>
));

export function LanguageSwitcher({ variant = "compact", hint }: { variant?: "compact" | "field"; hint?: string }) {
  const t = useTranslations("languageSwitcher");
  const te = useTranslations("errors");
  const { locale, pending, error, change } = useLanguageChange();
  const message = error ? te(error) : undefined;

  if (variant === "field") {
    return (
      <Field id="profile-language" label={t("label")} hint={hint} error={message} hideLabel>
        <Select
          id="profile-language"
          name="language"
          value={locale}
          disabled={pending}
          onChange={(event) => change(event.target.value as AppLocale)}
          aria-invalid={error ? true : undefined}
          aria-describedby={describedBy("profile-language", hint, message)}
          className="sm:max-w-xs"
        >
          {OPTIONS}
        </Select>
      </Field>
    );
  }

  return (
    <div className="relative min-w-0">
      <label className="flex min-w-0 items-center gap-2 text-sm text-muted-foreground">
        <Languages aria-hidden="true" className="hidden size-4 shrink-0 sm:block" />
        <span className="sr-only">{t("label")}</span>
        <select
          className={cn(
            "min-h-9 w-full max-w-36 min-w-0 cursor-pointer truncate rounded-md border bg-surface px-2 text-sm text-foreground sm:max-w-none",
            error ? "border-danger" : "border-border-strong",
          )}
          value={locale}
          disabled={pending}
          onChange={(event) => change(event.target.value as AppLocale)}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? "language-error" : undefined}
        >
          {OPTIONS}
        </select>
      </label>
      {message ? (
        <p
          id="language-error"
          role="alert"
          className="absolute end-0 top-full z-30 mt-1 w-max max-w-xs rounded-md border border-danger/30 bg-danger-subtle p-2 text-xs text-danger shadow-card"
        >
          {message}
        </p>
      ) : null}
    </div>
  );
}
