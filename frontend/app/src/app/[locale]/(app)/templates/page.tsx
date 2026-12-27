import { Badge, Card, EmptyState, PageHeader, type Tone } from "@waba/ui";
import { FileText, SearchCheck } from "lucide-react";
import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { Link } from "@/i18n/navigation";
import { UnlessFeatureOff } from "@/lib/features";
import type { LocalePageProps } from "@/lib/page-props";

// Category names are Meta terms and stay untranslated (see glossary).
const CATEGORIES: ReadonlyArray<{ key: "marketing" | "utility" | "authentication" | "service"; tone: Tone }> = [
  { key: "marketing", tone: "warning" },
  { key: "utility", tone: "info" },
  { key: "authentication", tone: "success" },
  { key: "service", tone: "neutral" },
];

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
      <Card className="mb-6">
        <h2 className="mb-3 text-sm font-semibold text-foreground">{t("categoriesTitle")}</h2>
        <ul className="flex flex-wrap gap-2">
          {CATEGORIES.map(({ key, tone }) => (
            <li key={key}>
              <Badge tone={tone}>{t(`categories.${key}`)}</Badge>
            </li>
          ))}
        </ul>
      </Card>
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
      <EmptyState title={t("emptyTitle")} body={t("emptyBody")} icon={<FileText className="size-6" />} />
    </>
  );
}
