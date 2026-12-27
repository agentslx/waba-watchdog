// React auth context shared by the app and the admin portal: `useAuth()` gives
// the same `Auth` whatever the mode. `EmailAuthProvider` (default): own login
// against the `auth` Lambda; the access token stays in memory and a page load
// restores the session through the HttpOnly refresh cookie (and picks up a
// pending second step after Google, `?auth_mfa=required`). `DevAuthProvider`:
// dev-only sign-in without backend or email (identity in localStorage).
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { createAuthClient } from "./client.ts";
import { DEV_AUTH_STORAGE_KEY, type DevIdentity, devToken } from "./dev-token.ts";
import { type OidcErrorCode, readMfaPending, readOidcError, withoutMfaPending, withoutOidcError } from "./oidc.ts";
import { type SessionState, SessionStore } from "./session.ts";

/** What the UI needs from the login, whatever the auth mode. */
export interface Auth {
  status: "loading" | "signedOut" | "signedIn";
  email: string | null;
  /** Signed out, waiting for the second factor (sign-in step 2: `MfaCodeForm`). */
  mfaPending: boolean;
  /**
   * Access token for `Authorization: Bearer`; null when signed out. Refreshed
   * shortly before expiry, or now with `forceRefresh` (after a 401).
   */
  getToken(options?: { forceRefresh?: boolean }): Promise<string | null>;
  signOut(): Promise<void>;
  /** Ends every session of the user, on all devices (dev mode: same as `signOut`). */
  signOutEverywhere(): Promise<void>;
  /** Email-code mode: the session store (sign-in forms, Two-Step Verification). Null in dev mode. */
  store: SessionStore | null;
}

export const AuthContext = createContext<Auth | null>(null);

export function useAuth(): Auth {
  const auth = useContext(AuthContext);
  if (!auth) throw new Error("useAuth must be used inside an auth provider");
  return auth;
}

export function useSessionState(store: SessionStore): SessionState {
  return useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
}

export function EmailAuthProvider({ apiUrl, children }: { apiUrl: string; children: ReactNode }) {
  const [store] = useState(() => new SessionStore(createAuthClient(apiUrl)));
  const state = useSessionState(store);

  useEffect(() => {
    // Back from Google with `?auth_mfa=required`: the server holds a step-2 challenge.
    const pending = readMfaPending(window.location.search);
    if (pending) window.history.replaceState(window.history.state, "", withoutMfaPending(window.location.href));
    void store.restore().then(() => {
      if (pending) store.markMfaPending();
    });
  }, [store]);

  const auth = useMemo<Auth>(
    () => ({
      status: state.status,
      email: state.user?.email ?? null,
      mfaPending: state.mfaPending === true,
      getToken: (options) => store.getToken(options),
      signOut: () => store.signOut(),
      signOutEverywhere: () => store.signOutEverywhere(),
      store,
    }),
    [state, store],
  );
  return <AuthContext.Provider value={auth}>{children}</AuthContext.Provider>;
}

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

/**
 * Dev-only auth mode: no auth backend, no email sent. The token is the unsigned
 * dev token the backend accepts only with AUTH_MODE=dev (infra-auth `dev.rs`).
 */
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
      // Dev mode has no second factor (the backend's dev tokens bypass it).
      mfaPending: false,
      getToken: async () => (identity ? devToken(identity) : null),
      signOut,
      signOutEverywhere: signOut,
      store: null,
    };
  }, [identity, loaded]);

  return (
    <DevSignInContext.Provider value={signIn}>
      <AuthContext.Provider value={auth}>{children}</AuthContext.Provider>
    </DevSignInContext.Provider>
  );
}

/** The provider sign-in error on the address (`?auth_error=`; read once, then removed from it). */
export function useProviderError(): OidcErrorCode | null {
  const [code, setCode] = useState<OidcErrorCode | null>(null);
  useEffect(() => {
    const found = readOidcError(window.location.search);
    if (!found) return;
    setCode(found);
    window.history.replaceState(window.history.state, "", withoutOidcError(window.location.href));
  }, []);
  return code;
}
