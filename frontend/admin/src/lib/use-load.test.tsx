// useLoad: a new key (or reload) shows "loading" until its own response comes,
// never the previous key's data under the new key.
import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { type Auth, AuthContext } from "./auth/context";
import { useLoad } from "./use-load";

const auth: Auth = {
  status: "signedIn",
  email: "op@watchdog.example",
  mfaPending: false,
  signOutEverywhere: async () => undefined,
  getToken: async () => "token",
  signOut: async () => undefined,
  store: null,
};
const wrapper = ({ children }: { children: ReactNode }) => <AuthContext.Provider value={auth}>{children}</AuthContext.Provider>;

/** A load whose responses the test releases by hand. */
function deferredLoads() {
  const pending: Array<(value: string) => void> = [];
  const load = () => new Promise<string>((resolve) => pending.push(resolve));
  /** Answers the oldest open request (waits until it was sent). */
  const release = async (value: string) => {
    await waitFor(() => expect(pending.length).toBeGreaterThan(0));
    act(() => pending.shift()?.(value));
  };
  return { load, release };
}

describe("useLoad", () => {
  it("goes back to loading when the key changes", async () => {
    const { load, release } = deferredLoads();
    const { result, rerender } = renderHook(({ key }) => useLoad(load, key), { wrapper, initialProps: { key: "24h" } });
    await release("day data");
    await waitFor(() => expect(result.current).toMatchObject({ kind: "ok", data: "day data" }));

    rerender({ key: "7d" });
    expect(result.current.kind).toBe("loading");
    await release("week data");
    await waitFor(() => expect(result.current).toMatchObject({ kind: "ok", data: "week data" }));
  });

  it("goes back to loading on reload", async () => {
    const { load, release } = deferredLoads();
    const { result } = renderHook(() => useLoad(load, "k"), { wrapper });
    await release("first");
    await waitFor(() => expect(result.current.kind).toBe("ok"));

    act(() => result.current.reload());
    expect(result.current.kind).toBe("loading");
    await release("second");
    await waitFor(() => expect(result.current).toMatchObject({ kind: "ok", data: "second" }));
  });
});
