import { formatCurrency, formatNumber } from "@waba/i18n";
import { EmptyState, PageHeader, StatCard } from "@waba/ui";
import { Bell, FileWarning, Plug, Radar, Wallet } from "lucide-react";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "dashboard" });
  return { title: t("title") };
}

export default async function DashboardPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("dashboard");
  // Placeholder figures until the API is wired; formatted per locale.
  const zero = formatNumber(locale, 0);

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <section className="mb-6 grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <StatCard label={t("kpi.monitoredWabas")} value={zero} icon={<Radar className="size-5" />} />
        <StatCard label={t("kpi.openAlerts")} value={zero} icon={<Bell className="size-5" />} />
        <StatCard
          label={t("kpi.estimatedSpendToday")}
          value={formatCurrency(locale, 0, "USD")}
          icon={<Wallet className="size-5" />}
        />
        <StatCard label={t("kpi.templatesAtRisk")} value={zero} icon={<FileWarning className="size-5" />} />
      </section>
      <EmptyState title={t("emptyTitle")} body={t("emptyBody")} icon={<Plug className="size-6" />} />
    </>
  );
}
