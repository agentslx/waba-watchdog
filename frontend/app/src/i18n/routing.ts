import { APP_LOCALES, DEFAULT_LOCALE } from "@saas-template/i18n";
import { defineRouting } from "next-intl/routing";

export const routing = defineRouting({
  locales: APP_LOCALES,
  defaultLocale: DEFAULT_LOCALE,
  // Static export has no middleware, so every URL carries its locale.
  localePrefix: "always",
});
