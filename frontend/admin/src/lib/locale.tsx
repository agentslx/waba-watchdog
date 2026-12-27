import type { AdminLocale } from "@saas-template/i18n";
import { createContext, useContext } from "react";

export interface LocaleState {
  locale: AdminLocale;
  setLocale(locale: AdminLocale): void;
}

export const LocaleContext = createContext<LocaleState | null>(null);

export function useLocale(): LocaleState {
  const state = useContext(LocaleContext);
  if (!state) throw new Error("useLocale must be used inside <LocaleContext>");
  return state;
}
