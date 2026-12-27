import { MOCK_CODE, MOCK_TOTP_CODE } from "@saas-template/auth/testing";
import { ADMIN_LOCALES, ADMIN_MESSAGES } from "@saas-template/i18n";
import type { Page } from "@playwright/test";
import { LOCALE_STORAGE_KEY } from "../src/i18n";
import { expect, test } from "./fixtures";

async function expectNoHorizontalScroll(page: Page) {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
}

for (const locale of ADMIN_LOCALES) {
  const m = ADMIN_MESSAGES[locale];

  test.describe(`locale ${locale}`, () => {
    test.beforeEach(async ({ api, signIn }) => {
      api.seed("ann@acme.example", { onboarded: false });
      api.seed("ben@agency.example", { language: "vi" });
      await signIn("op@watchdog.example", { locale });
    });

    test("Workspaces: list, search, detail drawer", async ({ page }) => {
      await page.goto("/");
      await expect(page).toHaveURL("/workspaces");
      await expect(page.locator("html")).toHaveAttribute("lang", locale);
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.workspaces.title);
      await expect(page.getByRole("link", { name: m.nav.workspaces })).toHaveAttribute("aria-current", "page");

      const table = page.getByRole("table", { name: m.workspaces.tableLabel });
      await expect(table.getByRole("row")).toHaveCount(3);
      await expect(table.getByText(m.workspaces.onboarding.pending)).toBeVisible();
      await expectNoHorizontalScroll(page);

      await page.getByRole("searchbox", { name: m.workspaces.searchLabel }).fill("ben");
      await expect(table.getByRole("row")).toHaveCount(2);
      await expect(page).toHaveURL("/workspaces?q=ben");

      await table.getByRole("button").first().click();
      const drawer = page.getByRole("dialog", { name: m.workspaces.detail.title });
      await expect(drawer.getByRole("heading", { name: m.workspaces.detail.members })).toBeVisible();
      await expect(drawer.getByText("ben@agency.example").first()).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(drawer).toBeHidden();
    });

    test("Users: list, language, detail drawer", async ({ page }) => {
      await page.goto("/workspaces");
      await page.getByRole("navigation", { name: m.nav.label }).getByRole("link", { name: m.nav.users }).click();
      await expect(page).toHaveURL("/users");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.users.title);
      const table = page.getByRole("table", { name: m.users.tableLabel });
      await expect(table.getByRole("row")).toHaveCount(3);
      await expect(table.getByText(m.users.languageNotSet)).toBeVisible();
      await expect(table.getByText("Tiếng Việt")).toBeVisible();

      await table.getByRole("button").first().click();
      const drawer = page.getByRole("dialog", { name: m.users.detail.title });
      await expect(drawer.getByRole("heading", { name: m.users.detail.memberships })).toBeVisible();
    });

    test("fits a 375px screen", async ({ page }) => {
      await page.setViewportSize({ width: 375, height: 800 });
      for (const path of ["/workspaces", "/users"]) {
        await page.goto(path);
        await expect(page.getByRole("table")).toBeVisible();
        await expectNoHorizontalScroll(page);
      }
    });
  });
}

test("a signed-in user without the admin role is refused", async ({ page, signIn }) => {
  await signIn("ann@acme.example", { admin: false });
  await page.goto("/workspaces");
  await expect(page.getByRole("heading", { name: ADMIN_MESSAGES.en.auth.forbiddenTitle })).toBeVisible();
  await expect(page.getByRole("table")).toHaveCount(0);
});

