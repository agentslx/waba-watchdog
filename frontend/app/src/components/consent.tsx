"use client";

// Cookie consent banner + page views for the app. The Cookie Policy lives on the
// landing site (NEXT_PUBLIC_SITE_URL, Pages subdomain until a domain is bought).
import { ConsentBanner, type ConsentLabels } from "@saas-template/analytics/react";
import { CONSENT_SETTINGS_ATTRIBUTE } from "@saas-template/analytics";
import { DEFAULT_LOCALE } from "@saas-template/i18n";
import { usePathname } from "next/navigation";
import { useLocale, useTranslations } from "next-intl";
import { useEffect } from "react";
import { analytics } from "@/lib/analytics";

const SITE_URL = (process.env.NEXT_PUBLIC_SITE_URL || "https://saas-template.pages.dev").replace(/\/+$/, "");

export const cookiePolicyUrl = (locale: string) =>
  `${SITE_URL}${locale === DEFAULT_LOCALE ? "" : `/${locale}`}/cookies/`;

const LABEL_KEYS = [
  "bannerTitle",
  "bannerBody",
  "cookiePolicy",
  "acceptAll",
  "rejectAll",
  "customize",
  "dialogTitle",
  "dialogBody",
  "necessaryTitle",
  "necessaryBody",
  "alwaysOn",
  "functionalTitle",
  "functionalBody",
  "analyticsTitle",
  "analyticsBody",
  "save",
  "close",
] as const satisfies readonly (keyof ConsentLabels)[];

export function Consent() {
  const t = useTranslations("consent");
  const locale = useLocale();
  const pathname = usePathname();
  const labels = Object.fromEntries(LABEL_KEYS.map((k) => [k, t(k)])) as Record<(typeof LABEL_KEYS)[number], string>;

  useEffect(() => {
    analytics().page(pathname);
  }, [pathname]);

  return <ConsentBanner labels={labels} cookiePolicyHref={cookiePolicyUrl(locale)} />;
}

/** Footer link that reopens the cookie preferences. */
export function CookieSettingsButton() {
  const t = useTranslations("consent");
  return (
    <button
      type="button"
      {...{ [CONSENT_SETTINGS_ATTRIBUTE]: "" }}
      className="cursor-pointer underline-offset-2 hover:text-foreground hover:underline"
    >
      {t("settings")}
    </button>
  );
}
