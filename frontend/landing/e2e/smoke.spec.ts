import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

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
  expect(xml).toContain("/pt-BR/privacy/");
});

// Info and legal pages (ticket 14): same slugs as ALL_PAGES in src/lib/links.ts.
const INFO_PAGES = ["about", "contact"] as const;
const LEGAL_PAGES = ["terms", "privacy", "refund", "cookies", "dpa", "acceptable-use", "subprocessors"] as const;

for (const locale of LOCALES) {
  test.describe(`${locale} info and legal pages`, () => {
    for (const slug of [...INFO_PAGES, ...LEGAL_PAGES]) {
      test(`${slug} renders`, async ({ page }) => {
        const res = await page.goto(`${pathFor(locale)}${slug}/`);
        expect(res?.status()).toBe(200);
        await expect(page.locator("html")).toHaveAttribute("lang", locale);
        await expect(page.locator("h1")).toBeVisible();
        await expect(page).toHaveTitle(/WABA Watchdog/);
        await expect(page.locator('link[rel="canonical"]')).toHaveAttribute("href", new RegExp(`${pathFor(locale)}${slug}/$`));
        if ((LEGAL_PAGES as readonly string[]).includes(slug)) {
          await expect(page.getByTestId("last-updated")).toHaveAttribute("datetime", /^\d{4}-\d{2}-\d{2}$/);
          await expect(page.locator("article section h2")).not.toHaveCount(0);
          // Translations point to the English version, which governs.
          await expect(page.getByTestId("governing-version")).toHaveCount(locale === "en" ? 0 : 1);
        }
      });
    }

    test("footer links resolve", async ({ page, request }) => {
      await page.goto(`${pathFor(locale)}terms/`);
      const hrefs = await page.locator("footer a").evaluateAll((as) => as.map((a) => a.getAttribute("href") ?? ""));
      const internal = [...new Set(hrefs.map((h) => h.split("#")[0]!).filter((h) => h.startsWith("/")))];
      expect(internal.length).toBeGreaterThanOrEqual(10);
      for (const href of internal) expect((await request.get(href)).status(), href).toBe(200);
    });

    test("legal page fits a 390px phone without horizontal scroll", async ({ page }) => {
      await page.setViewportSize({ width: 390, height: 844 });
      await page.goto(`${pathFor(locale)}subprocessors/`);
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
      expect(overflow).toBeLessThanOrEqual(0);
    });
  });
}

test("subprocessor and cookie tables list the stack", async ({ page }) => {
  await page.goto("/subprocessors/");
  const table = page.getByTestId("subprocessor-table");
  for (const name of ["Amazon Web Services", "Amazon SES", "Cloudflare", "Paddle", "Sentry", "Google Analytics", "PostHog", "Clarity"]) {
    await expect(table).toContainText(name);
  }
  await page.goto("/cookies/");
  for (const name of ["waba_refresh", "_ga", "ph_", "_clck"]) await expect(page.getByTestId("cookie-table")).toContainText(name);
});

test("language switcher keeps the current info page", async ({ page }) => {
  await page.goto("/privacy/");
  await expect(page.locator('[data-language-switcher] a[hreflang="pt-BR"]')).toHaveAttribute("href", "/pt-BR/privacy/");
});

test("404 page is localized from the URL prefix", async ({ page }) => {
  for (const locale of LOCALES) {
    const res = await page.goto(`${pathFor(locale)}no-such-page/`);
    expect(res?.status()).toBe(404);
    await expect(page.locator("html")).toHaveAttribute("lang", locale);
    await expect(page.locator(`[data-not-found="${locale}"] h1`)).toBeVisible();
    await expect(page.locator("[data-not-found] h1:visible")).toHaveCount(1);
  }
});
