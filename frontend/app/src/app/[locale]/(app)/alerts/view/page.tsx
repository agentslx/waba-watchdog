import { PageHeader } from "@waba/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { AlertDetail } from "@/components/alert-detail";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "alertDetail" });
  return { title: t("title") };
}

/** One Alert: `?id=<alert id>` (static export, no dynamic segment). */
export default async function AlertDetailPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("alertDetail");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <AlertDetail />
    </>
  );
}
