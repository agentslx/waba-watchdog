import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { createAuthClient } from "./client.ts";
import { SessionStore } from "./session.ts";
import { browserTabSync, type TabSyncOptions } from "./tabs.ts";
import { MockAuthApi } from "./testing.ts";

let api = new MockAuthApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockAuthApi();
  server.resetHandlers(...api.handlers());
  localStorage.clear();
});
afterAll(() => server.close());

/** A minimal Web Locks fake: one FIFO queue per name, shared by the "tabs". */
function fakeLocks(): LockManager {
  const tails = new Map<string, Promise<unknown>>();
  return {
    request: (name: string, fn: () => Promise<unknown>) => {
      const run = (tails.get(name) ?? Promise.resolve()).then(fn, fn);
      tails.set(
        name,
        run.catch(() => undefined),
      );
      return run;
    },
    query: async () => ({ held: [], pending: [] }),
  } as unknown as LockManager;
}

let channelId = 0;
/** Two tabs of one browser: same cookie (the mock), same lock, same channel. */
function twoTabs(options: TabSyncOptions) {
  const channel = `saas-template-auth-test-${++channelId}`;
  const tab = () =>
    new SessionStore(createAuthClient("http://auth.test", { tabs: browserTabSync({ ...options, channel }) }));
  return [tab(), tab()] as const;
}

describe.each([
  ["Web Locks", () => ({ locks: fakeLocks() })],
  ["localStorage fallback", () => ({ locks: null, storage: localStorage })],
])("refresh across tabs (%s)", (_, options) => {
  it("two tabs restoring at once refresh once and share the session", async () => {
    api.startSession("ann@acme.example");
    const [a, b] = twoTabs(options());

    await Promise.all([a.restore(), b.restore()]);

    expect(api.calls.refresh).toBe(1);
    expect(a.getSnapshot().user?.email).toBe("ann@acme.example");
    expect(b.getSnapshot().user?.email).toBe("ann@acme.example");
    expect(await a.getToken()).toBe(await b.getToken());
  });

  it("a forced refresh in two tabs at once is one call", async () => {
    api.startSession("ann@acme.example");
    const [a, b] = twoTabs(options());
    await a.restore();
    await b.restore(); // later: its own refresh (the first session is older than its ask)
    expect(api.calls.refresh).toBe(2);

    const [ta, tb] = await Promise.all([a.getToken({ forceRefresh: true }), b.getToken({ forceRefresh: true })]);

    expect(api.calls.refresh).toBe(3);
    expect(ta).toBe(tb);
  });
});

it("without any lock each tab still refreshes (the backend grace window covers it)", async () => {
  api.startSession("ann@acme.example");
  const [a, b] = twoTabs({ locks: null, storage: null });
  await Promise.all([a.restore(), b.restore()]);
  expect(api.calls.refresh).toBe(2);
  expect(b.getSnapshot().status).toBe("signedIn");
});

it("an abandoned storage lock (tab closed mid-refresh) is taken over", async () => {
  api.startSession("ann@acme.example");
  localStorage.setItem("saas-template-auth-refresh-lock", JSON.stringify({ owner: "gone", until: Date.now() - 1 }));
  const [a] = twoTabs({ locks: null, storage: localStorage });
  await a.restore();
  expect(a.getSnapshot().status).toBe("signedIn");
  expect(localStorage.getItem("saas-template-auth-refresh-lock")).toBeNull();
});

describe("sign-out across tabs", () => {
  const settle = () => new Promise((resolve) => setTimeout(resolve, 50));

  it.each([
    ["signOut", (s: SessionStore) => s.signOut()],
    ["signOutEverywhere", (s: SessionStore) => s.signOutEverywhere()],
  ])("%s in one tab signs out the other tabs", async (_, signOut) => {
    api.startSession("ann@acme.example");
    const [a, b] = twoTabs({ locks: fakeLocks() });
    await a.restore();
    await b.restore();
    expect(b.getSnapshot().status).toBe("signedIn");

    await signOut(a);
    await settle();

    expect(b.getSnapshot().status).toBe("signedOut");
    expect(await b.getToken()).toBeNull();
  });

  it("leaves a tab that waits for the second factor alone", async () => {
    api.startSession("ann@acme.example");
    const [a, b] = twoTabs({ locks: fakeLocks() });
    await a.restore();
    b.markMfaPending();

    await a.signOut();
    await settle();

    expect(b.getSnapshot().mfaPending).toBe(true);
  });
});
