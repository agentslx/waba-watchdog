import { PageHeader } from "@waba/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { ActionWebhookGuide } from "@/components/action-webhook-guide";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "actionWebhookGuide" });
  return { title: t("title") };
}

/** Action Webhook guide (ticket 26): payload schema, signature check, n8n and Make recipes. */
export default async function ActionWebhookGuidePage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("actionWebhookGuide");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <ActionWebhookGuide />
    </>
  );
}
