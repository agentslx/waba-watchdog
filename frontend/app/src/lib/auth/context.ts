"use client";

import { createContext, useContext } from "react";

/** What the app needs from the identity provider, whatever the auth mode. */
export interface Auth {
  status: "loading" | "signedOut" | "signedIn";
  email: string | null;
  /** Session token for `Authorization: Bearer`; null when signed out. */
  getToken(): Promise<string | null>;
  signOut(): Promise<void>;
}

export const AuthContext = createContext<Auth | null>(null);

export function useAuth(): Auth {
  const auth = useContext(AuthContext);
  if (!auth) throw new Error("useAuth must be used inside <AuthProvider>");
  return auth;
}
