// Renders public/og.png (1200x630 Open Graph image) with Playwright.
// Run: node scripts/og-image.mjs. Language neutral on purpose: one image for all locales.
// Colors mirror shared/ui tokens (nav, primary) since this page has no Tailwind.
// Re-run after renaming the product (scripts/init-project.sh): the PNG is not text.
import { chromium } from "@playwright/test";

const html = `<!doctype html><html><head><style>
  body { margin: 0; width: 1200px; height: 630px; background: #0f172a; color: #fff;
    font-family: "IBM Plex Sans", system-ui, sans-serif; display: flex; flex-direction: column;
    justify-content: center; padding: 0 96px; box-sizing: border-box; }
  .brand { display: flex; align-items: center; gap: 20px; font-size: 44px; font-weight: 600; }
  .row { margin-top: 56px; font-size: 64px; font-weight: 600; color: #cbd5e1; }
</style></head><body>
  <div class="brand">
    <svg viewBox="0 0 32 32" width="72" height="72"><path fill="#2563eb" d="M16 2.5 4.5 7v8.2c0 7 4.9 12.6 11.5 14.3 6.6-1.7 11.5-7.3 11.5-14.3V7L16 2.5Z"/><path fill="none" stroke="#fff" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" d="m10.5 16.2 3.8 3.8 7.4-7.6"/></svg>
    SaaS Template
  </div>
  <div class="row">Launch your SaaS faster</div>
</body></html>`;

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1200, height: 630 } });
await page.setContent(html);
await page.screenshot({ path: new URL("../public/og.png", import.meta.url).pathname });
await browser.close();
