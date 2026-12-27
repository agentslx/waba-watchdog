// Landing catalogs (shared/i18n/messages/landing). Build time only: islands import
// ./translator.ts and receive just their catalog section as props.
import en from "@saas-template/i18n/messages/landing/en.json" with { type: "json" };
import es419 from "@saas-template/i18n/messages/landing/es-419.json" with { type: "json" };
import id from "@saas-template/i18n/messages/landing/id.json" with { type: "json" };
import ptBR from "@saas-template/i18n/messages/landing/pt-BR.json" with { type: "json" };
import vi from "@saas-template/i18n/messages/landing/vi.json" with { type: "json" };
import zhCN from "@saas-template/i18n/messages/landing/zh-CN.json" with { type: "json" };
import { APP_LOCALES, type AppLocale, DEFAULT_LOCALE } from "@saas-template/i18n/locales";
import { createTranslator, type Translator } from "./translator.ts";

export type { MessageKey, MessageValues, Translator } from "./translator.ts";
export { createTranslator };

/** Shape of the landing catalog. en is the source of truth. */
export type LandingMessages = typeof en;

export const LANDING_LOCALES = APP_LOCALES;
export type LandingLocale = AppLocale;
export { DEFAULT_LOCALE };

export const LANDING_MESSAGES: Record<LandingLocale, LandingMessages> = {
  en,
  "es-419": es419,
  "pt-BR": ptBR,
  id,
  "zh-CN": zhCN,
  vi,
};

export function getTranslator(locale: LandingLocale): Translator<LandingMessages> {
  return createTranslator(LANDING_MESSAGES[locale], locale);
}

/** Path of the landing home page for a locale (en lives at the root). */
export function homePath(locale: LandingLocale): string {
  return locale === DEFAULT_LOCALE ? "/" : `/${locale}/`;
}
