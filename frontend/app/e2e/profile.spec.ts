// Profile page and Two-Step Verification in the app, per locale: sign-in step 2
// after the email code and after Google, turning TOTP on and off on the Profile
// page, and the Profile entry at the bottom of the navigation rail.
import { MOCK_CODE, MOCK_TOTP_CODE, mockRecoveryCodes } from "@waba/auth/testing";
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import { expect, test } from "./fixtures";

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`a user with Two-Step Verification signs in with the email code, then the app code (${locale})`, async ({ page, api }) => {
    const email = `totp-${locale.toLowerCase()}@acme.example`;
    api.seed(email, { language: locale });
    api.auth.seedUser(email, [], { totp: true });
    await page.goto(`/${locale}/sign-in/`);
    await page.getByLabel(m.auth.emailLabel, { exact: true }).fill(email);
    await page.getByRole("button", { name: m.auth.sendCode }).click();
    await page.getByLabel(m.auth.codeLabel, { exact: true }).fill(MOCK_CODE);

    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.twoStep.challengeTitle);
    const code = page.getByLabel(m.twoStep.codeLabel, { exact: true });
    await expect(code).toBeFocused();
    await code.fill("000000");
    await expect(page.getByText(m.twoStep.invalidCode)).toBeVisible();
    await code.fill(MOCK_TOTP_CODE);

    await expect(page).toHaveURL(`/${locale}/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.dashboard.title);
  });

  test(`Profile shows the user and turns Two-Step Verification on and off (${locale})`, async ({ page, signIn, api }) => {
    const email = `p-${locale.toLowerCase()}@acme.example`;
    await signIn(email, { language: locale });
    await page.goto(`/${locale}/`);

    const entry = page.getByRole("link", { name: new RegExp(m.nav.profile) });
    await expect(entry).toContainText(email);
    await entry.click();
    await expect(page).toHaveURL(`/${locale}/profile/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.profile.title);
    await expect(entry).toHaveAttribute("aria-current", "page");
    await expect(page.getByRole("region", { name: m.profile.signInTitle })).toContainText(m.profile.emailMethod);

    const twoStep = page.getByRole("region", { name: m.profile.twoStepTitle });
    await expect(twoStep).toContainText(m.twoStep.statusOff);
    await twoStep.getByRole("button", { name: m.twoStep.enrollStart }).click();
    await expect(twoStep.getByRole("img", { name: m.twoStep.qrLabel })).toBeVisible();
    await twoStep.getByLabel(m.twoStep.confirmStep).fill(MOCK_TOTP_CODE);
    await twoStep.getByRole("button", { name: m.twoStep.confirm }).click();
    await expect(twoStep.getByRole("list", { name: m.twoStep.recoveryListLabel }).getByRole("listitem")).toHaveCount(10);
    await twoStep.getByLabel(m.twoStep.savedConfirm).check();
    await twoStep.getByRole("button", { name: m.twoStep.continue }).click();
    await expect(twoStep).toContainText(m.twoStep.statusOn);
    expect(api.auth.user(email)!.totp).toBe(true);

    await twoStep.locator("#disable-code").fill(MOCK_TOTP_CODE);
    await twoStep.getByRole("button", { name: m.twoStep.disable, exact: true }).click();
    await expect(twoStep).toContainText(m.twoStep.statusOff);
    expect(api.auth.user(email)!.totp).toBe(false);
  });
}

test("after Google, a user with Two-Step Verification enters a Recovery Code", async ({ page, api }) => {
  const m = APP_MESSAGES["pt-BR"];
  const email = "g-totp@acme.example";
  api.seed(email, { language: "pt-BR" });
  api.auth.seedUser(email, [], { totp: true });
  api.auth.googleOutcome = { email };
  await page.goto("/pt-BR/sign-in/");
  await page.getByRole("link", { name: m.auth.continueWithGoogle }).click();

  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.twoStep.challengeTitle);
  await expect(page).toHaveURL("/pt-BR/sign-in/");
  await page.getByRole("button", { name: m.twoStep.useRecoveryCode }).click();
  await page.getByLabel(m.twoStep.recoveryLabel, { exact: true }).fill(mockRecoveryCodes(api.auth.user(email)!.recoveryGeneration)[0]!);
  await page.getByRole("button", { name: m.twoStep.verify }).click();
  await expect(page).toHaveURL("/pt-BR/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.dashboard.title);
});

test("the Profile language choice is saved and switches the app", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en;
  await signIn("lang@acme.example");
  await page.goto("/en/profile/");
  await page.getByRole("combobox", { name: m.languageSwitcher.label }).selectOption("vi");
  await expect(page).toHaveURL("/vi/profile/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(APP_MESSAGES.vi.profile.title);
  expect(api.profile("lang@acme.example")!.user.language).toBe("vi");
});

test("the signed-in header holds no language, email, Plan or sign-out controls", async ({ page, signIn }) => {
  const m = APP_MESSAGES.en;
  await signIn("min@acme.example");
  await page.goto("/en/alerts/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.alerts.title);
  // The shell only: the Alerts page has its own filters inside `main`.
  await expect(page.locator(":is(select, [role=combobox]):not(main *)")).toHaveCount(0);
  await expect(page.getByRole("button", { name: m.profile.signOut })).toHaveCount(0);
  await expect(page.getByRole("banner")).toBeHidden();
});
