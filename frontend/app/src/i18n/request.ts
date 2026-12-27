import { APP_MESSAGES } from "@saas-template/i18n";
import { hasLocale } from "next-intl";
import { getRequestConfig } from "next-intl/server";
import { routing } from "./routing";

export default getRequestConfig(async ({ requestLocale }) => {
  const requested = await requestLocale;
  const locale = hasLocale(routing.locales, requested) ? requested : routing.defaultLocale;
  return {
    locale,
    messages: APP_MESSAGES[locale],
    // Replaced by the Workspace time zone once settings exist.
    timeZone: "UTC",
  };
});
