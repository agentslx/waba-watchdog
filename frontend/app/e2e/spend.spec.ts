// Spend dashboard per locale over the MSW-mocked `spend` API (`SPEND_USD` /
// `MOCK_SPEND_ROWS`): today's amount at list rate, the estimate note, switching
// the breakdown to Market and the daily Meta vs estimate check (ticket 31).
import { APP_LOCALES, APP_MESSAGES, formatCurrency, formatPercent } from "@waba/i18n";
import { expect, test } from "./fixtures";

const EMAIL = "owner@acme.example";

for (const locale of APP_LOCALES) {
  test(`Spend dashboard (${locale})`, async ({ page, signIn }) => {
    const m = APP_MESSAGES[locale];
    await signIn(EMAIL);
    await page.goto(`/${locale}/spend/`);

    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.spend.title);
    await expect(page.getByText(m.spend.estimateNote)).toBeVisible();
    // The mock's USD row is converted into the Workspace Currency; the caption explains it.
    await expect(page.getByText(m.spend.convertedNote)).toBeVisible();

    const today = page.getByRole("region", { name: m.spend.todayTitle });
    const convertedToday = today.getByText(formatCurrency(locale, 62.5, "USD"));
    await expect(convertedToday).toBeVisible();

    const breakdown = page.getByRole("region", { name: m.spend.breakdownTitle });
    await page.getByLabel(m.spend.breakdownBy).selectOption({ label: m.spend.dimensions.market });
    await expect(breakdown.getByText("Brazil")).toBeVisible();

    const reconcile = page.getByRole("region", { name: m.spend.reconcileTitle });
    await expect(reconcile.getByText(formatCurrency(locale, 60, "USD"))).toBeVisible();
    await expect(reconcile.getByText(formatPercent(locale, 62.5 / 60))).toBeVisible();
    await expect(reconcile.getByText(m.spend.reconcileStates.cost_not_returned)).toBeVisible();
    await expect(reconcile.getByText(m.spend.reconcileStates.no_meta_data)).toBeVisible();
  });
}
