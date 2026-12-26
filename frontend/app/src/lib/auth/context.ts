"use client";

import { createContext, useContext } from "react";

/** What the app needs from the login, whatever the auth mode. */
export interface Auth {
  status: "loading" | "signedOut" | "signedIn";
  email: string | null;
  /**
   * Access token for `Authorization: Bearer`; null when signed out. Refreshed
   * shortly before expiry, or now with `forceRefresh` (after a 401).
   */
  getToken(options?: { forceRefresh?: boolean }): Promise<string | null>;
  signOut(): Promise<void>;
  /** Ends every session of the user, on all devices (dev mode: same as `signOut`). */
  signOutEverywhere(): Promise<void>;
}

export const AuthContext = createContext<Auth | null>(null);

export function useAuth(): Auth {
  const auth = useContext(AuthContext);
  if (!auth) throw new Error("useAuth must be used inside <AuthProvider>");
  return auth;
}
