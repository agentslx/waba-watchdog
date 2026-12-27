// Appeal Pack (ticket 37) per locale over the MSW-mocked `templates` API: from the
// flagged Templates to the pack (countdown, filing guide), the AI appeal text, the CSV
// download and the print layout (shell and buttons hidden).
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import { expect, test } from "./fixtures";

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`Appeal Pack of a reclassified Template (${locale})`, async ({ page, signIn, api }) => {
    const email = `appeal-${locale.toLowerCase()}@acme.example`;
    await signIn(email);
    api.seedConnection(email);
    await page.goto(`/${locale}/templates/`);
    await page.getByRole("link", { name: new RegExp(`^${m.appealPack.open}`) }).click();
    await expect(page).toHaveURL(new RegExp(`/${locale}/templates/appeal/?\\?id=3004$`));
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.appealPack.title);
    await expect(page.getByRole("heading", { level: 2, name: m.appealPack.guide.title })).toBeVisible();
    await expect(page.getByRole("heading", { level: 2, name: m.appealPack.snapshots.title })).toBeVisible();
    // Never-translated Category names stay as is.
    await expect(page.getByText("Marketing", { exact: true }).first()).toBeVisible();

    await page.getByRole("button", { name: m.appealPack.text.aiButton }).click();
    await expect(page.getByText(m.appealPack.text.aiDone)).toBeVisible({ timeout: 15_000 });
    await expect(page.getByLabel(m.appealPack.text.label)).toHaveValue(/shipping_notice/);

    const download = page.waitForEvent("download");
    await page.getByRole("button", { name: m.appealPack.actions.csv }).click();
    expect((await download).suggestedFilename()).toBe("appeal-pack-3004-r2.csv");

    await page.emulateMedia({ media: "print" });
    await expect(page.getByRole("button", { name: m.appealPack.actions.print })).toBeHidden();
    await expect(page.getByRole("navigation", { name: m.nav.label })).toBeHidden();
    await expect(page.getByRole("heading", { level: 2, name: m.appealPack.guide.title })).toBeVisible();
  });
}
