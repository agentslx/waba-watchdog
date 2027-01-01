"use client";

// Signed-in frame: navigation rail (main items; the Profile entry pinned at the
// bottom), and on small screens a top bar with the menu button only. Optional
// or personal controls (language, sign out, Two-Step Verification) live on the
// Profile page, not in always-on places.
import { navItemClass, RailProfileEntry, SidebarShell } from "@waba/ui";
import { Bell, CreditCard, FileText, LayoutDashboard, Settings, ShieldCheck, Wallet } from "lucide-react";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { Link, usePathname } from "@/i18n/navigation";
import { useAuth } from "@/lib/auth/context";
import { useOptionalProfile } from "@/lib/profile";
import { CookieSettingsButton } from "./consent";
import { PastDueBanner, TrialBanner } from "./plan-status";

const NAV_ITEMS = [
  { href: "/", key: "dashboard", icon: LayoutDashboard },
  { href: "/alerts", key: "alerts", icon: Bell },
  { href: "/templates", key: "templates", icon: FileText },
  { href: "/spend", key: "spend", icon: Wallet },
  { href: "/plan", key: "plan", icon: CreditCard },
  { href: "/settings", key: "settings", icon: Settings },
] as const;

export const PROFILE_PATH = "/profile";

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

function ProfileLink({ onNavigate }: { onNavigate(): void }) {
  const t = useTranslations("nav");
  const pathname = usePathname();
  const auth = useAuth();
  const profile = useOptionalProfile();
  const email = profile?.profile.user.email ?? auth.email ?? "";
  const active = isActive(pathname, PROFILE_PATH);
  return (
    <Link
      href={PROFILE_PATH}
      aria-current={active ? "page" : undefined}
      onClick={onNavigate}
      className={navItemClass(active)}
    >
      <RailProfileEntry title={t("profile")} email={email} active={active} />
    </Link>
  );
}

export function AppShell({ children }: { children: ReactNode }) {
  const t = useTranslations();
  const pathname = usePathname();

  return (
    <SidebarShell
      navId="app-nav"
      labels={{
        skipToContent: t("common.skipToContent"),
        openNavigation: t("common.openNavigation"),
        closeNavigation: t("common.closeNavigation"),
        navigation: t("nav.label"),
      }}
      brand={<Brand />}
      compactBrand={<Brand compact />}
      nav={(close) => (
        <nav aria-label={t("nav.label")}>
          <ul className="space-y-1">
            {NAV_ITEMS.map(({ href, key, icon: Icon }) => {
              const active = isActive(pathname, href);
              return (
                <li key={key}>
                  <Link href={href} aria-current={active ? "page" : undefined} onClick={close} className={navItemClass(active)}>
                    <Icon aria-hidden="true" className="size-5 shrink-0" />
                    <span className="min-w-0">{t(`nav.${key}`)}</span>
                  </Link>
                </li>
              );
            })}
          </ul>
        </nav>
      )}
      profile={(close) => <ProfileLink onNavigate={close} />}
      banners={
        <>
          <TrialBanner />
          <PastDueBanner />
        </>
      }
      footer={
        <footer className="mx-auto flex w-full max-w-content flex-wrap gap-x-4 gap-y-1 px-4 pb-6 text-xs text-muted-foreground lg:px-8">
          <p>{t("common.advisoryNote")}</p>
          <CookieSettingsButton />
        </footer>
      }
    >
      {children}
    </SidebarShell>
  );
}
