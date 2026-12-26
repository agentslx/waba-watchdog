// Renders public/og.png (1200x630 Open Graph image) with Playwright.
// Run: node scripts/og-image.mjs. Language neutral on purpose: one image for all locales.
// Colors mirror shared/ui tokens (nav, primary, danger) since this page has no Tailwind.
import { chromium } from "@playwright/test";

const html = `<!doctype html><html><head><style>
  body { margin: 0; width: 1200px; height: 630px; background: #0f172a; color: #fff;
    font-family: "IBM Plex Sans", system-ui, sans-serif; display: flex; flex-direction: column;
    justify-content: center; padding: 0 96px; box-sizing: border-box; }
  .brand { display: flex; align-items: center; gap: 20px; font-size: 44px; font-weight: 600; }
  .row { margin-top: 64px; display: flex; align-items: center; gap: 28px; font-size: 56px; font-weight: 600; }
  .pill { padding: 12px 28px; border-radius: 8px; }
  .u { background: #f0fdf4; color: #15803d; }
  .m { background: #fef2f2; color: #b91c1c; }
  .arrow { color: #cbd5e1; }
</style></head><body>
  <div class="brand">
    <svg viewBox="0 0 32 32" width="72" height="72"><path fill="#2563eb" d="M16 2.5 4.5 7v8.2c0 7 4.9 12.6 11.5 14.3 6.6-1.7 11.5-7.3 11.5-14.3V7L16 2.5Z"/><path fill="none" stroke="#fff" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" d="m10.5 16.2 3.8 3.8 7.4-7.6"/></svg>
    WABA Watchdog
  </div>
  <div class="row"><span class="pill u">Utility</span><span class="arrow">→</span><span class="pill m">Marketing</span></div>
</body></html>`;

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1200, height: 630 } });
await page.setContent(html);
await page.screenshot({ path: new URL("../public/og.png", import.meta.url).pathname });
await browser.close();
