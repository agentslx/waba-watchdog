// Links and ids shared by the Plan badge, trial banner and Plan page.
import { DEFAULT_LOCALE } from "@waba/i18n";
import { type FeatureId, PLANS } from "@waba/plans";
import { config } from "./config";

/**
 * Pricing section of the landing site (en at `/`, others at `/<locale>/`).
 * Ticket 10 replaces it with the in-app checkout.
 */
export function pricingUrl(locale: string, siteUrl = config.siteUrl): string {
  const path = locale === DEFAULT_LOCALE ? "/" : `/${locale}/`;
  return `${siteUrl}${path}#pricing`;
}

const KNOWN_FEATURES = new Set<string>(PLANS.flatMap((p) => p.features));

/** API feature ids (snake_case) as catalog FeatureIds; unknown ids are dropped. */
export function featureIds(apiIds: readonly string[]): FeatureId[] {
  return apiIds
    .map((id) => id.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase()))
    .filter((id): id is FeatureId => KNOWN_FEATURES.has(id));
}
