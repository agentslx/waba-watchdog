// Portal frame: navigation rail (sections; the Profile entry pinned at the
// bottom), and on small screens a top bar with the menu button only. Language,
// Two-Step Verification and sign out live on the Profile page.
import { navItemClass, RailProfileEntry, SidebarShell } from "@waba/ui";
import { Activity, BellRing, Building2, Flag, History, ReceiptText, ShieldCheck, SpellCheck, TicketPercent, Users } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { href, type Section, useLinkHandler, useRouter } from "@/lib/router";
import { useMe } from "./admin-gate";
import { AdminBadge } from "./centered-card";

type NavSection = Exclude<Section, "profile">;

const NAV_ITEMS: ReadonlyArray<{ section: NavSection; icon: typeof Users }> = [
  { section: "workspaces", icon: Building2 },
  { section: "users", icon: Users },
  { section: "discounts", icon: TicketPercent },
  { section: "rate-cards", icon: ReceiptText },
  { section: "lint-rules", icon: SpellCheck },
  { section: "alert-settings", icon: BellRing },
  { section: "flags", icon: Flag },
  { section: "audit", icon: History },
  { section: "health", icon: Activity },
];

function RailLink({ section, onNavigate, children }: { section: Section; onNavigate(): void; children: ReactNode }) {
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
      className={navItemClass(active)}
    >
      {children}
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
  const me = useMe();
  const { route } = useRouter();

  return (
    <SidebarShell
      navId="admin-nav"
      labels={{
        skipToContent: t("common.skipToContent"),
        openNavigation: t("common.openNavigation"),
        closeNavigation: t("common.closeNavigation"),
        navigation: t("nav.label"),
      }}
      brand={<Brand />}
      compactBrand={<Brand />}
      nav={(close) => (
        <nav aria-label={t("nav.label")}>
          <ul className="space-y-1">
            {NAV_ITEMS.map(({ section, icon: Icon }) => (
              <li key={section}>
                <RailLink section={section} onNavigate={close}>
                  <Icon aria-hidden="true" className="size-5 shrink-0" />
                  <span className="min-w-0">{t(`nav.${section}`)}</span>
                </RailLink>
              </li>
            ))}
          </ul>
        </nav>
      )}
      profile={(close) => (
        <RailLink section="profile" onNavigate={close}>
          <RailProfileEntry title={t("nav.profile")} email={me.email} active={route.section === "profile"} />
        </RailLink>
      )}
    >
      {children}
    </SidebarShell>
  );
}