for (const locale of ADMIN_LOCALES) {
  test(`a signed-out operator signs in with an emailed code and two-step verification (${locale})`, async ({ page, api, context }) => {
    const m = ADMIN_MESSAGES[locale];
    api.seed("ann@acme.example");
    api.auth.seedUser("op@watchdog.example", ["admin"], { totp: true });
    await context.addInitScript(([key, lang]) => window.localStorage.setItem(key, lang), [LOCALE_STORAGE_KEY, locale] as const);
    await page.goto("/users");
    await expect(page.getByRole("heading", { name: m.auth.signInTitle })).toBeVisible();
    await page.getByLabel(m.auth.emailLabel).fill("op@watchdog.example");
    await page.getByRole("button", { name: m.auth.sendCode }).click();
    const code = page.getByLabel(m.auth.codeLabel, { exact: true });
    await code.fill("000000");
    await expect(page.getByRole("alert").filter({ hasText: m.errors.invalid_code })).toBeVisible();
    await code.fill(MOCK_CODE);
    await expect(page.getByRole("heading", { name: m.mfa.challengeTitle })).toBeVisible();
    await page.getByLabel(m.mfa.codeLabel, { exact: true }).fill(MOCK_TOTP_CODE);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.users.title);
    expect(api.auth.sent).toEqual([{ email: "op@watchdog.example", locale }]);

    // The session survives a reload (refresh cookie); sign-out ends it.
    await page.reload();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.users.title);
    await page.getByRole("link", { name: new RegExp(m.nav.profile) }).click();
    await page.getByRole("button", { name: m.auth.signOut }).click();
    await expect(page.getByRole("heading", { name: m.auth.signInTitle })).toBeVisible();
    expect(api.auth.signedInEmail).toBeNull();
  });
}

test("the Profile page changes the language; the header holds no controls", async ({ page, signIn }) => {
  await signIn("op@watchdog.example");
  await page.goto("/workspaces");
  await expect(page.getByRole("combobox")).toHaveCount(0);
  await expect(page.getByRole("button", { name: ADMIN_MESSAGES.en.auth.signOut })).toHaveCount(0);
  await page.getByRole("link", { name: new RegExp(ADMIN_MESSAGES.en.nav.profile) }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(ADMIN_MESSAGES.en.profile.title);
  await page.getByRole("combobox", { name: ADMIN_MESSAGES.en.languageSwitcher.label }).selectOption("vi");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(ADMIN_MESSAGES.vi.profile.title);
  await expect(page.locator("html")).toHaveAttribute("lang", "vi");
});

test.describe("small screen", () => {
  test.use({ viewport: { width: 375, height: 740 } });

  test("the drawer takes focus, closes on Escape and has the Profile entry", async ({ page, signIn }) => {
    const m = ADMIN_MESSAGES.en;
    await signIn("op@watchdog.example");
    await page.goto("/workspaces");
    const menu = page.getByRole("button", { name: m.common.openNavigation });
    await menu.click();
    const drawer = page.getByRole("dialog", { name: m.nav.label });
    await expect(drawer.getByRole("button", { name: m.common.closeNavigation })).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await expect(drawer.getByRole("link", { name: new RegExp(m.nav.profile) })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(drawer).toBeHidden();
    await expect(menu).toBeFocused();
  });
});

for (const locale of ADMIN_LOCALES) {
  test(`an operator signs in with Google, or sees why not (${locale})`, async ({ page, api, context }) => {
    const m = ADMIN_MESSAGES[locale];
    api.seed("ann@acme.example");
    api.auth.seedUser("op@watchdog.example", ["admin"], { totp: true });
    await context.addInitScript(([key, lang]) => window.localStorage.setItem(key, lang), [LOCALE_STORAGE_KEY, locale] as const);
    api.auth.googleOutcome = { error: "oidc_cancelled" };
    await page.goto("/users");
    await page.getByRole("link", { name: m.auth.continueWithGoogle }).click();
    await expect(page.getByRole("alert").filter({ hasText: m.errors.oidc_cancelled })).toBeVisible();

    api.auth.googleOutcome = { email: "op@watchdog.example" };
    await page.getByRole("link", { name: m.auth.continueWithGoogle }).click();
    // Back with `auth_mfa=required`: step 2, then the page asked for.
    await expect(page.getByRole("heading", { name: m.mfa.challengeTitle })).toBeVisible();
    await expect(page).toHaveURL(/\/users$/);
    await page.getByLabel(m.mfa.codeLabel, { exact: true }).fill(MOCK_TOTP_CODE);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.users.title);
  });
}
