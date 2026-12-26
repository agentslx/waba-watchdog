import "../globals.css";

import { LOCALE_INFO } from "@waba/i18n";
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { hasLocale, NextIntlClientProvider } from "next-intl";
import { getTranslations, setRequestLocale } from "next-intl/server";
import type { ReactNode } from "react";
import { routing } from "@/i18n/routing";
import { Consent } from "@/components/consent";
import { Monitoring } from "@/components/monitoring";
import { AuthProvider } from "@/lib/auth/auth-provider";

export const dynamicParams = false;

export function generateStaticParams() {
  return routing.locales.map((locale) => ({ locale }));
}

type Props = { children: ReactNode; params: Promise<{ locale: string }> };

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { locale } = await params;
  if (!hasLocale(routing.locales, locale)) return {};
  const t = await getTranslations({ locale, namespace: "meta" });
  return { title: { default: t("title"), template: `%s | ${t("title")}` }, description: t("description") };
}

export default async function LocaleLayout({ children, params }: Props) {
  const { locale } = await params;
  if (!hasLocale(routing.locales, locale)) notFound();
  setRequestLocale(locale);

  return (
    <html lang={locale} dir={LOCALE_INFO[locale].dir}>
      <body>
        <Monitoring />
        <NextIntlClientProvider>
          <AuthProvider locale={locale}>{children}</AuthProvider>
          <Consent />
        </NextIntlClientProvider>
      </body>
    </html>
  );
}
