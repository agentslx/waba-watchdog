// Cross-tab coordination of refreshes. The refresh cookie rotates on every use and
// the backend treats an old cookie as stolen (a short grace window aside), so the
// tabs of one browser refresh one at a time and share the result:
// - `exclusive`: a browser-wide lock. Web Locks API when present, else a
//   localStorage lock (owner + expiry), else nothing (the backend grace window
//   still covers two tabs racing).
// - `share` / `sharedSince`: a tab that refreshed bumps a refresh generation
//   (a plain counter in localStorage, no secret) and posts the new session on a
//   BroadcastChannel. A tab that waited for the lock while the generation moved
//   on takes that session instead of refreshing again; sessions of a generation it
//   already knew when it asked are never used. The access token travels in memory
//   between same-origin tabs only, never into storage.
// - `shareSignOut` / `onSignOut`: a sign-out in one tab signs out the others
//   (a shared computer must not keep Workspace data open in another tab).
import type { Session } from "./client.ts";

export interface TabSync {
  /** Runs `fn` while no other tab of this browser runs its own `fn`. */
  exclusive<T>(fn: () => Promise<T>): Promise<T>;
  /** A mark to pass to {@link sharedSince}: "refreshes from now on". */
  mark(): number;
  /** A session another tab got after `mark` was taken (`expires_in` aged), or null. */
  sharedSince(mark: number): Promise<Session | null>;
  /** Tells the other tabs about a session this tab just got by refreshing. */
  share(session: Session): void;
  /** Tells the other tabs that this tab signed out. */
  shareSignOut(): void;
  /** Runs `listener` when another tab signed out; returns the unsubscribe. */
  onSignOut(listener: () => void): () => void;
}

export interface TabSyncOptions {
  /** Default `navigator.locks`. `null` forces the storage fallback. */
  locks?: LockManager | null;
  /** Default `localStorage`. `null` disables the storage lock and generation. */
  storage?: Storage | null;
  /** BroadcastChannel name, default `saas-template-auth`. `null` disables sharing. */
  channel?: string | null;
  now?: () => number;
}

const LOCK_NAME = "saas-template-auth-refresh";
const LOCK_KEY = `${LOCK_NAME}-lock`;
const GENERATION_KEY = `${LOCK_NAME}-generation`;
/** A storage lock is considered abandoned (tab closed mid-refresh) after this. */
export const STORAGE_LOCK_TTL_MS = 10_000;
const POLL_MS = 20;
/** How long a tab waits for the session of a refresh it saw happen. */
const SHARE_WAIT_MS = 1_000;

interface Shared {
  session: Session;
  generation: number;
  /** Local clock when received. */
  at: number;
}

function defaultLocks(): LockManager | null {
  return typeof navigator !== "undefined" && navigator.locks ? navigator.locks : null;
}

function defaultStorage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null; // e.g. storage blocked by the browser
  }
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** Best-effort mutual exclusion over localStorage (no Web Locks). */
async function withStorageLock<T>(storage: Storage, now: () => number, fn: () => Promise<T>): Promise<T> {
  const owner = `${now()}-${Math.random().toString(36).slice(2)}`;
  const read = (): { owner: string; until: number } | null => {
    try {
      return JSON.parse(storage.getItem(LOCK_KEY) ?? "null") as { owner: string; until: number } | null;
    } catch {
      return null;
    }
  };
  const giveUpAt = now() + STORAGE_LOCK_TTL_MS;
  for (;;) {
    const held = read();
    if (!held || held.until <= now()) {
      storage.setItem(LOCK_KEY, JSON.stringify({ owner, until: now() + STORAGE_LOCK_TTL_MS }));
      // Another tab may have written at the same moment: the last writer wins.
      await sleep(0);
      if (read()?.owner === owner) break;
    }
    if (now() >= giveUpAt) break; // never block a tab forever
    await sleep(POLL_MS);
  }
  try {
    return await fn();
  } finally {
    if (read()?.owner === owner) storage.removeItem(LOCK_KEY);
  }
}

export function browserTabSync(options: TabSyncOptions = {}): TabSync {
  const locks = options.locks === undefined ? defaultLocks() : options.locks;
  const storage = options.storage === undefined ? defaultStorage() : options.storage;
  const name = options.channel === undefined ? "saas-template-auth" : options.channel;
  const now = options.now ?? (() => Date.now());
  let last: Shared | null = null;
  /** Highest generation seen in a message (without storage). */
  let seen = 0;

  const storedGeneration = (): number => {
    try {
      const n = Number(storage?.getItem(GENERATION_KEY) ?? 0);
      return Number.isFinite(n) ? n : 0;
    } catch {
      return 0;
    }
  };
  const generation = () => Math.max(storedGeneration(), seen);

  const signOutListeners = new Set<() => void>();
  let channel: BroadcastChannel | null = null;
  if (name && typeof BroadcastChannel !== "undefined") {
    channel = new BroadcastChannel(name);
    // Node (tests) would keep the process alive for an open channel.
    (channel as BroadcastChannel & { unref?: () => void }).unref?.();
    channel.onmessage = (event: MessageEvent<unknown>) => {
      const data = event.data as { type?: unknown; session?: Session; generation?: unknown } | null;
      if (data?.type === "signedOut") {
        last = null;
        for (const l of signOutListeners) l();
        return;
      }
      if (data?.type !== "session" || !data.session?.access_token || typeof data.generation !== "number") return;
      seen = Math.max(seen, data.generation);
      if (!last || data.generation > last.generation) {
        last = { session: data.session, generation: data.generation, at: now() };
      }
    };
  }

  const fresh = (mark: number): Session | null => {
    if (!last || last.generation <= mark) return null;
    const age = Math.floor((now() - last.at) / 1000);
    return { ...last.session, expires_in: last.session.expires_in - age, new_user: false };
  };

  return {
    exclusive(fn) {
      if (locks) return locks.request(LOCK_NAME, fn);
      if (storage) return withStorageLock(storage, now, fn);
      return fn();
    },
    mark: generation,
    async sharedSince(mark) {
      // A refresh happened since `mark`: its message may still be on the way.
      const waitUntil = now() + SHARE_WAIT_MS;
      while (!fresh(mark) && channel && storedGeneration() > mark && now() < waitUntil) await sleep(POLL_MS);
      return fresh(mark);
    },
    share(session) {
      const next = generation() + 1;
      seen = next;
      try {
        storage?.setItem(GENERATION_KEY, String(next));
      } catch {
        // Storage full or blocked: tabs then refresh on their own.
      }
      try {
        channel?.postMessage({ type: "session", session, generation: next });
      } catch {
        // Sharing is an optimization only.
      }
    },
    shareSignOut() {
      last = null;
      try {
        channel?.postMessage({ type: "signedOut" });
      } catch {
        // Other tabs then sign out when their next refresh fails.
      }
    },
    onSignOut(listener) {
      signOutListeners.add(listener);
      return () => signOutListeners.delete(listener);
    },
  };
}
