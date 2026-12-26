// Sample of Meta's WhatsApp Business Platform USD list rates per delivered message,
// effective 2026-10-01 (file "USD list rates" on the pricing page below).
// Used by the proof section and the ROI calculator. Estimates only: volume tiers
// for Utility are ignored and local-currency billing (INR, BRL, ...) differs.
import type { AppLocale } from "@waba/i18n";
import type { CategoryRates } from "./roi.ts";

export const RATE_CARD_SOURCE_URL = "https://developers.facebook.com/docs/whatsapp/pricing";
export const RATE_CARD_EFFECTIVE = "2026-10-01";

/**
 * A Market is an ISO 3166-1 country (name comes from Intl.DisplayNames) or a Meta
 * country group (name comes from the catalog key `markets.<id>`).
 */
export type MarketGroup = "northAmerica" | "restOfAsiaPacific";

export interface MarketRate extends CategoryRates {
  id: string;
  /** ISO country code, or undefined for a Meta country group. */
  country?: string;
  group?: MarketGroup;
}

export const MARKET_RATES: readonly MarketRate[] = [
  { id: "north-america", group: "northAmerica", marketingUsd: 0.025, utilityUsd: 0.0034 },
  { id: "BR", country: "BR", marketingUsd: 0.0625, utilityUsd: 0.0068 },
  { id: "MX", country: "MX", marketingUsd: 0.0397, utilityUsd: 0.0085 },
  { id: "CO", country: "CO", marketingUsd: 0.0125, utilityUsd: 0.0008 },
  { id: "AR", country: "AR", marketingUsd: 0.0618, utilityUsd: 0.026 },
  { id: "GB", country: "GB", marketingUsd: 0.0635, utilityUsd: 0.022 },
  { id: "DE", country: "DE", marketingUsd: 0.1365, utilityUsd: 0.055 },
  { id: "ES", country: "ES", marketingUsd: 0.0707, utilityUsd: 0.02 },
  { id: "SA", country: "SA", marketingUsd: 0.0576, utilityUsd: 0.0107 },
  { id: "AE", country: "AE", marketingUsd: 0.0576, utilityUsd: 0.0157 },
  { id: "IN", country: "IN", marketingUsd: 0.0118, utilityUsd: 0.0014 },
  { id: "ID", country: "ID", marketingUsd: 0.0411, utilityUsd: 0.025 },
  { id: "MY", country: "MY", marketingUsd: 0.086, utilityUsd: 0.014 },
  { id: "rest-of-apac", group: "restOfAsiaPacific", marketingUsd: 0.0842, utilityUsd: 0.0113 },
];

/** Market preselected in the ROI calculator for each page locale. */
export const DEFAULT_MARKET: Record<AppLocale, string> = {
  en: "north-america",
  "es-419": "MX",
  "pt-BR": "BR",
  id: "ID",
  "zh-CN": "rest-of-apac",
  vi: "rest-of-apac",
};

/** Markets highlighted in the proof section. */
export const PROOF_MARKETS = ["BR", "north-america", "IN"] as const;

export function getMarket(id: string): MarketRate {
  const market = MARKET_RATES.find((m) => m.id === id);
  if (!market) throw new Error(`unknown market ${id}`);
  return market;
}
