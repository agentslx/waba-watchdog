// Email-code sign-up / sign-in, sessions and onboarding, per locale. Email-code
// auth mode against the MSW-mocked auth, workspace and billing APIs.
import { MOCK_CODE } from "@waba/auth/testing";
import { APP_LOCALES, APP_MESSAGES, type AppLocale } from "@waba/i18n";
import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

const BROWSER_ZONE = "America/Sao_Paulo";
test.use({ timezoneId: BROWSER_ZONE });

/** Requests a code for `email` and enters it (`code` defaults to the right one). */
async function enterWithCode(page: Page, locale: AppLocale, email: string, code = MOCK_CODE) {
  const m = APP_MESSAGES[locale];
  await page.getByLabel(m.auth.emailLabel, { exact: true }).fill(email);
  await page.getByRole("button", { name: m.auth.sendCode }).click();
  await page.getByLabel(m.auth.codeLabel, { exact: true }).fill(code);
}

test("signed-out visitors are sent to sign-in", async ({ page }) => {
  const m = APP_MESSAGES.en;
  await page.goto("/en/alerts/");
  await expect(page).toHaveURL("/en/sign-in/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.auth.signInTitle);
  await expect(page.getByRole("button", { name: m.auth.sendCode })).toBeVisible();
  await expect(page.getByText(m.auth.devModeTitle)).toHaveCount(0);
});

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`sign-up blocks disposable email, verifies the code, then onboards (${locale})`, async ({ page, api }) => {
    await page.goto(`/${locale}/sign-up/`);
    await expect(page.locator("html")).toHaveAttribute("lang", locale);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.auth.signUpTitle);

    const email = page.getByLabel(m.auth.emailLabel, { exact: true });
    await email.fill("temp@mailinator.com");
    await page.getByRole("button", { name: m.auth.sendCode }).click();
    await expect(page.getByRole("alert").filter({ hasText: m.errors.disposable_email })).toBeVisible();
    await expect(page).toHaveURL(`/${locale}/sign-up/`);
    expect(api.auth.sent).toEqual([]);

    await email.fill(`ops-${locale}@acme.example`);
    await page.getByRole("button", { name: m.auth.sendCode }).click();
    const code = page.getByLabel(m.auth.codeLabel, { exact: true });
    await expect(code).toBeFocused();
    expect(api.auth.sent).toEqual([{ email: `ops-${locale.toLowerCase()}@acme.example`, locale }]);
    await code.fill("111111");
    await expect(page.getByRole("alert").filter({ hasText: m.errors.invalid_code })).toBeVisible();
    await code.fill(MOCK_CODE);

    await expect(page).toHaveURL(`/${locale}/onboarding/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.onboarding.title);
    // Step 1 (connect a WABA) can be skipped; e2e/connections.spec.ts connects.
    await expect(page.getByRole("heading", { level: 2, name: m.onboarding.connectTitle })).toBeVisible();
    await page.getByRole("button", { name: m.onboarding.skip }).click();
    // Onboarding preselects the browser's time zone and the UI language; both stay changeable.
    await expect(page.getByLabel(m.workspaceSettings.timezoneLabel, { exact: true })).toHaveValue(BROWSER_ZONE);
    await page.getByLabel(m.workspaceSettings.timezoneLabel, { exact: true }).selectOption("Asia/Jakarta");
    await page.getByLabel(m.workspaceSettings.currencyLabel, { exact: true }).selectOption("VND");
    await expect(page.getByLabel(m.workspaceSettings.languageLabel, { exact: true })).toHaveValue(locale);
    await page.getByRole("button", { name: m.workspaceSettings.submitOnboarding }).click();

    await expect(page).toHaveURL(`/${locale}/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.dashboard.title);
    const profile = api.profile(`ops-${locale}@acme.example`)!;
    expect(profile.workspace).toMatchObject({ timezone: "Asia/Jakarta", currency: "VND", onboarding_completed: true });
    expect(profile.user.language).toBe(locale);
  });
}

test("an existing user signs in with a code, the session survives a reload, sign-out ends it", async ({ page, api }) => {
  const m = APP_MESSAGES.en;
  api.seed("ann@acme.example");
  await page.goto("/en/sign-in/");
  await enterWithCode(page, "en", "ann@acme.example");
  await expect(page).toHaveURL("/en/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.dashboard.title);

  await page.reload();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.dashboard.title);

  // Sign out lives on the Profile page (bottom of the navigation rail).
  await page.getByRole("link", { name: new RegExp(m.nav.profile) }).click();
  await page.getByRole("button", { name: m.profile.signOut, exact: true }).click();
  await expect(page).toHaveURL("/en/sign-in/");
  expect(api.auth.calls.logout).toBe(1);
  await page.goto("/en/alerts/");
  await expect(page).toHaveURL("/en/sign-in/");
});

test("too many wrong codes need a new code", async ({ page }) => {
  const m = APP_MESSAGES.vi;
  await page.goto("/vi/sign-in/");
  await enterWithCode(page, "vi", "lock@acme.example", "000000");
  const code = page.getByLabel(m.auth.codeLabel, { exact: true });
  for (let i = 0; i < 4; i++) await code.fill("000000");
  await expect(page.getByRole("alert").filter({ hasText: m.errors.too_many_attempts })).toBeVisible();
  await page.getByRole("button", { name: m.auth.resend }).click();
  await expect(page.getByText(m.auth.resent)).toBeVisible();
  await code.fill(MOCK_CODE);
  await expect(page).toHaveURL("/vi/onboarding/");
});

