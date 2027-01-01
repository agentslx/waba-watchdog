import { Card, EmptyState, PageHeader } from "@waba/ui";
import { Settings } from "lucide-react";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { AlertThresholds } from "@/components/alert-thresholds";
import { BudgetSettings } from "@/components/budget-settings";
import { MetaConnections } from "@/components/meta-connections";
import { TemplateAnalyticsConsent } from "@/components/template-analytics-consent";
import { WorkspaceSettingsForm } from "@/components/workspace-settings-form";
import { UnlessFeatureOff } from "@/lib/features";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "settings" });
  return { title: t("title") };
}

export default async function SettingsPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("settings");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <Card className="mb-6 max-w-2xl p-6">
        <h2 className="text-base font-semibold text-foreground">{t("workspaceTitle")}</h2>
        <p className="mt-1 mb-5 text-sm text-muted-foreground">{t("workspaceDescription")}</p>
        <WorkspaceSettingsForm variant="settings" />
      </Card>
      <UnlessFeatureOff name="waba_connections">
        <div className="mb-6 max-w-2xl">
          <MetaConnections />
        </div>
      </UnlessFeatureOff>
      <UnlessFeatureOff name="budgets">
        <div className="mb-6 max-w-2xl">
          <BudgetSettings />
        </div>
      </UnlessFeatureOff>
      <UnlessFeatureOff name="template_monitoring">
        <div className="mb-6 max-w-2xl">
          <TemplateAnalyticsConsent />
        </div>
      </UnlessFeatureOff>
      <UnlessFeatureOff name="alerts">
        <div className="mb-6 max-w-2xl">
          <AlertThresholds />
        </div>
      </UnlessFeatureOff>
      <EmptyState title={t("emptyTitle")} body={t("emptyBody")} icon={<Settings className="size-6" />} />
    </>
  );
}
