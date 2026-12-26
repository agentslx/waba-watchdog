import type { AppLocale } from "@waba/i18n";

/** Props of every page under app/[locale]. Only launch locales are generated (dynamicParams = false). */
export type LocalePageProps = { params: Promise<{ locale: AppLocale }> };
