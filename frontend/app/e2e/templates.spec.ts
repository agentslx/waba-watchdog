// Template monitoring (ticket 22) per locale over the MSW-mocked `templates` API
// (`MOCK_TEMPLATES`, seeded with the Workspace's WABA connection): the flagged view on
// the Templates page, the Template detail with its history, and Lint from a Template.
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import { expect, test } from "./fixtures";

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`flagged Templates and Template history (${locale})`, async ({ page, signIn, api }) => {
    const email = `templates-${locale.toLowerCase()}@acme.example`;
    await signIn(email);
    api.seedConnection(email);
    await page.goto(`/${locale}/templates/`);
    await expect(page.getByRole("heading", { level: 2, name: m.templates.monitor.flaggedTitle })).toBeVisible();
    await expect(page.getByText(m.templates.monitor.flag.impending).first()).toBeVisible();
    await expect(page.getByText(m.templates.monitor.flag.applied).first()).toBeVisible();
    // Never-translated Category names stay as is.
    await expect(page.getByText("Utility", { exact: true }).first()).toBeVisible();

    await page.getByRole("link", { name: "order_update", exact: true }).click();
    await expect(page).toHaveURL(new RegExp(`/${locale}/templates/view/?\\?id=3001$`));
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.templateDetail.title);
    await expect(page.getByRole("heading", { level: 2, name: /order_update/ })).toBeVisible();
    await expect(page.getByText(m.templateDetail.changes.impending)).toBeVisible();
    await expect(page.getByText(m.templateDetail.changes.first_seen)).toBeVisible();

    await page.getByRole("link", { name: m.templateDetail.lintLink }).click();
    await expect(page.getByLabel(m.lint.footerLabel, { exact: true })).toHaveValue("Acme Support");
  });
}
