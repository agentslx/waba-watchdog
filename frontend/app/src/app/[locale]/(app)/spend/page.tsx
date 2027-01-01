import { PageHeader } from "@waba/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { SpendDashboard } from "@/components/spend-dashboard";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "spend" });
  return { title: t("title") };
}

export default async function SpendPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("spend");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <SpendDashboard />
    </>
  );
}
