// Loads one resource with the admin's token (one refresh + retry on 401); `reload()` fetches again (after a change).
import { useCallback, useEffect, useState } from "react";
import { ApiError, type ApiErrorCode, authorized } from "./api";
import { useAuth } from "./auth/context";

export type Loaded<T> = { kind: "loading" } | { kind: "ok"; data: T } | { kind: "failed"; code: ApiErrorCode };

export function useLoad<T>(load: (token: string | null) => Promise<T>, key: string): Loaded<T> & { reload(): void } {
  const auth = useAuth();
  const [state, setState] = useState<Loaded<T>>({ kind: "loading" });
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let live = true;
    // A new key or a reload: never show the previous response under it.
    setState({ kind: "loading" });
    void (async () => {
      try {
        const data = await authorized(auth, load);
        if (live) setState({ kind: "ok", data });
      } catch (e) {
        if (live) setState({ kind: "failed", code: e instanceof ApiError ? e.code : "generic" });
      }
    })();
    return () => {
      live = false;
    };
    // Callers pass a new `load` closure on every render; `key` names what it loads.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, attempt, auth]);
  const reload = useCallback(() => setAttempt((a) => a + 1), []);
  return { ...state, reload };
}

/** Runs a change with the admin's token; keeps the last error code. */
export function useAction() {
  const auth = useAuth();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);
  const run = useCallback(
    async <T,>(action: (token: string | null) => Promise<T>): Promise<T | null> => {
      setBusy(true);
      setError(null);
      try {
        return await authorized(auth, action);
      } catch (e) {
        setError(e instanceof ApiError ? e.code : "generic");
        return null;
      } finally {
        setBusy(false);
      }
    },
    [auth],
  );
  return { busy, error, setError, run };
}
