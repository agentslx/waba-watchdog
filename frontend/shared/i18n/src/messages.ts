import en from "../messages/app/en.json" with { type: "json" };
import es419 from "../messages/app/es-419.json" with { type: "json" };
import id from "../messages/app/id.json" with { type: "json" };
import ptBR from "../messages/app/pt-BR.json" with { type: "json" };
import vi from "../messages/app/vi.json" with { type: "json" };
import zhCN from "../messages/app/zh-CN.json" with { type: "json" };
import type { AppLocale } from "./locales.ts";

/** Shape of the customer app catalog. en is the source of truth. */
export type AppMessages = typeof en;

export const APP_MESSAGES: Record<AppLocale, AppMessages> = {
  en,
  "es-419": es419,
  "pt-BR": ptBR,
  id,
  "zh-CN": zhCN,
  vi,
};
