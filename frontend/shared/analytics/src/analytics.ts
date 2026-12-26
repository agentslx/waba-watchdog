// One analytics interface over every provider, gated by consent.
//
// Before a decision, calls are held in memory (nothing is loaded, stored or sent).
// Analytics granted: providers load, held calls are replayed. Refused: held calls are
// dropped. Revoked later: providers are told to stop and clear their cookies.
import { type ConsentStore, isGranted } from "./consent.ts";
import type { AnalyticsEvent, AnalyticsEvents, EventProps } from "./events.ts";

export interface AnalyticsProvider {
  readonly name: string;
  /** Load (first time) or re-enable after analytics consent is granted. */
  grant(): void;
  /** Consent withdrawn: stop sending and clear provider cookies. */
  revoke(): void;
  track(event: string, props: EventProps): void;
  /** Page view; `path` is the URL path only (no query, no hash). */
  page(path: string): void;
  /** Opaque user id only, never an email or a name. */
  identify(userId: string): void;
}

export interface Analytics {
  track<E extends AnalyticsEvent>(event: E, props: AnalyticsEvents[E]): void;
  page(path?: string): void;
  identify(userId: string): void;
}

type Call = (p: AnalyticsProvider) => void;

const MAX_HELD_CALLS = 50;

const currentPath = () => (typeof location === "undefined" ? "/" : location.pathname);

export function createAnalytics({ providers, consent }: { providers: AnalyticsProvider[]; consent: ConsentStore }): Analytics {
  if (providers.length === 0) return noopAnalytics;

  let held: Call[] = [];
  let active = false;

  const apply = () => {
    const state = consent.get();
    const granted = isGranted(state, "analytics");
    if (granted && !active) {
      active = true;
      for (const p of providers) p.grant();
      const calls = held;
      held = [];
      for (const call of calls) for (const p of providers) call(p);
    } else if (!granted && active) {
      active = false;
      for (const p of providers) p.revoke();
    } else if (!granted && state.status === "decided") {
      held = [];
    }
  };

  const run = (call: Call) => {
    if (active) {
      for (const p of providers) call(p);
    } else if (consent.get().status === "undecided" && held.length < MAX_HELD_CALLS) {
      held.push(call);
    }
  };

  consent.subscribe(apply);
  apply();

  return {
    track: (event, props) => run((p) => p.track(event, props as EventProps)),
    page: (path = currentPath()) => run((p) => p.page(path)),
    identify: (userId) => run((p) => p.identify(userId)),
  };
}

/** Used when no provider is configured: every call does nothing. */
export const noopAnalytics: Analytics = {
  track: () => {},
  page: () => {},
  identify: () => {},
};
