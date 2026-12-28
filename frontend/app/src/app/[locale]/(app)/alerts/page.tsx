import { PageHeader } from "@waba/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { ChannelsLink } from "@/components/alert-channels";
import { AlertList } from "@/components/alert-list";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "alerts" });
  return { title: t("title") };
}

export default async function AlertsPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("alerts");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} actions={<ChannelsLink />} />
      <AlertList />
    </>
  );
}
