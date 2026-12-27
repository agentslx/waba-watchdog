"use client";

import { APP_LOCALES, type AppLocale, LOCALE_INFO } from "@waba/i18n";
import { Languages } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useTransition } from "react";
import { usePathname, useRouter } from "@/i18n/navigation";
import { useOptionalProfile } from "@/lib/profile";

export function LanguageSwitcher() {
  const t = useTranslations("languageSwitcher");
  const locale = useLocale();
  const pathname = usePathname();
  const router = useRouter();
  const [pending, startTransition] = useTransition();
  const profile = useOptionalProfile();

  return (
    <label className="flex min-w-0 items-center gap-2 text-sm text-muted-foreground">
      <Languages aria-hidden="true" className="hidden size-4 shrink-0 sm:block" />
      <span className="sr-only">{t("label")}</span>
      <select
        className="min-h-9 w-full max-w-36 min-w-0 cursor-pointer truncate rounded-md sm:max-w-none border border-border-strong bg-surface px-2 text-sm text-foreground"
        value={locale}
        disabled={pending}
        onChange={(event) => {
          const next = event.target.value as AppLocale;
          startTransition(async () => {
            // Signed in: the choice is saved first, so the app opens in it next time.
            if (profile) await profile.saveLanguage(next).catch(() => undefined);
            router.replace(pathname, { locale: next });
          });
        }}
      >
        {APP_LOCALES.map((l) => (
          <option key={l} value={l} lang={l}>
            {LOCALE_INFO[l].autonym}
          </option>
        ))}
      </select>
    </label>
  );
}
