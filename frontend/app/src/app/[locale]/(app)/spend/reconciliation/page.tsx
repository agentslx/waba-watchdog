import { PageHeader } from "@waba/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { BspReconciliation } from "@/components/bsp-reconciliation";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "bspReconciliation" });
  return { title: t("title") };
}

export default async function BspReconciliationPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("bspReconciliation");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <BspReconciliation />
    </>
  );
}
