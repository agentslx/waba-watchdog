// Google Analytics 4 via gtag.js with Google Consent Mode v2.
// gtag.js is fetched only after analytics consent. The consent defaults (all denied)
// are queued before `config`, then analytics_storage is updated to granted.
// Ad signals stay denied: the product runs no ads.
import type { AnalyticsProvider } from "../analytics.ts";
import { deleteCookies, loadScript } from "./dom.ts";

type Gtag = (...args: unknown[]) => void;
type GtagWindow = Window & { dataLayer?: unknown[]; gtag?: Gtag } & Record<string, unknown>;

export const GA4_SCRIPT_HOST = "www.googletagmanager.com";

export function ga4Provider(measurementId: string): AnalyticsProvider {
  let loaded = false;
  const w = () => window as unknown as GtagWindow;
  const gtag: Gtag = (...args) => w().gtag?.(...args);

  return {
    name: "ga4",
    grant() {
      const win = w();
      if (!loaded) {
        loaded = true;
        win.dataLayer = win.dataLayer ?? [];
        // gtag.js reads `arguments` objects from the dataLayer, not arrays.
        win.gtag = function gtagShim() {
          // eslint-disable-next-line prefer-rest-params
          win.dataLayer!.push(arguments);
        };
        gtag("consent", "default", {
          ad_storage: "denied",
          ad_user_data: "denied",
          ad_personalization: "denied",
          analytics_storage: "denied",
          functionality_storage: "denied",
          personalization_storage: "denied",
          security_storage: "granted",
        });
        gtag("js", new Date());
        // Page views are sent by page() so client-side navigation is counted too.
        gtag("config", measurementId, { send_page_view: false });
        loadScript(`https://${GA4_SCRIPT_HOST}/gtag/js?id=${encodeURIComponent(measurementId)}`);
      }
      win[`ga-disable-${measurementId}`] = false;
      gtag("consent", "update", { analytics_storage: "granted" });
    },
    revoke() {
      gtag("consent", "update", { analytics_storage: "denied" });
      w()[`ga-disable-${measurementId}`] = true;
      deleteCookies(["_ga", "_gid", "_gat"]);
    },
    track(event, props) {
      gtag("event", event, props);
    },
    page(path) {
      gtag("event", "page_view", { page_location: `${location.origin}${path}`, page_title: document.title });
    },
    identify(userId) {
      gtag("set", { user_id: userId });
    },
  };
}
