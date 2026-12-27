import { PageHeader } from "@saas-template/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { PlanOverview } from "@/components/plan-overview";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "plan" });
  return { title: t("title") };
}

export default async function PlanPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("plan");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <PlanOverview />
    </>
  );
}
