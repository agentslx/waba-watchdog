// Numbers shown in the hero and proof sections, derived from the rate sample so
// copy and calculator never disagree.
import type { LandingLocale, LandingMessages, Translator } from "./i18n.ts";
import { getMarket, type MarketRate } from "./rates.ts";
import { moneyAtRisk } from "./roi.ts";

export { multiple, usd } from "./format.ts";

/** Volume used in every worked example (hero Alert, proof card, calculator default). */
export const EXAMPLE_VOLUME = 50_000;
/** Market of the worked example: Brazil has the widest gap among the launch markets. */
export const EXAMPLE_MARKET = "BR";
/** Template name in the hero Alert. Data, not UI text. */
export const EXAMPLE_TEMPLATE = "order_shipped_v2";

/** Localized name of a Market: country names from Intl, Meta groups from the catalog. */
export function marketName(locale: LandingLocale, market: MarketRate, t: Translator<LandingMessages>): string {
  if (market.group) return t(`markets.${market.group}`);
  return new Intl.DisplayNames([locale], { type: "region" }).of(market.country!) ?? market.country!;
}

export function exampleRisk() {
  return moneyAtRisk(EXAMPLE_VOLUME, getMarket(EXAMPLE_MARKET));
}
