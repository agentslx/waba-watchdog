import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

// `nav`: the nav item marked current (pages below a section keep their parent's item).
const PAGES = [
  { path: "", section: "dashboard", nav: "dashboard" },
  { path: "alerts/", section: "alerts", nav: "alerts" },
  { path: "templates/", section: "templates", nav: "templates" },
  { path: "plan/", section: "plan", nav: "plan" },
  { path: "plan/pricing/", section: "pricing", nav: "plan" },
  { path: "settings/", section: "settings", nav: "settings" },
] as const;

// App pages need a signed-in, onboarded user (dev auth + mocked API).
test.beforeEach(async ({ signIn }) => {
  await signIn("owner@acme.example");
});

async function expectNoHorizontalScroll(page: Page) {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
}

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test.describe(`locale ${locale}`, () => {
    test("every page renders translated", async ({ page }) => {
      for (const { path, section, nav: navKey } of PAGES) {
        await page.goto(`/${locale}/${path}`);
        await expect(page.locator("html")).toHaveAttribute("lang", locale);
        await expect(page.locator("html")).toHaveAttribute("dir", "ltr");
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(m[section].title);
        const nav = page.getByRole("navigation", { name: m.nav.label });
        await expect(nav.getByRole("link", { name: m.nav[navKey], exact: true })).toHaveAttribute("aria-current", "page");
        await expectNoHorizontalScroll(page);
      }
    });

    test("navigation links lead to the translated pages", async ({ page }) => {
      await page.goto(`/${locale}/`);
      const nav = page.getByRole("navigation", { name: m.nav.label });
      await nav.getByRole("link", { name: m.nav.templates }).click();
      await expect(page).toHaveURL(`/${locale}/templates/`);
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.templates.title);
      // Never-translated Category names stay as is.
      await expect(page.getByText("Utility", { exact: true })).toBeVisible();
    });
  });
}

test("language switcher keeps the page and switches the locale", async ({ page }) => {
  await page.goto("/en/alerts/");
  await page.getByRole("combobox", { name: APP_MESSAGES.en.languageSwitcher.label }).selectOption("pt-BR");
  await expect(page).toHaveURL("/pt-BR/alerts/");
  await expect(page.locator("html")).toHaveAttribute("lang", "pt-BR");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES["pt-BR"].alerts.title);

  await page.getByRole("combobox", { name: APP_MESSAGES["pt-BR"].languageSwitcher.label }).selectOption("zh-CN");
  await expect(page).toHaveURL("/zh-CN/alerts/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES["zh-CN"].alerts.title);
});

test.describe("root", () => {
  test.use({ locale: "es-MX" });

  test("redirects to the best launch locale for the browser", async ({ page }) => {
    await page.goto("/");
    await expect(page).toHaveURL("/es-419/");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES["es-419"].dashboard.title);
  });
});

test("layout mirrors cleanly right-to-left", async ({ page }) => {
  await page.goto("/en/");
  await page.evaluate(() => (document.documentElement.dir = "rtl"));
  const viewport = page.viewportSize()!;
  const nav = await page.locator("#app-nav").boundingBox();
  const main = await page.locator("#main").boundingBox();
  // Navigation rail sits on the right edge, content to its left without overlap.
  expect(Math.round(nav!.x + nav!.width)).toBe(viewport.width);
  expect(main!.x + main!.width).toBeLessThanOrEqual(nav!.x + 1);
  await expectNoHorizontalScroll(page);
});

test.describe("small screen", () => {
  test.use({ viewport: { width: 375, height: 740 } });

  test("navigation opens from the header and fits the screen", async ({ page }) => {
    const m = APP_MESSAGES.vi;
    await page.goto("/vi/");
    await expect(page.getByRole("navigation", { name: m.nav.label })).toBeHidden();
    await page.getByRole("button", { name: m.common.openNavigation }).click();
    await page.getByRole("link", { name: m.nav.settings }).click();
    await expect(page).toHaveURL("/vi/settings/");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.settings.title);
    await expectNoHorizontalScroll(page);
  });
});
