"use client";

// Clerk mode. Static export has no server, so this uses the client-side React
// SDK (@clerk/react), not @clerk/nextjs (whose auth helpers need middleware).
// Sign-in/up use Clerk's prebuilt components with hash routing, so every step
// (email code, Google, device check) lives on one static page.
import { ClerkProvider, SignIn, SignUp, useAuth as useClerkAuth, useUser } from "@clerk/react";
import { enUS, esMX, idID, ptBR, viVN, zhCN } from "@clerk/localizations";
import type { AppLocale } from "@waba/i18n";
import { type ReactNode, useMemo } from "react";
import { config } from "../config";
import { type Auth, AuthContext } from "./context";

// Clerk ships no es-419 file; es-MX is the closest Latin American Spanish.
const CLERK_LOCALIZATION = { en: enUS, "es-419": esMX, "pt-BR": ptBR, id: idID, "zh-CN": zhCN, vi: viVN };

// Clerk's components follow our tokens (CSS variables, no raw colors).
const appearance = {
  variables: {
    colorPrimary: "var(--color-primary)",
    colorForeground: "var(--color-foreground)",
    colorMutedForeground: "var(--color-muted-foreground)",
    colorBackground: "var(--color-surface)",
    colorDanger: "var(--color-danger)",
    borderRadius: "var(--radius-md)",
    fontFamily: "var(--font-sans)",
  },
  elements: { cardBox: "shadow-none border-0", card: "shadow-none" },
};

function ClerkBridge({ children }: { children: ReactNode }) {
  const { isLoaded, isSignedIn, getToken, signOut } = useClerkAuth();
  const { user } = useUser();
  const auth = useMemo<Auth>(
    () => ({
      status: !isLoaded ? "loading" : isSignedIn ? "signedIn" : "signedOut",
      email: user?.primaryEmailAddress?.emailAddress ?? null,
      getToken: () => getToken(),
      signOut: () => signOut(),
    }),
    [isLoaded, isSignedIn, getToken, signOut, user],
  );
  return <AuthContext.Provider value={auth}>{children}</AuthContext.Provider>;
}

export function ClerkAuthProvider({ locale, children }: { locale: AppLocale; children: ReactNode }) {
  return (
    <ClerkProvider
      publishableKey={config.clerkPublishableKey!}
      localization={CLERK_LOCALIZATION[locale]}
      appearance={appearance}
      signInUrl={`/${locale}/sign-in/`}
      signUpUrl={`/${locale}/sign-up/`}
      signInFallbackRedirectUrl={`/${locale}/`}
      signUpFallbackRedirectUrl={`/${locale}/onboarding/`}
      afterSignOutUrl={`/${locale}/sign-in/`}
    >
      <ClerkBridge>{children}</ClerkBridge>
    </ClerkProvider>
  );
}

export function ClerkSignIn({ locale }: { locale: AppLocale }) {
  return <SignIn routing="hash" signUpUrl={`/${locale}/sign-up/`} fallbackRedirectUrl={`/${locale}/`} />;
}

/** Shown after our disposable-email pre-check passed for `email`. */
export function ClerkSignUp({ locale, email }: { locale: AppLocale; email: string }) {
  return (
    <SignUp
      routing="hash"
      signInUrl={`/${locale}/sign-in/`}
      fallbackRedirectUrl={`/${locale}/onboarding/`}
      initialValues={{ emailAddress: email }}
    />
  );
}
