import react from "@astrojs/react";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "astro/config";

// Launch locales, same list as APP_LOCALES in @saas-template/i18n (en served at "/").
const LOCALES = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"];

// Public origin of the landing site, used for canonical, hreflang, OG and sitemap URLs.
// Until a domain is bought this is the Cloudflare Pages subdomain (ticket 18).
const SITE = process.env.PUBLIC_SITE_URL ?? "https://saas-template.pages.dev";

export default defineConfig({
  site: SITE,
  output: "static",
  trailingSlash: "always",
  build: { format: "directory", inlineStylesheets: "always" },
  i18n: {
    locales: LOCALES,
    defaultLocale: "en",
    routing: { prefixDefaultLocale: false },
  },
  // sitemap.xml and robots.txt are endpoints in src/pages.
  integrations: [react()],
  vite: { plugins: [tailwindcss()] },
});
