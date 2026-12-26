import type { AppLocale, AppMessages } from "@waba/i18n";

// Typed translation keys: t("nav.alerts") is checked against en.json.
declare module "next-intl" {
  interface AppConfig {
    Locale: AppLocale;
    Messages: AppMessages;
  }
}
