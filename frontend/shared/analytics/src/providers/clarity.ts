// Microsoft Clarity. The tag is fetched only after analytics consent, then the
// Consent API v2 is told analytics storage is granted (ad storage stays denied).
// Withdrawal: consent denied, which makes Clarity drop its cookies.
// Text masking: by default the whole page is marked `data-clarity-mask` on consent,
// so masking does not depend on the project setting (Settings > Masking: Strict
// is still recommended).
import type { AnalyticsProvider } from "../analytics.ts";
import { deleteCookies, loadScript } from "./dom.ts";

type ClarityFn = ((...args: unknown[]) => void) & { q?: unknown[] };
type ClarityWindow = Window & { clarity?: ClarityFn };

export const CLARITY_SCRIPT_HOST = "www.clarity.ms";

export interface ClarityOptions {
  /** Mask all page text in recordings (default true). */
  maskAllText?: boolean;
}

export function clarityProvider(projectId: string, { maskAllText = true }: ClarityOptions = {}): AnalyticsProvider {
  let loaded = false;
  const clarity = (...args: unknown[]) => (window as ClarityWindow).clarity?.(...args);

  return {
    name: "clarity",
    grant() {
      const win = window as ClarityWindow;
      if (!loaded) {
        loaded = true;
        // Before the tag runs, so the first snapshot is already masked.
        if (maskAllText) document.documentElement.setAttribute("data-clarity-mask", "true");
        // Standard Clarity queue stub: calls wait until the tag runs.
        win.clarity =
          win.clarity ??
          Object.assign(
            function clarityStub(...args: unknown[]) {
              (win.clarity!.q = win.clarity!.q ?? []).push(args);
            },
            { q: [] as unknown[] },
          );
        loadScript(`https://${CLARITY_SCRIPT_HOST}/tag/${encodeURIComponent(projectId)}`);
      }
      clarity("consentv2", { ad_Storage: "denied", analytics_Storage: "granted" });
    },
    revoke() {
      clarity("consentv2", { ad_Storage: "denied", analytics_Storage: "denied" });
      deleteCookies(["_clck", "_clsk"]);
    },
    track(event) {
      clarity("event", event);
    },
    // Clarity records page views itself.
    page() {},
    identify(userId) {
      clarity("identify", userId);
    },
  };
}
