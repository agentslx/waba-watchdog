import { PageHeader } from "@waba/ui";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { AppealPackView } from "@/components/appeal-pack";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "appealPack" });
  return { title: t("title") };
}

/** Appeal Pack of one Reclassification: `?id=<template id>&revision=<n>` (static export). */
export default async function AppealPackPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("appealPack");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <AppealPackView />
    </>
  );
}
