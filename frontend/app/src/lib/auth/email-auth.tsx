"use client";

// Email-code mode (default): own login against the `auth` Lambda. The access
// token stays in memory; a page load restores the session through the HttpOnly
// refresh cookie (POST /auth/refresh). See @waba/auth.
import { createAuthClient, SessionStore } from "@waba/auth";
import { useSessionState } from "@waba/auth/react";
import { createContext, type ReactNode, useContext, useEffect, useMemo, useState } from "react";
import { config } from "../config";
import { type Auth, AuthContext } from "./context";

const SessionStoreContext = createContext<SessionStore | null>(null);

/** The session store (email-code mode only), or null in dev mode. */
export const useOptionalSessionStore = () => useContext(SessionStoreContext);

export function EmailAuthProvider({ children, apiUrl = config.authApiUrl }: { children: ReactNode; apiUrl?: string }) {
  const [store] = useState(() => new SessionStore(createAuthClient(apiUrl)));
  const state = useSessionState(store);

  useEffect(() => {
    void store.restore();
  }, [store]);

  const auth = useMemo<Auth>(
    () => ({
      status: state.status,
      email: state.user?.email ?? null,
      getToken: (options) => store.getToken(options),
      signOut: () => store.signOut(),
      signOutEverywhere: () => store.signOutEverywhere(),
    }),
    [state, store],
  );

  return (
    <SessionStoreContext.Provider value={store}>
      <AuthContext.Provider value={auth}>{children}</AuthContext.Provider>
    </SessionStoreContext.Provider>
  );
}
