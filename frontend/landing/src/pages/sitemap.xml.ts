// sitemap.xml with hreflang alternates for every locale (Google's xhtml:link form).
// Hand-written because @astrojs/sitemap rejects region subtags like "es-419".
import type { APIRoute } from "astro";
import { homePath, LANDING_LOCALES } from "../lib/i18n.ts";
import { ALL_PAGES } from "../lib/links.ts";

/** Paths (without locale prefix) of indexable pages: home plus info and legal pages. */
const PAGES = ["", ...ALL_PAGES.map((page) => `${page}/`)];

export const GET: APIRoute = ({ site }) => {
  const url = (locale: (typeof LANDING_LOCALES)[number], path: string) =>
    new URL(`${homePath(locale)}${path}`, site).href;
  const entries = PAGES.flatMap((path) =>
    LANDING_LOCALES.map((locale) => {
      const alternates = [
        ...LANDING_LOCALES.map((l) => `<xhtml:link rel="alternate" hreflang="${l}" href="${url(l, path)}"/>`),
        `<xhtml:link rel="alternate" hreflang="x-default" href="${url("en", path)}"/>`,
      ].join("");
      return `<url><loc>${url(locale, path)}</loc>${alternates}</url>`;
    }),
  );
  const body = `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">${entries.join("")}</urlset>\n`;
  return new Response(body, { headers: { "Content-Type": "application/xml; charset=utf-8" } });
};
