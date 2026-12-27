// Links and ids shared by the Plan badge, banners, Plan page and pricing page.
import { DEFAULT_LOCALE } from "@saas-template/i18n";
import { type FeatureId, PLANS } from "@saas-template/plans";
import { config } from "./config";

/** In-app pricing and checkout (locale-aware `Link` href). */
export const PRICING_PATH = "/plan/pricing";

const sitePath = (locale: string) => (locale === DEFAULT_LOCALE ? "/" : `/${locale}/`);

/** Contact page of the landing site ("Contact sales" for Scale and Enterprise). */
export function contactUrl(locale: string, siteUrl = config.siteUrl): string {
  return `${siteUrl}${sitePath(locale)}contact/`;
}

const KNOWN_FEATURES = new Set<string>(PLANS.flatMap((p) => p.features));

/** API feature ids (snake_case) as catalog FeatureIds; unknown ids are dropped. */
export function featureIds(apiIds: readonly string[]): FeatureId[] {
  return apiIds
    .map((id) => id.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase()))
    .filter((id): id is FeatureId => KNOWN_FEATURES.has(id));
}
