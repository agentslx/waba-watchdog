// Alert Channels (ticket 25) over the MSW-mocked `alerts` API: reach the page from the
// Alerts list, add a Slack Channel (webhook URL masked after saving) with chosen Alert
// types and language, send a test, link a Telegram chat, and see a failed delivery on an
// Alert with a link back to the Channels.
import { APP_MESSAGES } from "@waba/i18n";
import { expect, test } from "./fixtures";

for (const locale of ["en", "vi"] as const) {
  const m = APP_MESSAGES[locale];
  const c = m.alertChannels;

  test(`Channels: add Slack, send test, link Telegram (${locale})`, async ({ page, signIn, api }) => {
    const email = `channels-${locale}@acme.example`;
    await signIn(email);
    api.telegramLinkAfter = 1;
    await page.goto(`/${locale}/alerts/`);
    await page.getByRole("link", { name: c.open }).click();
    await expect(page).toHaveURL(new RegExp(`/${locale}/alerts/channels/?$`));
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(c.title);
    const list = page.getByRole("list", { name: c.listLabel });
    await expect(list.getByRole("listitem")).toHaveCount(1);
    await expect(list.getByText(email)).toBeVisible();

    await page.getByRole("button", { name: c.add }).click();
    const form = page.getByRole("form", { name: c.addTitle });
    await form.getByLabel(c.name).fill("#ops-alerts");
    await form.getByLabel(c.webhookUrl).fill("https://hooks.slack.com/services/T000/B000/abcdWXYZ");
    await form.getByLabel(c.allTypes).uncheck();
    await form.getByLabel(m.alerts.types.reclassification_applied).uncheck();
    await form.getByLabel(c.language).selectOption("en");
    await form.getByRole("button", { name: c.save }).click();
    await expect(page.getByText(c.saved)).toBeVisible();
    await expect(list.getByRole("listitem")).toHaveCount(2);
    await expect(list.getByText("hooks.slack.com/…WXYZ")).toBeVisible();
    await expect(list.getByText(m.alerts.types.reclassification_impending)).toBeVisible();

    await page.getByRole("button", { name: `${c.test} #ops-alerts` }).click();
    await expect(page.getByText(c.testDelivered)).toBeVisible();

    await page.getByRole("button", { name: c.add }).click();
    const tg = page.getByRole("form", { name: c.addTitle });
    await tg.getByLabel(c.kind).selectOption("telegram");
    await tg.getByLabel(c.name).fill("Ops chat");
    await tg.getByRole("button", { name: c.telegram.start }).click();
    await expect(tg.getByRole("link", { name: c.telegram.openChat })).toHaveAttribute("href", /^https:\/\/t\.me\//);
    await expect(tg.getByText(c.telegram.linked.replace("{chat}", "Ops team"))).toBeVisible({ timeout: 10_000 });
    await tg.getByRole("button", { name: c.save }).click();
    await expect(list.getByRole("listitem")).toHaveCount(3);
  });

  test(`a failed delivery shows on the Alert (${locale})`, async ({ page, signIn, api }) => {
    const email = `channels-failed-${locale}@acme.example`;
    await signIn(email);
    api.seedConnection(email);
    await page.goto(`/${locale}/alerts/view/?id=1798500000bbbb000000000002`);
    await expect(page.getByText(m.alertDetail.deliveryFailedTitle)).toBeVisible();
    await expect(page.getByText("#ops-alerts")).toBeVisible();
    await page.getByRole("link", { name: m.alertDetail.manageChannels }).click();
    await expect(page).toHaveURL(new RegExp(`/${locale}/alerts/channels/?$`));
  });
}
