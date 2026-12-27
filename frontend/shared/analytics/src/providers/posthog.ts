// PostHog Cloud (EU or US host). posthog-js is not even imported before analytics
// consent, so it sends nothing, stores nothing and records no session until then.
// After consent: capturing on, session replay allowed (if enabled in the project;
// inputs and, by default, all page text masked in code, whatever the project settings). Withdrawal: opt out, stop replay, clear PostHog storage.
import type { PostHog, PostHogConfig } from "posthog-js";
import type { AnalyticsProvider } from "../analytics.ts";
import { deleteCookies, deleteStorage } from "./dom.ts";

export const POSTHOG_DEFAULT_HOST = "https://eu.i.posthog.com";

export interface PostHogOptions {
  apiKey: string;
  host?: string;
  /** For tests: replaces the dynamic import of posthog-js. */
  load?: () => Promise<PostHog>;
  /** Mask all page text in session replay (default true; inputs are always masked). */
  maskAllText?: boolean;
}

const loadPostHog = async () => (await import("posthog-js")).default;

export function posthogProvider({ apiKey, host = POSTHOG_DEFAULT_HOST, load = loadPostHog, maskAllText = true }: PostHogOptions): AnalyticsProvider {
  let client: Promise<PostHog> | null = null;
  let granted = false;
  const withClient = (fn: (ph: PostHog) => void) => {
    void client?.then((ph) => {
      if (granted) fn(ph);
    });
  };

  const config: Partial<PostHogConfig> = {
    api_host: host,
    autocapture: false,
    capture_pageview: false,
    capture_pageleave: true,
    person_profiles: "identified_only",
    disable_surveys: true,
    session_recording: maskAllText ? { maskAllInputs: true, maskTextSelector: "*" } : { maskAllInputs: true },
  };

  return {
    name: "posthog",
    grant() {
      granted = true;
      if (!client) {
        client = load().then((ph) => {
          ph.init(apiKey, config);
          return ph;
        });
      } else {
        withClient((ph) => {
          ph.opt_in_capturing();
          ph.startSessionRecording();
        });
      }
    },
    revoke() {
      void client?.then((ph) => {
        ph.stopSessionRecording();
        ph.opt_out_capturing();
        ph.reset();
        deleteCookies(["ph_"]);
        deleteStorage(["ph_"]);
      });
      granted = false;
    },
    track(event, props) {
      withClient((ph) => ph.capture(event, props));
    },
    page(path) {
      withClient((ph) => ph.capture("$pageview", { $current_url: `${location.origin}${path}` }));
    },
    identify(userId) {
      withClient((ph) => ph.identify(userId));
    },
  };
}
