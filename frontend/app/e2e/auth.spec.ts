// Sign-up gating and onboarding, per locale. Dev auth mode + MSW-mocked API.
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import { expect, test } from "./fixtures";

test("signed-out visitors are sent to sign-in", async ({ page }) => {
  const m = APP_MESSAGES.en;
  await page.goto("/en/alerts/");
  await expect(page).toHaveURL("/en/sign-in/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.auth.signInTitle);
  await expect(page.getByText(m.auth.devModeTitle)).toBeVisible();
});

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`sign-up blocks disposable email, then onboards (${locale})`, async ({ page, api }) => {
    await page.goto(`/${locale}/sign-up/`);
    await expect(page.locator("html")).toHaveAttribute("lang", locale);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.auth.signUpTitle);

    const email = page.getByLabel(m.auth.emailLabel, { exact: true });
    await email.fill("temp@mailinator.com");
    await page.getByRole("button", { name: m.auth.continue }).click();
    await expect(page.getByRole("alert").filter({ hasText: m.errors.disposable_email })).toBeVisible();
    await expect(page).toHaveURL(`/${locale}/sign-up/`);
    expect(api.account("temp@mailinator.com")).toBeUndefined();

    await email.fill(`ops-${locale}@acme.example`);
    await page.getByRole("button", { name: m.auth.continue }).click();
    await expect(page).toHaveURL(`/${locale}/onboarding/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.onboarding.title);

    await page.getByLabel(m.workspaceSettings.timezoneLabel, { exact: true }).selectOption("Asia/Jakarta");
    await page.getByLabel(m.workspaceSettings.currencyLabel, { exact: true }).selectOption("VND");
    await expect(page.getByLabel(m.workspaceSettings.languageLabel, { exact: true })).toHaveValue(locale);
    await page.getByRole("button", { name: m.workspaceSettings.submitOnboarding }).click();

    await expect(page).toHaveURL(`/${locale}/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.dashboard.title);
    const account = api.account(`ops-${locale}@acme.example`)!;
    expect(account.workspace).toMatchObject({
      timezone: "Asia/Jakarta",
      currency: "VND",
      onboarding_completed: true,
    });
    expect(account.user.language).toBe(locale);
  });
}

test("app pages send a user without onboarding to onboarding", async ({ page, signIn }) => {
  await signIn("new@acme.example", { onboarded: false });
  await page.goto("/en/templates/");
  await expect(page).toHaveURL("/en/onboarding/");
});

test("language chosen in onboarding becomes the app language", async ({ page, api }) => {
  await page.goto("/en/sign-up/");
  await page.getByLabel(APP_MESSAGES.en.auth.emailLabel, { exact: true }).fill("lan@acme.example");
  await page.getByRole("button", { name: APP_MESSAGES.en.auth.continue }).click();
  await page.getByLabel(APP_MESSAGES.en.workspaceSettings.languageLabel, { exact: true }).selectOption("vi");
  await page.getByRole("button", { name: APP_MESSAGES.en.workspaceSettings.submitOnboarding }).click();
  await expect(page).toHaveURL("/vi/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES.vi.dashboard.title);
  expect(api.account("lan@acme.example")!.workspace.currency).toBe("USD");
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
  expect(api.account("set@acme.example")!.workspace.currency).toBe("IDR");
});
