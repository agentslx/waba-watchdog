import { Card, PageHeader } from "@waba/ui";
import { SearchCheck } from "lucide-react";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { TemplateMonitor } from "@/components/template-monitor";
import { Link } from "@/i18n/navigation";
import { UnlessFeatureOff } from "@/lib/features";
import type { LocalePageProps } from "@/lib/page-props";

export async function generateMetadata({ params }: LocalePageProps): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "templates" });
  return { title: t("title") };
}

export default async function TemplatesPage({ params }: LocalePageProps) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("templates");

  return (
    <>
      <PageHeader title={t("title")} description={t("description")} />
      <UnlessFeatureOff name="lint_rules">
        <Card className="mb-6 flex flex-wrap items-center justify-between gap-4">
          <div className="min-w-0 space-y-1">
            <h2 className="text-sm font-semibold text-foreground">{t("lintTitle")}</h2>
            <p className="text-sm text-muted-foreground">{t("lintBody")}</p>
          </div>
          <Link
            href="/templates/lint"
            className="inline-flex min-h-10 items-center justify-center gap-2 rounded-md bg-primary px-4 text-sm font-medium text-on-primary hover:bg-primary-hover"
          >
            <SearchCheck aria-hidden="true" className="size-4" />
            {t("lintLink")}
          </Link>
        </Card>
      </UnlessFeatureOff>
      <TemplateMonitor />
    </>
  );
}