test("an expired access token is refreshed silently", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en;
  await signIn("set@acme.example");
  await page.goto("/en/settings/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.settings.title);
  api.auth.expireAccessTokens();
  await page.getByLabel(m.workspaceSettings.currencyLabel, { exact: true }).selectOption("EUR");
  await page.getByRole("button", { name: m.workspaceSettings.submitSettings }).click();
  await expect(page.getByRole("status").filter({ hasText: m.workspaceSettings.saved })).toBeVisible();
  expect(api.profile("set@acme.example")!.workspace.currency).toBe("EUR");
  expect(api.auth.calls.refresh).toBe(2);
});

test("sign out of all devices ends the session", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES["zh-CN"];
  await signIn("all@acme.example", { language: "zh-CN" });
  await page.goto("/zh-CN/profile/");
  await page.getByRole("button", { name: m.profile.signOutEverywhere }).click();
  await expect(page).toHaveURL("/zh-CN/sign-in/");
  expect(api.auth.calls.logoutAll).toBe(1);
  expect(api.auth.signedInEmail).toBeNull();
});

test("app pages send a user without onboarding to onboarding", async ({ page, signIn }) => {
  await signIn("new@acme.example", { onboarded: false });
  await page.goto("/en/templates/");
  await expect(page).toHaveURL("/en/onboarding/");
});

test("language chosen in onboarding becomes the app language", async ({ page, api }) => {
  const m = APP_MESSAGES.en;
  await page.goto("/en/sign-up/");
  await enterWithCode(page, "en", "lan@acme.example");
  await page.getByRole("button", { name: m.onboarding.skip }).click();
  await page.getByLabel(m.workspaceSettings.languageLabel, { exact: true }).selectOption("vi");
  await page.getByRole("button", { name: m.workspaceSettings.submitOnboarding }).click();
  await expect(page).toHaveURL("/vi/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES.vi.dashboard.title);
  expect(api.profile("lan@acme.example")!.workspace.currency).toBe("USD");
});

test("saved language wins over the URL locale", async ({ page, signIn }) => {
  await signIn("vi@acme.example", { language: "vi" });
  await page.goto("/en/alerts/");
  await expect(page).toHaveURL("/vi/alerts/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES.vi.alerts.title);
});

test("a disposable email that got past sign-up is blocked with a translated message", async ({ page, signIn }) => {
  const m = APP_MESSAGES["pt-BR"];
  await signIn("x@guerrillamail.com");
  await page.goto("/pt-BR/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.errors.blockedTitle);
  await expect(page.getByRole("alert").filter({ hasText: m.errors.disposable_email })).toBeVisible();
  await page.getByRole("button", { name: m.auth.signOut }).click();
  await expect(page).toHaveURL("/pt-BR/sign-in/");
});

test("settings page updates the Workspace", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.id;
  await signIn("set@acme.example", { language: "id" });
  await page.goto("/id/settings/");
  await page.getByLabel(m.workspaceSettings.currencyLabel, { exact: true }).selectOption("IDR");
  await page.getByRole("button", { name: m.workspaceSettings.submitSettings }).click();
  await expect(page.getByRole("status").filter({ hasText: m.workspaceSettings.saved })).toBeVisible();
  expect(api.profile("set@acme.example")!.workspace.currency).toBe("IDR");
});

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`Continue with Google signs in, or explains why not (${locale})`, async ({ page, api }) => {
    // Cancelled at Google: back on sign-in with a translated message.
    api.auth.googleOutcome = { error: "oidc_cancelled" };
    await page.goto(`/${locale}/sign-in/`);
    await page.getByRole("link", { name: m.auth.continueWithGoogle }).click();
    await expect(page.getByRole("alert").filter({ hasText: m.errors.oidc_cancelled })).toBeVisible();
    await expect(page).toHaveURL(`/${locale}/sign-in/`);

    api.auth.googleOutcome = { error: "oidc_unverified_email" };
    await page.getByRole("link", { name: m.auth.continueWithGoogle }).click();
    await expect(page.getByRole("alert").filter({ hasText: m.errors.oidc_unverified_email })).toBeVisible();

    api.auth.googleOutcome = { error: "oidc_failed" };
    await page.getByRole("link", { name: m.auth.continueWithGoogle }).click();
    await expect(page.getByRole("alert").filter({ hasText: m.errors.oidc_failed })).toBeVisible();

    // Success: the existing account (same verified email) is signed in.
    api.seed(`g-${locale}@acme.example`, { language: locale });
    api.auth.googleOutcome = { email: `g-${locale}@acme.example` };
    await page.getByRole("link", { name: m.auth.continueWithGoogle }).click();
    await expect(page).toHaveURL(`/${locale}/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.dashboard.title);
    expect(api.auth.calls.googleStart).toBe(4);
  });
}

test("a new Google account goes to onboarding", async ({ page, api }) => {
  const m = APP_MESSAGES.en;
  api.auth.googleOutcome = { email: "new.google@acme.example" };
  await page.goto("/en/sign-up/");
  await page.getByRole("link", { name: m.auth.continueWithGoogle }).click();
  await expect(page).toHaveURL("/en/onboarding/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.onboarding.title);
});

test("before sign-in the language can still be chosen on the sign-in page", async ({ page }) => {
  await page.goto("/en/sign-in/");
  await page.getByRole("combobox", { name: APP_MESSAGES.en.languageSwitcher.label }).selectOption("id");
  await expect(page).toHaveURL("/id/sign-in/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES.id.auth.signInTitle);
});
