// Plan badge, trial banner and the Plan page per locale. Dev auth + MSW-mocked
// API: GET /billing returns a running 14-day Pro trial unless a test changes it.
import { APP_LOCALES, APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { createTranslator } from "next-intl";
import { endedTrialBilling, trialBilling } from "../test/mock-api";
import { expect, test } from "./fixtures";

const EMAIL = "owner@acme.example";

const planT = (locale: AppLocale) =>
  createTranslator({ locale, messages: APP_MESSAGES[locale], namespace: "plan", timeZone: "UTC" });

// In-app pricing (Link href, with or without the trailing slash of the static export).
const pricing = (locale: AppLocale) => new RegExp(`^/${locale}/plan/pricing/?$`);

for (const locale of APP_LOCALES) {
  test(`badge, trial banner and Plan page (${locale})`, async ({ page, signIn, api }) => {
    const t = planT(locale);
    await signIn(EMAIL);
    api.setBilling(EMAIL, (id) => trialBilling(id, 5));
    await page.goto(`/${locale}/`);

    const banner = page.getByRole("region", { name: t("trialDaysLeft", { days: 5, plan: t("names.pro") }) });
    await expect(banner).toBeVisible();
    await expect(banner.getByRole("link", { name: t("comparePlans") })).toHaveAttribute("href", pricing(locale));

    const badgeText = t("badgeTrial", { plan: t("names.pro") });
    await page.getByRole("link", { name: t("badgeLabel", { plan: badgeText }) }).click();
    await expect(page).toHaveURL(`/${locale}/plan/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(t("title"));
    await expect(page.getByRole("heading", { name: t("featuresTitle") })).toBeVisible();
    await expect(page.getByRole("meter", { name: t("usage.wabas") })).toBeVisible();
    await expect(page.getByText(t("features.bspReconciliation"), { exact: true })).toBeVisible();
    // The banner shows on every signed-in page, the Plan page included.
    await expect(banner).toBeVisible();
  });
}

test("over a limit the Plan page asks to upgrade and says monitoring continues", async ({ page, signIn, api }) => {
  const t = planT("vi");
  await signIn(EMAIL);
  api.setBilling(EMAIL, (id) => {
    const billing = endedTrialBilling(id);
    return {
      ...billing,
      usage: { ...billing.usage, phone_numbers: 3 },
      over_limit: { ...billing.over_limit, phone_numbers: true },
      any_over_limit: true,
    };
  });
  await page.goto("/vi/plan/");

  const prompt = page.getByRole("region", { name: t("overLimit.title") });
  await expect(prompt).toContainText(t("overLimit.body"));
  await expect(prompt.getByRole("listitem")).toHaveText(
    t("overLimit.item", { entitlement: t("usage.phoneNumbers"), used: "3", limit: "1" }),
  );
  await expect(prompt.getByRole("link", { name: t("upgrade") })).toHaveAttribute("href", pricing("vi"));
  // Trial ended: no banner, badge shows Free.
  await expect(page.getByRole("link", { name: t("badgeLabel", { plan: t("names.free") }) })).toBeVisible();
  await expect(page.getByRole("region", { name: t("trialDaysLeft", { days: 0, plan: t("names.pro") }) })).toHaveCount(0);
});

test("a billing outage never blocks the app", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en;
  await signIn(EMAIL);
  api.failBilling(503);
  await page.goto("/en/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.dashboard.title);
  await page.getByRole("navigation", { name: m.nav.label }).getByRole("link", { name: m.nav.plan, exact: true }).click();
  // (Next.js adds its own route announcer with role alert.)
  await expect(page.getByRole("alert").filter({ hasText: m.plan.loadFailed })).toContainText(m.errors.generic);

  api.failBilling(null);
  await page.getByRole("button", { name: m.errors.retry }).click();
  await expect(page.getByRole("heading", { name: m.plan.featuresTitle })).toBeVisible();
  await expect(page.getByRole("link", { name: /^Current Plan: Pro trial/ })).toBeVisible();
});
