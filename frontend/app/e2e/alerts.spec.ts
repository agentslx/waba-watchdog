// Alerts (ticket 23) per locale over the MSW-mocked `alerts` API (`MOCK_ALERTS`, seeded
// with the Workspace's WABA connection): the Alerts page with filters, the Alert detail
// with its Playbook and deep link to the Template, acknowledge and resolve.
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import { expect, test } from "./fixtures";

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`Alerts list, Playbook and resolve (${locale})`, async ({ page, signIn, api }) => {
    const email = `alerts-${locale.toLowerCase()}@acme.example`;
    await signIn(email);
    api.seedConnection(email);
    await page.goto(`/${locale}/alerts/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.alerts.title);
    const list = page.getByRole("list", { name: m.alerts.listLabel });
    await expect(list.getByRole("listitem")).toHaveCount(2);
    await expect(list.getByText(m.alerts.states.open)).toBeVisible();
    await expect(list.getByText(m.alerts.states.acknowledged)).toBeVisible();

    await page.getByLabel(m.alerts.filters.state).selectOption("open");
    await expect(list.getByRole("listitem")).toHaveCount(1);

    await list.getByRole("link").first().click();
    await expect(page).toHaveURL(new RegExp(`/${locale}/alerts/view/\\?id=1798400000aaaa000000000001$`));
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.alertDetail.title);
    await expect(page.getByRole("heading", { level: 2, name: m.alertDetail.playbookTitle })).toBeVisible();
    await expect(page.getByRole("heading", { level: 3, name: m.alertDetail.stepsTitle })).toBeVisible();

    await page.getByRole("button", { name: m.alertDetail.acknowledge }).click();
    await expect(page.getByRole("button", { name: m.alertDetail.acknowledge })).toBeHidden();
    await page.getByRole("button", { name: m.alertDetail.resolve }).click();
    await expect(page.getByRole("button", { name: m.alertDetail.resolve })).toBeHidden();
    await expect(page.getByText(m.alerts.states.resolved).first()).toBeVisible();

    // Deep link from the Playbook to the Template detail.
    await page.getByRole("link", { name: "View Template history" }).click();
    await expect(page).toHaveURL(new RegExp(`/${locale}/templates/view/\\?id=3001$`));
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.templateDetail.title);
  });
}
