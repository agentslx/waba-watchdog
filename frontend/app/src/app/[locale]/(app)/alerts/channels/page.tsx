import { PageHeader } from "@waba/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { AlertChannels } from "@/components/alert-channels";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "alertChannels" });
  return { title: t("title") };
}

/** Alert Channels (ticket 25): where Alerts go, routing per Alert type, language. */
export default async function AlertChannelsPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("alertChannels");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <AlertChannels />
    </>
  );
}
