// Portal language (saved on this device). `compact`: the select in the header
// of the sign-in and access screens. `field`: a labelled field (Profile page).
import { ADMIN_LOCALES, type AdminLocale, LOCALE_INFO } from "@saas-template/i18n";
import { Field, Select } from "@saas-template/ui";
import { Languages } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useLocale } from "@/lib/locale";

const OPTIONS = ADMIN_LOCALES.map((l) => (
  <option key={l} value={l} lang={l}>
    {LOCALE_INFO[l].autonym}
  </option>
));

export function LanguageSwitcher({ variant = "compact" }: { variant?: "compact" | "field" }) {
  const { t } = useTranslation();
  const { locale, setLocale } = useLocale();

  if (variant === "field") {
    return (
      <Field id="profile-language" label={t("languageSwitcher.label")} hideLabel>
        <Select
          id="profile-language"
          name="language"
          value={locale}
          onChange={(event) => setLocale(event.target.value as AdminLocale)}
          className="sm:max-w-xs"
        >
          {OPTIONS}
        </Select>
      </Field>
    );
  }

  return (
    <label className="flex min-w-0 items-center gap-2 text-sm text-muted-foreground">
      <Languages aria-hidden="true" className="hidden size-4 shrink-0 sm:block" />
      <span className="sr-only">{t("languageSwitcher.label")}</span>
      <select
        className="min-h-9 cursor-pointer rounded-md border border-border-strong bg-surface px-2 text-sm text-foreground"
        value={locale}
        onChange={(event) => setLocale(event.target.value as AdminLocale)}
      >
        {OPTIONS}
      </select>
    </label>
  );
}
