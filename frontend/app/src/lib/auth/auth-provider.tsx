"use client";

import type { AppLocale } from "@waba/i18n";
import { type ReactNode, useMemo } from "react";
import { config } from "../config";
import { ClerkAuthProvider } from "./clerk-auth";
import { type Auth, AuthContext } from "./context";
import { DevAuthProvider } from "./dev-auth";

function UnconfiguredAuthProvider({ children }: { children: ReactNode }) {
  const auth = useMemo<Auth>(
    () => ({ status: "signedOut", email: null, getToken: async () => null, signOut: async () => {} }),
    [],
  );
  return <AuthContext.Provider value={auth}>{children}</AuthContext.Provider>;
}

/** Picks the auth impl from the build config (see lib/config.ts). */
export function AuthProvider({ locale, children }: { locale: AppLocale; children: ReactNode }) {
  switch (config.authMode) {
    case "clerk":
      return <ClerkAuthProvider locale={locale}>{children}</ClerkAuthProvider>;
    case "dev":
      return <DevAuthProvider>{children}</DevAuthProvider>;
    default:
      return <UnconfiguredAuthProvider>{children}</UnconfiguredAuthProvider>;
  }
}
