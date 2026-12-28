import { ADMIN_MESSAGES, type AdminLocale, LOCALE_INFO } from "@waba/i18n";
import { type ReactElement, useEffect, useMemo, useState } from "react";
import { I18nextProvider } from "react-i18next";
import { AdminGate } from "./components/admin-gate";
import { AdminShell } from "./components/admin-shell";
import { createI18n, initialLocale, saveLocale } from "./i18n";
import { AuthProvider } from "./lib/auth/auth-provider";
import type { AuthMode } from "./lib/config";
import { LocaleContext } from "./lib/locale";
import { RouterProvider, type Section, useRouter } from "./lib/router";
import { AlertSettingsPage } from "./pages/alert-settings-page";
import { AuditPage } from "./pages/audit-page";
import { DiscountsPage } from "./pages/discounts-page";
import { FlagsPage } from "./pages/flags-page";
import { HealthPage } from "./pages/health-page";
import { LintRulesPage } from "./pages/lint-rules-page";
import { ProfilePage } from "./pages/profile-page";
import { RateCardsPage } from "./pages/rate-cards-page";
import { UsersPage } from "./pages/users-page";
import { WorkspacesPage } from "./pages/workspaces-page";

const PAGES: Record<Section, () => ReactElement> = {
  workspaces: WorkspacesPage,
  users: UsersPage,
  discounts: DiscountsPage,
  "rate-cards": RateCardsPage,
  "lint-rules": LintRulesPage,
  "alert-settings": AlertSettingsPage,
  flags: FlagsPage,
  audit: AuditPage,
  health: HealthPage,
  profile: ProfilePage,
};

function CurrentPage() {
  const { route } = useRouter();
  const Page = PAGES[route.section];
  return <Page />;
}

/** `authMode` overrides the build's auth mode (tests). */
export function App({ authMode }: { authMode?: AuthMode } = {}) {
  const [locale, setLocaleState] = useState<AdminLocale>(initialLocale);
  const i18n = useMemo(() => createI18n(locale), [locale]);

  useEffect(() => {
    document.documentElement.lang = locale;
    document.documentElement.dir = LOCALE_INFO[locale].dir;
    document.title = ADMIN_MESSAGES[locale].meta.title;
  }, [locale]);

  const localeState = useMemo(
    () => ({
      locale,
      setLocale: (next: AdminLocale) => {
        saveLocale(next);
        setLocaleState(next);
      },
    }),
    [locale],
  );

  return (
    <LocaleContext.Provider value={localeState}>
      <I18nextProvider i18n={i18n}>
        <AuthProvider mode={authMode}>
          <RouterProvider>
            <AdminGate>
              <AdminShell>
                <CurrentPage />
              </AdminShell>
            </AdminGate>
          </RouterProvider>
        </AuthProvider>
      </I18nextProvider>
    </LocaleContext.Provider>
  );
}
