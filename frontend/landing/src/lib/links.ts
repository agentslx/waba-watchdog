// Outbound links from the landing site. App routes come from ticket 07 (sign-up,
// sign-in); info and legal pages from ticket 14. Domains are Pages subdomains until
// a domain is bought (ticket 18); override with PUBLIC_APP_URL at build time.
import { homePath, type LandingLocale, type LandingMessages, type MessageKey } from "./i18n.ts";

const APP_URL = (import.meta.env.PUBLIC_APP_URL ?? "https://waba-watchdog-app.pages.dev").replace(/\/$/, "");

export const signUpUrl = (locale: LandingLocale) => `${APP_URL}/${locale}/sign-up/`;
export const signInUrl = (locale: LandingLocale) => `${APP_URL}/${locale}/sign-in/`;

/** Info and legal pages, in footer order. Slugs are the URL paths under the locale prefix. */
export const INFO_PAGES = ["about", "contact"] as const;
export const LEGAL_PAGES = [
  "terms",
  "privacy",
  "refund",
  "cookies",
  "dpa",
  "acceptable-use",
  "subprocessors",
] as const;
export type InfoPage = (typeof INFO_PAGES)[number] | (typeof LEGAL_PAGES)[number];
export const ALL_PAGES: readonly InfoPage[] = [...INFO_PAGES, ...LEGAL_PAGES];

export const pageUrl = (locale: LandingLocale, page: InfoPage) => `${homePath(locale)}${page}/`;

const LABEL: Record<InfoPage, MessageKey<LandingMessages>> = {
  about: "footer.about",
  contact: "footer.contact",
  terms: "footer.terms",
  privacy: "footer.privacy",
  refund: "footer.refund",
  cookies: "footer.cookies",
  dpa: "footer.dpa",
  "acceptable-use": "footer.acceptableUse",
  subprocessors: "footer.subprocessors",
};

/** Catalog key of a page's short name (footer, related links). */
export const pageLabel = (page: InfoPage) => LABEL[page];
