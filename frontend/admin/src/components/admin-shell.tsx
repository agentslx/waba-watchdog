import { cn } from "@waba/ui";
import { Activity, Building2, Flag, History, KeyRound, LogOut, Menu, ShieldCheck, TicketPercent, Users, X } from "lucide-react";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { useAuth } from "@/lib/auth/context";
import { href, type Section, useLinkHandler, useRouter } from "@/lib/router";
import { useMe } from "./admin-gate";
import { AdminBadge } from "./centered-card";
import { LanguageSwitcher } from "./language-switcher";

const NAV_ITEMS: ReadonlyArray<{ section: Section; icon: typeof Users }> = [
  { section: "workspaces", icon: Building2 },
  { section: "users", icon: Users },
  { section: "discounts", icon: TicketPercent },
  { section: "flags", icon: Flag },
  { section: "audit", icon: History },
  { section: "health", icon: Activity },
  { section: "security", icon: KeyRound },
];

function NavLink({ section, icon: Icon, onNavigate }: { section: Section; icon: typeof Users; onNavigate(): void }) {
  const { t } = useTranslation();
  const { route } = useRouter();
  const go = useLinkHandler(section);
  const active = route.section === section;
  return (
    <a
      href={href(section)}
      aria-current={active ? "page" : undefined}
      onClick={(e) => {
        go(e);
        onNavigate();
      }}
      className={cn(
        "flex min-h-10 items-center gap-3 rounded-md px-3 text-sm font-medium transition-colors",
        active ? "bg-nav-active text-nav-active-foreground" : "hover:bg-nav-hover hover:text-nav-active-foreground",
      )}
    >
      <Icon aria-hidden="true" className="size-5 shrink-0" />
      <span className="min-w-0">{t(`nav.${section}`)}</span>
    </a>
  );
}

function Brand() {
  const { t } = useTranslation();
  return (
    <span className="flex items-center gap-2 font-semibold whitespace-nowrap">
      <ShieldCheck aria-hidden="true" className="size-6 shrink-0" />
      <span>{t("common.appName")}</span>
      <AdminBadge />
    </span>
  );
}

export function AdminShell({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  const auth = useAuth();
  const me = useMe();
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
        id="admin-nav"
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
            {NAV_ITEMS.map((item) => (
              <li key={item.section}>
                <NavLink {...item} onNavigate={() => setNavOpen(false)} />
              </li>
            ))}
          </ul>
        </nav>
      </aside>

      <header className="sticky top-0 z-20 flex h-header items-center gap-3 border-b border-border bg-surface px-4 lg:px-6">
        <button
          type="button"
          className="cursor-pointer rounded-md p-2 text-foreground hover:bg-surface-muted lg:hidden"
          aria-label={t("common.openNavigation")}
          aria-expanded={navOpen}
          aria-controls="admin-nav"
          onClick={() => setNavOpen(true)}
        >
          <Menu aria-hidden="true" className="size-5" />
        </button>
        <div className="ms-auto flex min-w-0 items-center gap-3">
          <LanguageSwitcher />
          <span className="hidden max-w-56 truncate text-sm text-muted-foreground md:inline">
            <bdi>{me.email}</bdi>
          </span>
          <button
            type="button"
            className="inline-flex min-h-9 cursor-pointer items-center gap-2 rounded-md px-2 text-sm text-foreground hover:bg-surface-muted"
            onClick={() => void auth.signOut()}
          >
            <LogOut aria-hidden="true" className="size-4 shrink-0 rtl:-scale-x-100" />
            <span className="sr-only sm:not-sr-only">{t("auth.signOut")}</span>
          </button>
        </div>
      </header>

      <main id="main" className="mx-auto max-w-content px-4 py-6 lg:px-6">
        {children}
      </main>
    </div>
  );
}
