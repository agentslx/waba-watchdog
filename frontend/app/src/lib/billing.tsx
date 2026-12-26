"use client";

// Plan, trial and Entitlement usage of the Workspace (GET /billing), loaded once
// inside the signed-in area. Never blocking: while loading or after an error the
// app renders as usual; only the Plan page shows the error with a retry.
import { createContext, type ReactNode, useContext, useEffect, useMemo, useState } from "react";
import { ApiError, type ApiErrorCode, type Billing, getBilling } from "./api";
import { useAuth } from "./auth/context";

export type BillingState =
  | { status: "loading"; retry(): void }
  | { status: "ready"; billing: Billing; retry(): void }
  | { status: "error"; code: ApiErrorCode; retry(): void };

const BillingContext = createContext<BillingState | null>(null);

/** Billing state, or null outside <BillingProvider>. */
export const useBilling = () => useContext(BillingContext);

type Loaded = { status: "loading" } | { status: "ready"; billing: Billing } | { status: "error"; code: ApiErrorCode };

export function BillingProvider({ children }: { children: ReactNode }) {
  const auth = useAuth();
  const [loaded, setLoaded] = useState<Loaded>({ status: "loading" });
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    let cancelled = false;
    (async () => {
      try {
        const token = await auth.getToken();
        if (!token) throw new ApiError(401, "unauthorized");
        const billing = await getBilling(token);
        if (!cancelled) setLoaded({ status: "ready", billing });
      } catch (e) {
        if (!cancelled) setLoaded({ status: "error", code: e instanceof ApiError ? e.code : "generic" });
      }
    })();
    return () => {
      cancelled = true;
    };
    // `auth` changes identity on every token refresh; re-fetch only on status/attempt.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auth.status, attempt]);

  const state = useMemo<BillingState>(
    () => ({
      ...loaded,
      retry: () => {
        setLoaded({ status: "loading" });
        setAttempt((n) => n + 1);
      },
    }),
    [loaded],
  );

  return <BillingContext.Provider value={state}>{children}</BillingContext.Provider>;
}
