// Two-step verification in the built admin portal (MSW): a new admin must
// enroll TOTP before anything else; the Profile page shows the status.
import { MOCK_CODE, MOCK_TOTP_CODE } from "@saas-template/auth/testing";
import { ADMIN_LOCALES, ADMIN_MESSAGES } from "@saas-template/i18n";
import { LOCALE_STORAGE_KEY } from "../src/i18n";
import { expect, test } from "./fixtures";

for (const locale of ADMIN_LOCALES) {
  const m = ADMIN_MESSAGES[locale];

  test(`a new admin enrolls TOTP before using the portal (${locale})`, async ({ page, api, context }) => {
    api.seed("ann@acme.example");
    api.auth.seedUser("new-op@watchdog.example", ["admin"]);
    await context.addInitScript(([key, lang]) => window.localStorage.setItem(key, lang), [LOCALE_STORAGE_KEY, locale] as const);
    await page.goto("/workspaces");
    await page.getByLabel(m.auth.emailLabel).fill("new-op@watchdog.example");
    await page.getByRole("button", { name: m.auth.sendCode }).click();
    await page.getByLabel(m.auth.codeLabel, { exact: true }).fill(MOCK_CODE);

    await expect(page.getByRole("heading", { name: m.mfa.enrollTitle })).toBeVisible();
    await expect(page.getByRole("navigation", { name: m.nav.label })).toHaveCount(0);
    await page.getByRole("button", { name: m.mfa.enrollStart }).click();
    await expect(page.getByRole("img", { name: m.mfa.qrLabel })).toBeVisible();
    await page.getByLabel(m.mfa.confirmStep).fill(MOCK_TOTP_CODE);
    await page.getByRole("button", { name: m.mfa.confirm }).click();

    const codes = page.getByRole("list", { name: m.mfa.recoveryListLabel });
    await expect(codes.getByRole("listitem")).toHaveCount(10);
    const download = page.waitForEvent("download");
    await page.getByRole("button", { name: m.mfa.downloadCodes }).click();
    expect((await download).suggestedFilename()).toBe("saas-template-recovery-codes.txt");
    await page.getByLabel(m.mfa.savedConfirm).check();
    await page.getByRole("button", { name: m.mfa.continue }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.workspaces.title);

    // Profile entry at the bottom of the rail (outside the main navigation).
    await expect(page.getByRole("navigation", { name: m.nav.label }).getByRole("link", { name: new RegExp(m.nav.profile) })).toHaveCount(0);
    await page.getByRole("link", { name: new RegExp(m.nav.profile) }).click();
    await expect(page).toHaveURL("/profile");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.profile.title);
    await expect(page.getByRole("region", { name: m.profile.twoStepTitle })).toContainText(m.security.statusOn);
  });
}
