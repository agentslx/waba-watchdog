import { ADMIN_LOCALES, type AdminLocale, LOCALE_INFO } from "@waba/i18n";
import { Languages } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useLocale } from "@/lib/locale";

export function LanguageSwitcher() {
  const { t } = useTranslation();
  const { locale, setLocale } = useLocale();
  return (
    <label className="flex min-w-0 items-center gap-2 text-sm text-muted-foreground">
      <Languages aria-hidden="true" className="hidden size-4 shrink-0 sm:block" />
      <span className="sr-only">{t("languageSwitcher.label")}</span>
      <select
        className="min-h-9 cursor-pointer rounded-md border border-border-strong bg-surface px-2 text-sm text-foreground"
        value={locale}
        onChange={(event) => setLocale(event.target.value as AdminLocale)}
      >
        {ADMIN_LOCALES.map((l) => (
          <option key={l} value={l} lang={l}>
            {LOCALE_INFO[l].autonym}
          </option>
        ))}
      </select>
    </label>
  );
}
