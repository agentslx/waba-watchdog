// Cookie consent: a small state machine plus a store that persists the choice.
//
//   undecided --acceptAll / rejectAll / save--> decided(choice)
//   decided   --acceptAll / rejectAll / save--> decided(new choice)   (changeable any time)
//   any       --reset--> undecided
//
// A stored choice older than CONSENT_MAX_AGE_DAYS, or written under another
// CONSENT_VERSION, counts as undecided, so the visitor is asked again.
// The choice itself lives in localStorage (strictly necessary: it records the refusal too).

/** Optional categories. Strictly necessary storage (session, this choice) is always on. */
export type ConsentCategory = "analytics" | "functional";

export type ConsentChoice = Record<ConsentCategory, boolean>;

export type ConsentState =
  | { status: "undecided" }
  | { status: "decided"; choice: ConsentChoice; decidedAt: number };

export type ConsentEvent =
  | { type: "acceptAll"; at: number }
  | { type: "rejectAll"; at: number }
  | { type: "save"; choice: ConsentChoice; at: number }
  | { type: "reset" };

export const CONSENT_STORAGE_KEY = "saas_template_consent";
/** Bump when the Cookie Policy changes in a way that needs fresh consent. */
export const CONSENT_VERSION = 1;
export const CONSENT_MAX_AGE_DAYS = 365;
const MAX_AGE_MS = CONSENT_MAX_AGE_DAYS * 24 * 60 * 60 * 1000;

export const UNDECIDED: ConsentState = { status: "undecided" };
const ALL: ConsentChoice = { analytics: true, functional: true };
const NONE: ConsentChoice = { analytics: false, functional: false };

export function consentReducer(state: ConsentState, event: ConsentEvent): ConsentState {
  switch (event.type) {
    case "acceptAll":
      return { status: "decided", choice: { ...ALL }, decidedAt: event.at };
    case "rejectAll":
      return { status: "decided", choice: { ...NONE }, decidedAt: event.at };
    case "save":
      return {
        status: "decided",
        choice: { analytics: event.choice.analytics === true, functional: event.choice.functional === true },
        decidedAt: event.at,
      };
    case "reset":
      return UNDECIDED;
    default:
      return state;
  }
}

/** True only for an explicit, current opt-in. Undecided means no. */
export const isGranted = (state: ConsentState, category: ConsentCategory): boolean =>
  state.status === "decided" && state.choice[category];

export function serializeConsent(state: ConsentState): string | null {
  if (state.status === "undecided") return null;
  return JSON.stringify({ v: CONSENT_VERSION, ...state.choice, at: state.decidedAt });
}

export function parseConsent(raw: string | null | undefined, now: number): ConsentState {
  if (!raw) return UNDECIDED;
  try {
    const data = JSON.parse(raw) as Record<string, unknown>;
    const at = data.at;
    if (data.v !== CONSENT_VERSION || typeof at !== "number" || !Number.isFinite(at)) return UNDECIDED;
    if (at > now + 60_000 || now - at > MAX_AGE_MS) return UNDECIDED;
    if (typeof data.analytics !== "boolean" || typeof data.functional !== "boolean") return UNDECIDED;
    return { status: "decided", choice: { analytics: data.analytics, functional: data.functional }, decidedAt: at };
  } catch {
    return UNDECIDED;
  }
}

type KeyValueStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

export interface ConsentStore {
  get(): ConsentState;
  acceptAll(): void;
  rejectAll(): void;
  save(choice: ConsentChoice): void;
  reset(): void;
  /** Called on every change (also changes made by another store instance or tab). */
  subscribe(listener: (state: ConsentState) => void): () => void;
}

/** Fired on window after a store writes, so every instance on the page stays in sync. */
export const CONSENT_CHANGE_EVENT = "saas-template:consentchange";

export interface ConsentStoreOptions {
  storage?: KeyValueStorage | null;
  now?: () => number;
  /** Where change events are sent and heard (window in the browser). */
  events?: EventTarget | null;
}

export function createConsentStore({ storage = null, now = Date.now, events = null }: ConsentStoreOptions = {}): ConsentStore {
  const read = (): ConsentState => {
    try {
      return parseConsent(storage?.getItem(CONSENT_STORAGE_KEY), now());
    } catch {
      return UNDECIDED;
    }
  };
  let state = read();
  const listeners = new Set<(state: ConsentState) => void>();
  const notify = () => {
    for (const l of [...listeners]) l(state);
  };

  const resync = () => {
    const next = read();
    if (serializeConsent(next) === serializeConsent(state)) return;
    state = next;
    notify();
  };
  events?.addEventListener(CONSENT_CHANGE_EVENT, resync);
  events?.addEventListener("storage", (e) => {
    if ((e as StorageEvent).key === null || (e as StorageEvent).key === CONSENT_STORAGE_KEY) resync();
  });

  const dispatch = (event: ConsentEvent) => {
    state = consentReducer(state, event);
    try {
      const value = serializeConsent(state);
      if (value === null) storage?.removeItem(CONSENT_STORAGE_KEY);
      else storage?.setItem(CONSENT_STORAGE_KEY, value);
    } catch {
      // Storage blocked: the choice holds for this page view only.
    }
    notify();
    events?.dispatchEvent(new Event(CONSENT_CHANGE_EVENT));
  };

  return {
    get: () => state,
    acceptAll: () => dispatch({ type: "acceptAll", at: now() }),
    rejectAll: () => dispatch({ type: "rejectAll", at: now() }),
    save: (choice) => dispatch({ type: "save", choice, at: now() }),
    reset: () => dispatch({ type: "reset" }),
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

let browserStore: ConsentStore | undefined;

/** The page's consent store (localStorage). Outside the browser: an in-memory, undecided store. */
export function getConsentStore(): ConsentStore {
  if (typeof window === "undefined") return createConsentStore();
  if (!browserStore) {
    let storage: KeyValueStorage | null = null;
    try {
      storage = window.localStorage;
    } catch {
      storage = null;
    }
    browserStore = createConsentStore({ storage, events: window });
  }
  return browserStore;
}

/** Asks the consent UI on the page to open the preferences dialog (footer "Cookie settings"). */
export const CONSENT_OPEN_EVENT = "saas-template:consentopen";
/** Any element with this attribute opens the preferences dialog when clicked. */
export const CONSENT_SETTINGS_ATTRIBUTE = "data-consent-settings";

export function openConsentPreferences(): void {
  if (typeof window !== "undefined") window.dispatchEvent(new Event(CONSENT_OPEN_EVENT));
}
