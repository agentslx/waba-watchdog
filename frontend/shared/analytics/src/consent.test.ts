import { describe, expect, it } from "vitest";
import {
  CONSENT_MAX_AGE_DAYS,
  CONSENT_STORAGE_KEY,
  consentReducer,
  createConsentStore,
  isGranted,
  parseConsent,
  serializeConsent,
  UNDECIDED,
} from "./consent.ts";

const DAY = 24 * 60 * 60 * 1000;

function memoryStorage(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  return {
    data,
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
  };
}

describe("consent state machine", () => {
  it("starts undecided and grants nothing", () => {
    expect(isGranted(UNDECIDED, "analytics")).toBe(false);
    expect(isGranted(UNDECIDED, "functional")).toBe(false);
  });

  it("accept all, reject all and save set every category as chosen", () => {
    const accepted = consentReducer(UNDECIDED, { type: "acceptAll", at: 1 });
    expect(isGranted(accepted, "analytics")).toBe(true);
    expect(isGranted(accepted, "functional")).toBe(true);

    const rejected = consentReducer(accepted, { type: "rejectAll", at: 2 });
    expect(rejected).toEqual({ status: "decided", choice: { analytics: false, functional: false }, decidedAt: 2 });

    const custom = consentReducer(rejected, { type: "save", choice: { analytics: false, functional: true }, at: 3 });
    expect(isGranted(custom, "analytics")).toBe(false);
    expect(isGranted(custom, "functional")).toBe(true);

    expect(consentReducer(custom, { type: "reset" })).toEqual(UNDECIDED);
  });

  it("round-trips through storage", () => {
    const state = consentReducer(UNDECIDED, { type: "save", choice: { analytics: true, functional: false }, at: 1000 });
    expect(parseConsent(serializeConsent(state), 2000)).toEqual(state);
    expect(serializeConsent(UNDECIDED)).toBeNull();
  });

  it("asks again when the stored choice is expired, from another version or malformed", () => {
    const at = 1_000_000;
    const raw = serializeConsent(consentReducer(UNDECIDED, { type: "acceptAll", at }));
    expect(parseConsent(raw, at + (CONSENT_MAX_AGE_DAYS - 1) * DAY).status).toBe("decided");
    expect(parseConsent(raw, at + (CONSENT_MAX_AGE_DAYS + 1) * DAY)).toEqual(UNDECIDED);
    expect(parseConsent(JSON.stringify({ v: 0, analytics: true, functional: true, at }), at)).toEqual(UNDECIDED);
    expect(parseConsent("{not json", at)).toEqual(UNDECIDED);
    expect(parseConsent(JSON.stringify({ v: 1, analytics: "yes", functional: true, at }), at)).toEqual(UNDECIDED);
    expect(parseConsent(null, at)).toEqual(UNDECIDED);
  });
});

describe("consent store", () => {
  it("persists the choice and notifies subscribers", () => {
    const storage = memoryStorage();
    const store = createConsentStore({ storage, now: () => 5 });
    const seen: string[] = [];
    store.subscribe((s) => seen.push(s.status));

    store.rejectAll();
    expect(JSON.parse(storage.data.get(CONSENT_STORAGE_KEY)!)).toMatchObject({ analytics: false, functional: false });
    expect(createConsentStore({ storage, now: () => 6 }).get().status).toBe("decided");

    store.reset();
    expect(storage.data.has(CONSENT_STORAGE_KEY)).toBe(false);
    expect(seen).toEqual(["decided", "undecided"]);
  });

  it("keeps instances on the same page in sync", () => {
    const storage = memoryStorage();
    const events = new EventTarget();
    const a = createConsentStore({ storage, events });
    const b = createConsentStore({ storage, events });
    let bState = b.get();
    b.subscribe((s) => (bState = s));

    a.acceptAll();
    expect(isGranted(bState, "analytics")).toBe(true);
  });

  it("works when storage throws", () => {
    const broken = {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("blocked");
      },
      removeItem: () => {},
    };
    const store = createConsentStore({ storage: broken });
    expect(store.get()).toEqual(UNDECIDED);
    store.acceptAll();
    expect(isGranted(store.get(), "analytics")).toBe(true);
  });
});
