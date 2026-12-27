import { PageHeader } from "@waba/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { TemplateDetail } from "@/components/template-detail";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "templateDetail" });
  return { title: t("title") };
}

/** One Template: `?id=<template id>` (static export, no dynamic segment). */
export default async function TemplateDetailPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("templateDetail");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <TemplateDetail />
    </>
  );
}
