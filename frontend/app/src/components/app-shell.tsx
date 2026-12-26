"use client";

import { cn } from "@waba/ui";
import { Bell, CreditCard, FileText, LayoutDashboard, LogOut, Menu, Settings, ShieldCheck, X } from "lucide-react";
import { useTranslations } from "next-intl";
import { type ReactNode, useState } from "react";
import { Link, usePathname, useRouter } from "@/i18n/navigation";
import { useOptionalAccount } from "@/lib/account";
import { useAuth } from "@/lib/auth/context";
import { CookieSettingsButton } from "./consent";
import { LanguageSwitcher } from "./language-switcher";
import { PastDueBanner, PlanBadge, TrialBanner } from "./plan-status";
import { RtlToggle } from "./rtl-toggle";

const NAV_ITEMS = [
  { href: "/", key: "dashboard", icon: LayoutDashboard },
  { href: "/alerts", key: "alerts", icon: Bell },
  { href: "/templates", key: "templates", icon: FileText },
  { href: "/plan", key: "plan", icon: CreditCard },
  { href: "/settings", key: "settings", icon: Settings },
] as const;

const isActive = (pathname: string, href: string) =>
  href === "/" ? pathname === "/" : pathname === href || pathname.startsWith(`${href}/`);

/** `compact`: on the narrowest screens only the mark is shown (name stays for screen readers). */
function Brand({ compact = false }: { compact?: boolean }) {
  const t = useTranslations("common");
  return (
    <span className="flex items-center gap-2 font-semibold whitespace-nowrap">
      <ShieldCheck aria-hidden="true" className="size-6 shrink-0" />
      <span className={compact ? "sr-only sm:not-sr-only" : undefined}>{t("appName")}</span>
    </span>
  );
}

function UserMenu() {
  const t = useTranslations("auth");
  const auth = useAuth();
  const router = useRouter();
  const account = useOptionalAccount();
  if (auth.status !== "signedIn") return null;
  return (
    <div className="flex min-w-0 items-center gap-2">
      {account ? (
        <span className="hidden max-w-48 truncate text-sm text-muted-foreground md:inline">
          <bdi>{account.account.user.email}</bdi>
        </span>
      ) : null}
      <button
        type="button"
        className="inline-flex min-h-9 cursor-pointer items-center gap-2 rounded-md px-2 text-sm text-foreground hover:bg-surface-muted"
        onClick={async () => {
          await auth.signOut();
          router.replace("/sign-in");
        }}
      >
        <LogOut aria-hidden="true" className="size-4 shrink-0 rtl:-scale-x-100" />
        <span className="sr-only sm:not-sr-only">{t("signOut")}</span>
      </button>
    </div>
  );
}

export function AppShell({ children }: { children: ReactNode }) {
  const t = useTranslations();
  const pathname = usePathname();
  const [navOpen, setNavOpen] = useState(false);

  return (
    <div className="min-h-dvh lg:ps-sidebar">
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:fixed focus:start-2 focus:top-2 focus:z-50 focus:rounded-md focus:bg-surface focus:px-4 focus:py-2"
      >
        {t("common.skipToContent")}
      </a>

      {navOpen ? (
        <div aria-hidden="true" className="fixed inset-0 z-30 bg-foreground/40 lg:hidden" onClick={() => setNavOpen(false)} />
      ) : null}

      <aside
        id="app-nav"
        className={cn(
          "fixed inset-y-0 start-0 z-40 w-sidebar flex-col bg-nav text-nav-foreground",
          navOpen ? "flex" : "hidden lg:flex",
        )}
      >
        <div className="flex h-header items-center justify-between gap-2 px-4 text-nav-active-foreground">
          <Brand />
          <button
            type="button"
            className="cursor-pointer rounded-md p-2 hover:bg-nav-hover lg:hidden"
            aria-label={t("common.closeNavigation")}
            onClick={() => setNavOpen(false)}
          >
            <X aria-hidden="true" className="size-5" />
          </button>
        </div>
        <nav aria-label={t("nav.label")} className="flex-1 overflow-y-auto px-3 py-4">
          <ul className="space-y-1">
            {NAV_ITEMS.map(({ href, key, icon: Icon }) => {
              const active = isActive(pathname, href);
              return (
                <li key={key}>
                  <Link
                    href={href}
                    aria-current={active ? "page" : undefined}
                    onClick={() => setNavOpen(false)}
                    className={cn(
                      "flex min-h-10 items-center gap-3 rounded-md px-3 text-sm font-medium transition-colors",
                      active ? "bg-nav-active text-nav-active-foreground" : "hover:bg-nav-hover hover:text-nav-active-foreground",
                    )}
                  >
                    <Icon aria-hidden="true" className="size-5 shrink-0" />
                    <span className="min-w-0">{t(`nav.${key}`)}</span>
                  </Link>
                </li>
              );
            })}
          </ul>
        </nav>
      </aside>

      <header className="sticky top-0 z-20 flex h-header items-center gap-3 border-b border-border bg-surface px-4 lg:px-8">
        <button
          type="button"
          className="cursor-pointer rounded-md p-2 text-foreground hover:bg-surface-muted lg:hidden"
          aria-label={t("common.openNavigation")}
          aria-expanded={navOpen}
          aria-controls="app-nav"
          onClick={() => setNavOpen(true)}
        >
          <Menu aria-hidden="true" className="size-5" />
        </button>
        <span className="text-foreground lg:hidden">
          <Brand compact />
        </span>
        <div className="ms-auto flex min-w-0 items-center gap-3">
          {process.env.NODE_ENV === "development" ? <RtlToggle /> : null}
          <PlanBadge />
          <LanguageSwitcher />
          <UserMenu />
        </div>
      </header>

      <TrialBanner />
      <PastDueBanner />

      <main id="main" className="mx-auto max-w-content px-4 py-6 lg:px-8">
        {children}
      </main>

      <footer className="mx-auto flex max-w-content flex-wrap gap-x-4 gap-y-1 px-4 pb-6 text-xs text-muted-foreground lg:px-8">
        <p>{t("common.advisoryNote")}</p>
        <CookieSettingsButton />
      </footer>
    </div>
  );
}
