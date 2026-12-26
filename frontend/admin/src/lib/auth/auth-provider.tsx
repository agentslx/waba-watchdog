// Email-code mode (default): the same own login as the customer app, against
// the `auth` Lambda. Access token in memory; a page load restores the session
// through the HttpOnly refresh cookie. The backend decides on the admin role.
import { createAuthClient, SessionStore } from "@waba/auth";
import { useSessionState } from "@waba/auth/react";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import { type AuthMode, config } from "../config";
import { type Auth, AuthContext } from "./context";
import { DevAuthProvider } from "./dev-auth";

function EmailAuthProvider({ children }: { children: ReactNode }) {
  const [store] = useState(() => new SessionStore(createAuthClient(config.authApiUrl)));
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
      store,
    }),
    [state, store],
  );
  return <AuthContext.Provider value={auth}>{children}</AuthContext.Provider>;
}

/** Picks the auth impl from the build config (see lib/config.ts); tests may pass `mode`. */
export function AuthProvider({ mode = config.authMode, children }: { mode?: AuthMode; children: ReactNode }) {
  return mode === "dev" ? <DevAuthProvider>{children}</DevAuthProvider> : <EmailAuthProvider>{children}</EmailAuthProvider>;
}
