import type { AppLocale, AppMessages } from "@saas-template/i18n";

// Typed translation keys: t("nav.dashboard") is checked against en.json.
declare module "next-intl" {
  interface AppConfig {
    Locale: AppLocale;
    Messages: AppMessages;
  }
}
