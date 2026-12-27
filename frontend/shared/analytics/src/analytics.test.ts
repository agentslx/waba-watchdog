import type { PostHog } from "posthog-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { type AnalyticsProvider, createAnalytics, noopAnalytics } from "./analytics.ts";
import { providersFromConfig } from "./config.ts";
import { createConsentStore } from "./consent.ts";
import { clarityProvider } from "./providers/clarity.ts";
import { ga4Provider } from "./providers/ga4.ts";
import { posthogProvider } from "./providers/posthog.ts";

function fakeProvider() {
  const log: string[] = [];
  const provider: AnalyticsProvider = {
    name: "fake",
    grant: () => log.push("grant"),
    revoke: () => log.push("revoke"),
    track: (e) => log.push(`track:${e}`),
    page: (p) => log.push(`page:${p}`),
    identify: (id) => log.push(`identify:${id}`),
  };
  return { provider, log };
}

const scripts = () => [...document.querySelectorAll("script")].map((s) => s.src);

describe("provider gating", () => {
  it("holds calls while undecided and replays them after accept", () => {
    const consent = createConsentStore();
    const { provider, log } = fakeProvider();
    const analytics = createAnalytics({ providers: [provider], consent });

    analytics.page("/en/");
    analytics.identify("user_1");
    analytics.track("sign_up_completed", { locale: "en" });
    expect(log).toEqual([]);

    consent.acceptAll();
    expect(log).toEqual(["grant", "page:/en/", "identify:user_1", "track:sign_up_completed"]);

    analytics.track("onboarding_completed", { locale: "en" });
    expect(log.at(-1)).toBe("track:onboarding_completed");
  });

  it("drops everything after reject and never loads a provider", () => {
    const consent = createConsentStore();
    const { provider, log } = fakeProvider();
    const analytics = createAnalytics({ providers: [provider], consent });
    analytics.track("sign_up_completed", { locale: "en" });
    consent.rejectAll();
    analytics.page("/en/");
    expect(log).toEqual([]);
  });

  it("functional consent alone does not enable analytics", () => {
    const consent = createConsentStore();
    const { provider, log } = fakeProvider();
    const analytics = createAnalytics({ providers: [provider], consent });
    consent.save({ analytics: false, functional: true });
    analytics.page("/en/");
    expect(log).toEqual([]);
  });

  it("revokes when consent is withdrawn and re-grants when given again", () => {
    const consent = createConsentStore();
    consent.acceptAll();
    const { provider, log } = fakeProvider();
    const analytics = createAnalytics({ providers: [provider], consent });
    expect(log).toEqual(["grant"]);

    consent.rejectAll();
    analytics.track("sign_up_completed", { locale: "en" });
    consent.acceptAll();
    expect(log).toEqual(["grant", "revoke", "grant"]);
  });

  it("is a no-op without providers", () => {
    expect(createAnalytics({ providers: [], consent: createConsentStore() })).toBe(noopAnalytics);
    expect(providersFromConfig({})).toEqual([]);
  });

  it("ignores malformed ids from env", () => {
    const names = (c: Parameters<typeof providersFromConfig>[0]) => providersFromConfig(c).map((p) => p.name);
    expect(names({ ga4MeasurementId: "G-ABC123", posthogKey: "phc_abc123", clarityProjectId: "abc123def" })).toEqual([
      "ga4",
      "posthog",
      "clarity",
    ]);
    expect(names({ ga4MeasurementId: "G-1\"><script>", clarityProjectId: "x/../y", posthogKey: "nope" })).toEqual([]);
    expect(names({ posthogKey: "phc_abc123", posthogHost: "http://insecure.example" })).toEqual([]);
  });
});

