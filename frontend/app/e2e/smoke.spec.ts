import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

// `nav`: the nav item marked current (pages below a section keep their parent's item).
const PAGES = [
  { path: "", section: "dashboard", nav: "dashboard" },
  { path: "alerts/", section: "alerts", nav: "alerts" },
  { path: "alerts/view/", section: "alertDetail", nav: "alerts" },
  { path: "alerts/channels/", section: "alertChannels", nav: "alerts" },
  { path: "alerts/channels/action-webhook/", section: "actionWebhookGuide", nav: "alerts" },
  { path: "templates/", section: "templates", nav: "templates" },
  { path: "templates/lint/", section: "lint", nav: "templates" },
  { path: "templates/view/", section: "templateDetail", nav: "templates" },
  { path: "templates/appeal/", section: "appealPack", nav: "templates" },
  { path: "spend/", section: "spend", nav: "spend" },
  { path: "spend/reconciliation/", section: "bspReconciliation", nav: "spend" },
  { path: "plan/", section: "plan", nav: "plan" },
  { path: "plan/pricing/", section: "pricing", nav: "plan" },
  { path: "settings/", section: "settings", nav: "settings" },
  { path: "profile/", section: "profile", nav: null },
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
      // One full page load per app page: more than the default 30 s on a loaded machine.
      test.setTimeout(120_000);
      for (const { path, section, nav: navKey } of PAGES) {
        await page.goto(`/${locale}/${path}`);
        await expect(page.locator("html")).toHaveAttribute("lang", locale);
        await expect(page.locator("html")).toHaveAttribute("dir", "ltr");
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(m[section].title);
        const current = navKey
          ? page.getByRole("navigation", { name: m.nav.label }).getByRole("link", { name: m.nav[navKey], exact: true })
          : page.getByRole("link", { name: new RegExp(m.nav.profile) });
        await expect(current).toHaveAttribute("aria-current", "page");
        await expectNoHorizontalScroll(page);
      }
    });

    test("navigation links lead to the translated pages", async ({ page }) => {
      await page.goto(`/${locale}/`);
      const nav = page.getByRole("navigation", { name: m.nav.label });
      await nav.getByRole("link", { name: m.nav.templates }).click();
      await expect(page).toHaveURL(`/${locale}/templates/`);
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.templates.title);
    });
  });
}

test("language switcher on the Profile page keeps the page and switches the locale", async ({ page }) => {
  await page.goto("/en/profile/");
  await page.getByRole("combobox", { name: APP_MESSAGES.en.languageSwitcher.label }).selectOption("pt-BR");
  await expect(page).toHaveURL("/pt-BR/profile/");
  await expect(page.locator("html")).toHaveAttribute("lang", "pt-BR");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES["pt-BR"].profile.title);

  await page.getByRole("combobox", { name: APP_MESSAGES["pt-BR"].languageSwitcher.label }).selectOption("zh-CN");
  await expect(page).toHaveURL("/zh-CN/profile/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES["zh-CN"].profile.title);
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

  test("the drawer takes focus, keeps Tab inside, closes on Escape and has the Profile entry", async ({ page }) => {
    const m = APP_MESSAGES.en;
    await page.goto("/en/");
    const menu = page.getByRole("button", { name: m.common.openNavigation });
    await menu.click();
    const drawer = page.getByRole("dialog", { name: m.nav.label });
    await expect(drawer).toBeVisible();
    await expect(drawer.getByRole("button", { name: m.common.closeNavigation })).toBeFocused();
    const profile = drawer.getByRole("link", { name: new RegExp(m.nav.profile) });
    await expect(profile).toBeVisible();
    // Shift+Tab from the first control wraps to the last one (the Profile entry), Tab wraps back.
    await page.keyboard.press("Shift+Tab");
    await expect(profile).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(drawer.getByRole("button", { name: m.common.closeNavigation })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(drawer).toBeHidden();
    await expect(menu).toBeFocused();
  });
});
