import type { AdminLocale } from "@waba/i18n";
import { lazy, type ReactNode, Suspense, useMemo } from "react";
import { config } from "../config";
import { type Auth, AuthContext } from "./context";
import { DevAuthProvider } from "./dev-auth";

// Clerk's SDK is large; only Clerk-mode builds load it.
const ClerkAuthProvider = lazy(() => import("./clerk-auth").then((m) => ({ default: m.ClerkAuthProvider })));

function UnconfiguredAuthProvider({ children }: { children: ReactNode }) {
  const auth = useMemo<Auth>(
    () => ({ status: "signedOut", email: null, getToken: async () => null, signOut: async () => {} }),
    [],
  );
  return <AuthContext.Provider value={auth}>{children}</AuthContext.Provider>;
}

/** Picks the auth impl from the build config (see lib/config.ts). */
export function AuthProvider({ locale, children }: { locale: AdminLocale; children: ReactNode }) {
  switch (config.authMode) {
    case "clerk":
      return (
        <Suspense fallback={null}>
          <ClerkAuthProvider locale={locale}>{children}</ClerkAuthProvider>
        </Suspense>
      );
    case "dev":
      return <DevAuthProvider>{children}</DevAuthProvider>;
    default:
      return <UnconfiguredAuthProvider>{children}</UnconfiguredAuthProvider>;
  }
}
