// Microsoft Clarity. The tag is fetched only after analytics consent, then the
// Consent API v2 is told analytics storage is granted (ad storage stays denied).
// Withdrawal: consent denied, which makes Clarity drop its cookies.
// Text masking is set in the Clarity project (Settings > Masking: Strict recommended).
import type { AnalyticsProvider } from "../analytics.ts";
import { deleteCookies, loadScript } from "./dom.ts";

type ClarityFn = ((...args: unknown[]) => void) & { q?: unknown[] };
type ClarityWindow = Window & { clarity?: ClarityFn };

export const CLARITY_SCRIPT_HOST = "www.clarity.ms";

export function clarityProvider(projectId: string): AnalyticsProvider {
  let loaded = false;
  const clarity = (...args: unknown[]) => (window as ClarityWindow).clarity?.(...args);

  return {
    name: "clarity",
    grant() {
      const win = window as ClarityWindow;
      if (!loaded) {
        loaded = true;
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
