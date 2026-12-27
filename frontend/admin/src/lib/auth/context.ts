import type { SessionStore } from "@waba/auth";
import { createContext, useContext } from "react";

/** What the portal needs from the login, whatever the auth mode. */
export interface Auth {
  status: "loading" | "signedOut" | "signedIn";
  email: string | null;
  /** Signed out, waiting for the second factor (sign-in step 2). */
  mfaPending: boolean;
  /**
   * Access token for `Authorization: Bearer`; null when signed out. Refreshed
   * shortly before expiry, or now with `forceRefresh` (after a 401).
   */
  getToken(options?: { forceRefresh?: boolean }): Promise<string | null>;
  signOut(): Promise<void>;
  /** Email-code mode: the session store for the sign-in form. Null in dev mode. */
  store: SessionStore | null;
}

export const AuthContext = createContext<Auth | null>(null);

export function useAuth(): Auth {
  const auth = useContext(AuthContext);
  if (!auth) throw new Error("useAuth must be used inside <AuthProvider>");
  return auth;
}
