"use client";

// Dev-only auth mode (NEXT_PUBLIC_AUTH_MODE=dev): no auth backend, no email sent.
// The identity lives in localStorage; the token is the unsigned dev token the
// backend accepts only with AUTH_MODE=dev (see infra-auth `dev.rs`).
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { type Auth, AuthContext } from "./context";
import { DEV_AUTH_STORAGE_KEY, type DevIdentity, devToken } from "./dev-token";

export { DEV_AUTH_STORAGE_KEY, devIdentity, devToken } from "./dev-token";
export type { DevIdentity } from "./dev-token";

function readIdentity(): DevIdentity | null {
  try {
    const raw = window.localStorage.getItem(DEV_AUTH_STORAGE_KEY);
    return raw ? (JSON.parse(raw) as DevIdentity) : null;
  } catch {
    return null;
  }
}

const DevSignInContext = createContext<((identity: DevIdentity) => void) | null>(null);

/** Signs in with a dev identity (dev auth mode only). */
export function useDevSignIn() {
  const signIn = useContext(DevSignInContext);
  if (!signIn) throw new Error("useDevSignIn needs the dev auth mode");
  return signIn;
}

/** Same, or null outside the dev auth mode. */
export const useOptionalDevSignIn = () => useContext(DevSignInContext);

export function DevAuthProvider({ children }: { children: ReactNode }) {
  const [identity, setIdentity] = useState<DevIdentity | null>(null);
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    setIdentity(readIdentity());
    setLoaded(true);
  }, []);

  const signIn = useCallback((next: DevIdentity) => {
    window.localStorage.setItem(DEV_AUTH_STORAGE_KEY, JSON.stringify(next));
    setIdentity(next);
  }, []);

  const auth = useMemo<Auth>(() => {
    const signOut = async () => {
      window.localStorage.removeItem(DEV_AUTH_STORAGE_KEY);
      setIdentity(null);
    };
    return {
      status: !loaded ? "loading" : identity ? "signedIn" : "signedOut",
      email: identity?.email ?? null,
      getToken: async () => (identity ? devToken(identity) : null),
      signOut,
      signOutEverywhere: signOut,
    };
  }, [identity, loaded]);

  return (
    <DevSignInContext.Provider value={signIn}>
      <AuthContext.Provider value={auth}>{children}</AuthContext.Provider>
    </DevSignInContext.Provider>
  );
}