describe("real providers before and after consent", () => {
  beforeEach(() => {
    document.head.innerHTML = "";
    const w = window as unknown as Record<string, unknown>;
    delete w.dataLayer;
    delete w.gtag;
    delete w.clarity;
  });
  afterEach(() => vi.restoreAllMocks());

  it("inject no script and touch no global before consent; load after accept", async () => {
    const posthog = { init: vi.fn(), capture: vi.fn(), identify: vi.fn() } as unknown as PostHog;
    const load = vi.fn(async () => posthog);
    const consent = createConsentStore();
    const analytics = createAnalytics({
      providers: [ga4Provider("G-TEST1234"), posthogProvider({ apiKey: "phc_test", load }), clarityProvider("clartest")],
      consent,
    });
    analytics.page("/en/");

    expect(scripts()).toEqual([]);
    expect(load).not.toHaveBeenCalled();
    expect("dataLayer" in window || "clarity" in window).toBe(false);
    expect(document.cookie).toBe("");

    consent.acceptAll();
    expect(scripts()).toEqual([
      "https://www.googletagmanager.com/gtag/js?id=G-TEST1234",
      "https://www.clarity.ms/tag/clartest",
    ]);
    await vi.waitFor(() => expect(posthog.capture).toHaveBeenCalledWith("$pageview", expect.anything()));
    expect(posthog.init).toHaveBeenCalledWith("phc_test", expect.objectContaining({ autocapture: false }));

    // Consent Mode v2: defaults denied first, then analytics granted.
    const dataLayer = (window as unknown as { dataLayer: IArguments[] }).dataLayer.map((a) => [...a]);
    expect(dataLayer[0]).toEqual(["consent", "default", expect.objectContaining({ analytics_storage: "denied", ad_storage: "denied" })]);
    expect(dataLayer).toContainEqual(["consent", "update", { analytics_storage: "granted" }]);
    const clarityQueue = (window as unknown as { clarity: { q: unknown[][] } }).clarity.q;
    expect(clarityQueue).toContainEqual(["consentv2", { ad_Storage: "denied", analytics_Storage: "granted" }]);
  });

  it("load nothing after reject", () => {
    const load = vi.fn();
    const consent = createConsentStore();
    createAnalytics({
      providers: [ga4Provider("G-TEST1234"), posthogProvider({ apiKey: "phc_test", load }), clarityProvider("clartest")],
      consent,
    }).page("/en/");
    consent.rejectAll();
    expect(scripts()).toEqual([]);
    expect(load).not.toHaveBeenCalled();
  });
});

describe("session replay masking (set in code, not only in the provider dashboards)", () => {
  afterEach(() => document.documentElement.removeAttribute("data-clarity-mask"));

  async function grantedPostHog(options: { maskAllText?: boolean } = {}) {
    const posthog = { init: vi.fn(), capture: vi.fn() } as unknown as PostHog;
    const consent = createConsentStore();
    createAnalytics({ providers: [posthogProvider({ apiKey: "phc_test", load: async () => posthog, ...options })], consent });
    consent.acceptAll();
    await vi.waitFor(() => expect(posthog.init).toHaveBeenCalled());
    return vi.mocked(posthog.init).mock.calls[0]![1];
  }

  it("PostHog masks every input and all page text by default", async () => {
    const settings = await grantedPostHog();
    expect(settings?.session_recording).toMatchObject({ maskAllInputs: true, maskTextSelector: "*" });
  });

  it("PostHog keeps text readable only when asked (inputs stay masked)", async () => {
    const settings = await grantedPostHog({ maskAllText: false });
    expect(settings?.session_recording).toMatchObject({ maskAllInputs: true });
    expect(settings?.session_recording?.maskTextSelector).toBeUndefined();
  });

  it("Clarity masks the whole page after consent by default, not before", () => {
    const consent = createConsentStore();
    createAnalytics({ providers: [clarityProvider("clartest")], consent });
    expect(document.documentElement.hasAttribute("data-clarity-mask")).toBe(false);
    consent.acceptAll();
    expect(document.documentElement.getAttribute("data-clarity-mask")).toBe("true");
  });

  it("Clarity leaves text unmasked only when asked", () => {
    const consent = createConsentStore();
    createAnalytics({ providers: [clarityProvider("clartest", { maskAllText: false })], consent });
    consent.acceptAll();
    expect(document.documentElement.hasAttribute("data-clarity-mask")).toBe(false);
  });
});
