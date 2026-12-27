import { Card } from "@saas-template/ui";
import { ShieldCheck } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { LanguageSwitcher } from "./language-switcher";

/** Full-page centered card for sign-in and access screens. */
export function CenteredCard({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-dvh flex-col">
      <header className="flex h-header items-center justify-between gap-3 border-b border-border bg-surface px-4">
        <span className="flex items-center gap-2 font-semibold text-foreground">
          <ShieldCheck aria-hidden="true" className="size-6 shrink-0 text-primary" />
          <span>{t("common.appName")}</span>
          <AdminBadge />
        </span>
        <LanguageSwitcher />
      </header>
      <main className="flex flex-1 items-start justify-center px-4 py-12">
        <Card className="w-full max-w-md p-6">{children}</Card>
      </main>
    </div>
  );
}

export function AdminBadge() {
  const { t } = useTranslation();
  return (
    <span className="rounded-sm bg-nav-active px-1.5 py-0.5 text-xs font-medium tracking-wide text-nav-active-foreground uppercase">
      {t("common.adminBadge")}
    </span>
  );
}
