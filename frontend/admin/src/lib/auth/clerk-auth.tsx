// Clerk mode: the same Clerk application as the customer app. The backend
// checks the `role` session claim (admin); Clerk only proves who is signed in.
// Sign-in uses Clerk's prebuilt component with hash routing (one static page).
import { ClerkProvider, SignIn, useAuth as useClerkAuth, useUser } from "@clerk/react";
import { enUS, viVN } from "@clerk/localizations";
import type { AdminLocale } from "@waba/i18n";
import { type ReactNode, useMemo } from "react";
import { config } from "../config";
import { type Auth, AuthContext } from "./context";

const CLERK_LOCALIZATION = { en: enUS, vi: viVN };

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

export function ClerkAuthProvider({ locale, children }: { locale: AdminLocale; children: ReactNode }) {
  return (
    <ClerkProvider
      publishableKey={config.clerkPublishableKey!}
      localization={CLERK_LOCALIZATION[locale]}
      appearance={appearance}
      afterSignOutUrl="/"
    >
      <ClerkBridge>{children}</ClerkBridge>
    </ClerkProvider>
  );
}

export function ClerkSignIn() {
  return <SignIn routing="hash" fallbackRedirectUrl="/" />;
}
