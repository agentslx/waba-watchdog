// Launch locales of the customer app. `en` is the source catalog.
// Adding a locale: append it here, add messages/app/<locale>.json, run `pnpm i18n:check`.
export const APP_LOCALES = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"] as const;
export type AppLocale = (typeof APP_LOCALES)[number];
export const DEFAULT_LOCALE: AppLocale = "en";

export type TextDirection = "ltr" | "rtl";

export interface LocaleInfo {
  /** Name of the language in that language. Data, not a translatable string. */
  autonym: string;
  dir: TextDirection;
}

export const LOCALE_INFO: Record<AppLocale, LocaleInfo> = {
  en: { autonym: "English", dir: "ltr" },
  "es-419": { autonym: "Español (Latinoamérica)", dir: "ltr" },
  "pt-BR": { autonym: "Português (Brasil)", dir: "ltr" },
  id: { autonym: "Bahasa Indonesia", dir: "ltr" },
  "zh-CN": { autonym: "简体中文", dir: "ltr" },
  vi: { autonym: "Tiếng Việt", dir: "ltr" },
};

export function isAppLocale(value: string): value is AppLocale {
  return (APP_LOCALES as readonly string[]).includes(value);
}

const language = (tag: string) => tag.split("-")[0]!.toLowerCase();

/** Best launch locale for a list of BCP 47 tags in preference order (e.g. navigator.languages). */
export function matchLocale(preferred: readonly string[]): AppLocale {
  for (const tag of preferred) {
    const exact = APP_LOCALES.find((l) => l.toLowerCase() === tag.toLowerCase());
    if (exact) return exact;
    const sameLanguage = APP_LOCALES.find((l) => language(l) === language(tag));
    if (sameLanguage) return sameLanguage;
  }
  return DEFAULT_LOCALE;
}
