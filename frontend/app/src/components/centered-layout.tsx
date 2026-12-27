"use client";

import { Card } from "@saas-template/ui";
import { ShieldCheck } from "lucide-react";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { CookieSettingsButton } from "./consent";
import { LanguageSwitcher } from "./language-switcher";

/** Full-page frame for sign-in, sign-up, onboarding and blocking states. */
export function CenteredLayout({
  title,
  description,
  children,
  wide = false,
}: {
  title?: string;
  description?: string;
  children: ReactNode;
  wide?: boolean;
}) {
  const t = useTranslations("common");
  return (
    <div className="flex min-h-dvh flex-col bg-background">
      <header className="flex h-header items-center justify-between gap-3 border-b border-border bg-surface px-4 lg:px-8">
        <span className="flex items-center gap-2 font-semibold whitespace-nowrap text-foreground">
          <ShieldCheck aria-hidden="true" className="size-6 shrink-0 text-primary" />
          {t("appName")}
        </span>
        <LanguageSwitcher />
      </header>
      <main id="main" className="flex flex-1 items-start justify-center px-4 py-10 sm:items-center">
        <Card className={wide ? "w-full max-w-xl p-6 sm:p-8" : "w-full max-w-md p-6 sm:p-8"}>
          {title ? (
            <div className="mb-6">
              <h1 className="text-xl font-semibold tracking-tight text-balance text-foreground">{title}</h1>
              {description ? <p className="mt-1 text-sm text-muted-foreground">{description}</p> : null}
            </div>
          ) : null}
          {children}
        </Card>
      </main>
      <footer className="flex flex-wrap justify-center gap-x-4 gap-y-1 px-4 pb-6 text-center text-xs text-muted-foreground">
        <p>{t("advisoryNote")}</p>
        <CookieSettingsButton />
      </footer>
    </div>
  );
}
