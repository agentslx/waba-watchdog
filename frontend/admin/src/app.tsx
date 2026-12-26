import { ADMIN_MESSAGES, type AdminLocale, LOCALE_INFO } from "@waba/i18n";
import { useEffect, useMemo, useState } from "react";
import { I18nextProvider } from "react-i18next";
import { AdminGate } from "./components/admin-gate";
import { AdminShell } from "./components/admin-shell";
import { createI18n, initialLocale, saveLocale } from "./i18n";
import { AuthProvider } from "./lib/auth/auth-provider";
import type { AuthMode } from "./lib/config";
import { LocaleContext } from "./lib/locale";
import { RouterProvider, useRouter } from "./lib/router";
import { UsersPage } from "./pages/users-page";
import { WorkspacesPage } from "./pages/workspaces-page";

function CurrentPage() {
  const { route } = useRouter();
  return route.section === "users" ? <UsersPage /> : <WorkspacesPage />;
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
