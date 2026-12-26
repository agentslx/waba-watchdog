import { useEffect, useState } from "react";
import { ApiError, type ApiErrorCode, authorized } from "./api";
import { useAuth } from "./auth/context";

export type Detail<T> = { kind: "loading" } | { kind: "ok"; data: T } | { kind: "failed"; code: ApiErrorCode };

/** Loads one item for a drawer; `id` null = nothing to load. */
export function useDetail<T>(load: (token: string | null, id: string) => Promise<T>, id: string | null): Detail<T> {
  const auth = useAuth();
  const [state, setState] = useState<Detail<T>>({ kind: "loading" });
  useEffect(() => {
    if (!id) return;
    let live = true;
    setState({ kind: "loading" });
    void (async () => {
      try {
        const data = await authorized(auth, (token) => load(token, id));
        if (live) setState({ kind: "ok", data });
      } catch (e) {
        if (live) setState({ kind: "failed", code: e instanceof ApiError ? e.code : "generic" });
      }
    })();
    return () => {
      live = false;
    };
  }, [id, load, auth]);
  return state;
}
