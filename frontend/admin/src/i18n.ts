// react-i18next over the shared admin catalogs (`@saas-template/i18n` messages/admin,
// en + vi). Messages use ICU syntax like the app and landing (i18next-icu).
// The chosen language is kept in localStorage; first visit follows the browser.
import { ADMIN_LOCALES, ADMIN_MESSAGES, type AdminLocale, matchLocale } from "@saas-template/i18n";
import i18next, { type i18n } from "i18next";
import ICU from "i18next-icu";
import { initReactI18next } from "react-i18next";

export const LOCALE_STORAGE_KEY = "saas_template.adminLocale";

export function initialLocale(): AdminLocale {
  try {
    const saved = window.localStorage.getItem(LOCALE_STORAGE_KEY);
    const match = ADMIN_LOCALES.find((l) => l === saved);
    if (match) return match;
  } catch {
    // Storage blocked: fall back to the browser languages.
  }
  return matchLocale(typeof navigator === "undefined" ? [] : navigator.languages, ADMIN_LOCALES);
}

export function saveLocale(locale: AdminLocale) {
  try {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  } catch {
    // Not saved; the choice still applies until reload.
  }
}

/** A fresh i18next instance (one per app root; tests make their own). */
export function createI18n(locale: AdminLocale): i18n {
  const instance = i18next.createInstance();
  void instance
    .use(ICU)
    .use(initReactI18next)
    .init({
      lng: locale,
      fallbackLng: "en",
      supportedLngs: [...ADMIN_LOCALES],
      resources: Object.fromEntries(ADMIN_LOCALES.map((l) => [l, { translation: ADMIN_MESSAGES[l] }])),
      interpolation: { escapeValue: false },
      returnNull: false,
      initAsync: false,
    });
  return instance;
}
