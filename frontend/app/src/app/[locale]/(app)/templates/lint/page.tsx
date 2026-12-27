import { PageHeader } from "@waba/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { LintWorkbench } from "@/components/lint-workbench";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "lint" });
  return { title: t("title") };
}

export default async function LintPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("lint");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <LintWorkbench />
    </>
  );
}
