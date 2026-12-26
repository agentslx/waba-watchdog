import { expect, type Page, test } from "@playwright/test";

// Landing smoke per locale on the static build. Copy differs per locale, so the
// checks use structure (ids, test ids, roles) and digits, never translated text.
const LOCALES = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"] as const;
const pathFor = (locale: string) => (locale === "en" ? "/" : `/${locale}/`);
const digits = (s: string | null) => (s ?? "").replace(/\D/g, "");

/** Islands hydrate when visible; wait until Astro drops the `ssr` marker. */
async function hydrated(page: Page, component: string) {
  const island = page.locator(`astro-island[component-url*="${component}"]`);
  await island.scrollIntoViewIfNeeded();
  await expect(island).not.toHaveAttribute("ssr", /.*/);
  return island;
}

for (const locale of LOCALES) {
  test.describe(locale, () => {
    test("renders the page with locale meta and hreflang", async ({ page }) => {
      await page.goto(pathFor(locale));
      await expect(page.locator("html")).toHaveAttribute("lang", locale);
      await expect(page.locator("h1")).toBeVisible();
      await expect(page).toHaveTitle(/WABA Watchdog/);
      await expect(page.locator('meta[name="description"]')).toHaveAttribute("content", /.+/);
      await expect(page.locator('meta[property="og:image"]')).toHaveAttribute("content", /og\.png$/);
      await expect(page.locator('link[rel="alternate"][hreflang]')).toHaveCount(LOCALES.length + 1);
      for (const id of ["problem", "proof", "how-it-works", "features", "roi", "pricing", "faq"]) {
        await expect(page.locator(`section#${id} h2`)).toBeVisible();
      }
      await expect(page.locator("footer a")).not.toHaveCount(0);
    });

    test("pricing toggle switches between monthly and annual prices", async ({ page }) => {
      await page.goto(pathFor(locale));
      const island = await hydrated(page, "PricingTable");
      const price = island.getByTestId("price-pro");
      await expect(price).toHaveText(/49/);
      await island.locator('input[value="annual"]').check({ force: true });
      // $490 a year = $40.83 per month, billed as one $490 payment.
      await expect(price).toHaveText(/40[.,]83/);
      expect(digits(await island.getByTestId("billing-pro").textContent())).toContain("490");
      await island.locator('input[value="monthly"]').check({ force: true });
      await expect(price).toHaveText(/49/);
      await expect(island.locator('[data-plan="pro"]')).toBeVisible();
      await expect(page.getByTestId("regional-note")).toContainText(/50/);
    });

    test("ROI calculator multiplies volume by the Marketing vs Utility gap", async ({ page }) => {
      await page.goto(pathFor(locale));
      const island = await hydrated(page, "RoiCalculator");
      await island.locator("select").selectOption("BR");
      const volume = island.locator('input[inputmode="numeric"]');
      await volume.fill("50000");
      // Brazil: (0.0625 - 0.0068) x 50,000 = $2,785 per month, $33,420 per year.
      await expect.poll(async () => digits(await island.getByTestId("roi-monthly").textContent())).toBe("2785");
      expect(digits(await island.getByTestId("roi-yearly").textContent())).toBe("33420");
      await volume.fill("");
      await expect(island.getByRole("alert")).toBeVisible();
      await volume.fill("100000");
      await expect.poll(async () => digits(await island.getByTestId("roi-monthly").textContent())).toBe("5570");
    });

    test("fits a 390px phone without horizontal scroll", async ({ page }) => {
      await page.setViewportSize({ width: 390, height: 844 });
      await page.goto(pathFor(locale));
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
      expect(overflow).toBeLessThanOrEqual(0);
    });
  });
}

test("language switcher links every locale", async ({ page }) => {
  await page.goto("/");
  await page.locator("[data-language-switcher] summary").click();
  for (const locale of LOCALES) {
    await expect(page.locator(`[data-language-switcher] a[hreflang="${locale}"]`)).toHaveAttribute("href", pathFor(locale));
  }
  await page.locator('[data-language-switcher] a[hreflang="vi"]').click();
  await expect(page).toHaveURL(/\/vi\/$/);
  await expect(page.locator("html")).toHaveAttribute("lang", "vi");
});

test("sitemap lists every locale with hreflang alternates", async ({ request }) => {
  const res = await request.get("/sitemap.xml");
  expect(res.ok()).toBe(true);
  const xml = await res.text();
  for (const locale of LOCALES) expect(xml).toContain(`hreflang="${locale}"`);
  expect((await request.get("/robots.txt")).ok()).toBe(true);
});
