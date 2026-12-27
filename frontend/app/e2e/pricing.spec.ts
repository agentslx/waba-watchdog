// Pricing page, Paddle checkout and customer portal per locale. The Paddle.js CDN
// script is replaced by a stub that records `Paddle.Checkout.open` calls and lets the
// test fire checkout events; the billing API is the MSW fake.
import { APP_LOCALES, APP_MESSAGES, type AppLocale } from "@waba/i18n";
import type { Page } from "@playwright/test";
import { createTranslator } from "next-intl";
import { FOUNDING_DISCOUNT_ID, PORTAL_URL, subscribedBilling } from "../test/mock-api";
import { expect, test } from "./fixtures";

const EMAIL = "owner@acme.example";
const PADDLE_JS = "https://cdn.paddle.com/paddle/v2/paddle.js";

const STUB = `
window.__paddle = { opened: [], env: null, token: null, emit: null };
window.Paddle = {
  Environment: { set: (env) => { window.__paddle.env = env; } },
  Initialize: (o) => { window.__paddle.token = o.token; window.__paddle.emit = (name) => o.eventCallback({ name }); },
  Checkout: { open: (o) => { window.__paddle.opened.push(o); }, close: () => {} },
};`;

interface PaddleStub {
  opened: unknown[];
  env: string | null;
  token: string | null;
}

async function stubPaddle(page: Page) {
  await page.route(PADDLE_JS, (route) => route.fulfill({ contentType: "text/javascript", body: STUB }));
}

const paddleState = (page: Page) =>
  page.evaluate(() => {
    // Undefined until Paddle.js (the stub) has loaded.
    const p = (window as unknown as { __paddle?: PaddleStub }).__paddle;
    return { opened: p?.opened ?? [], env: p?.env ?? null, token: p?.token ?? null };
  });

const emit = (page: Page, name: string) =>
  page.evaluate((n) => (window as unknown as { __paddle: { emit(n: string): void } }).__paddle.emit(n), name);

const pricingT = (locale: AppLocale) =>
  createTranslator({ locale, messages: APP_MESSAGES[locale], namespace: "pricing", timeZone: "UTC" });
const planT = (locale: AppLocale) =>
  createTranslator({ locale, messages: APP_MESSAGES[locale], namespace: "plan", timeZone: "UTC" });

/** Paddle checkout language for each app locale (vi, id: browser default). */
const PADDLE_LOCALE: Record<AppLocale, string | undefined> = {
  en: "en",
  "es-419": "es",
  "pt-BR": "pt-BR",
  id: undefined,
  "zh-CN": "zh-Hans",
  vi: undefined,
};

for (const locale of APP_LOCALES) {
  test(`Pro checkout opens Paddle in the sandbox and confirms the payment (${locale})`, async ({ page, signIn, api }) => {
    const t = pricingT(locale);
    const p = planT(locale);
    await stubPaddle(page);
    await signIn(EMAIL);
    await page.goto(`/${locale}/plan/pricing/`);

    await expect(page.getByRole("heading", { level: 1 })).toHaveText(t("title"));
    const pro = page.getByRole("listitem", { name: p("names.pro"), exact: true });
    await expect(pro.getByText(t("mostPopular"))).toBeVisible();
    await page.locator("label").filter({ hasText: t("annual") }).click();
    await pro.getByRole("button", { name: t("choose", { plan: p("names.pro") }) }).click();

    await expect.poll(async () => (await paddleState(page)).opened.length).toBe(1);
    const state = await paddleState(page);
    expect(state.env).toBe("sandbox");
    expect(state.token).toBe("test_e2e_fake_token");
    const settings = { displayMode: "overlay", successUrl: expect.stringContaining(`/${locale}/plan/?checkout=success`), allowLogout: false };
    expect(state.opened[0]).toEqual({
      items: [{ priceId: "pri_pro_annual", quantity: 1 }],
      customer: { email: EMAIL },
      customData: { workspace_id: "ws_1", workspace_token: "v1.fake-ws_1" },
      settings: PADDLE_LOCALE[locale] ? { ...settings, locale: PADDLE_LOCALE[locale] } : settings,
    });

    // Paddle reports the payment; the webhook switches the Plan shortly after.
    api.setBilling(EMAIL, subscribedBilling("pro", "annual"));
    await emit(page, "checkout.completed");
    await expect(page.getByRole("status").filter({ hasText: t("completedTitle") })).toBeVisible();
    await expect(pro.getByRole("button", { name: t("current") })).toBeDisabled();
  });
}

for (const locale of APP_LOCALES) {
  test(`founding-member price on annual Plans goes to Paddle as a discount (${locale})`, async ({ page, signIn, api }) => {
    const t = pricingT(locale);
    const p = planT(locale);
    await stubPaddle(page);
    await signIn(EMAIL);
    api.setFoundingOffer({ available: true });
    await page.goto(`/${locale}/plan/pricing/`);
    const pro = page.getByRole("listitem", { name: p("names.pro"), exact: true });
    await expect(pro.getByText(t("foundingBadge"))).toHaveCount(0);
    await page.locator("label").filter({ hasText: t("annual") }).click();
    await expect(pro.getByText(t("foundingBadge"))).toBeVisible();
    await expect(pro.getByTestId("founding-pro")).toBeVisible();
    await pro.getByRole("button", { name: t("choose", { plan: p("names.pro") }) }).click();
    await expect.poll(async () => (await paddleState(page)).opened.length).toBe(1);
    expect((await paddleState(page)).opened[0]).toMatchObject({ discountId: FOUNDING_DISCOUNT_ID });
  });

  test(`a Discount Code is checked and passed to Paddle (${locale})`, async ({ page, signIn }) => {
    const t = pricingT(locale);
    const p = planT(locale);
    const errors = createTranslator({ locale, messages: APP_MESSAGES[locale], namespace: "errors", timeZone: "UTC" });
    await stubPaddle(page);
    await signIn(EMAIL);
    await page.goto(`/${locale}/plan/pricing/`);
    await page.getByRole("button", { name: t("discountToggle") }).click();
    const field = page.getByLabel(t("discountLabel"));
    const starter = page.getByRole("listitem", { name: p("names.starter"), exact: true });
    const choose = starter.getByRole("button", { name: t("choose", { plan: p("names.starter") }) });

    await field.fill("OLDCODE");
    await choose.click();
    await expect(page.getByRole("alert").filter({ hasText: errors("discount_code_expired") })).toBeVisible();
    await field.fill("ANNUALONLY");
    await choose.click();
    await expect(page.getByRole("alert").filter({ hasText: errors("discount_code_not_applicable") })).toBeVisible();
    await field.fill("welcome20");
    await choose.click();
    await expect.poll(async () => (await paddleState(page)).opened.length).toBe(1);
    expect((await paddleState(page)).opened[0]).toMatchObject({ discountCode: "WELCOME20" });
  });
}

test("closing the checkout charges nothing; Agency checks the WABA count", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en.pricing;
  await stubPaddle(page);
  await signIn(EMAIL);
  await page.goto("/en/plan/pricing/");
  const agency = page.getByRole("listitem", { name: "Agency" });
  const wabas = agency.getByLabel(m.agencyWabas);
  await wabas.fill("9");
  await expect(agency.getByRole("alert")).toHaveText("Enter a whole number from 10 to 1,000.");
  await wabas.fill("12");
  await expect(agency.getByTestId("price-agency")).toHaveText("$167");
  await agency.getByRole("button", { name: "Choose Agency" }).click();
  await expect.poll(async () => (await paddleState(page)).opened.length).toBe(1);
  expect(api.checkouts).toEqual([{ plan: "agency", cycle: "monthly", wabas: 12, locale: "en" }]);

  await emit(page, "checkout.closed");
  await expect(page.getByRole("status")).toHaveText(m.closed);
});

test("a subscriber switches Plans after a confirmation", async ({ page, signIn, api }) => {
  await signIn(EMAIL);
  api.setBilling(EMAIL, subscribedBilling("starter", "monthly"));
  await page.goto("/en/plan/pricing/");
  await expect(page.getByRole("listitem", { name: "Starter" }).getByRole("button", { name: "Current Plan" })).toBeDisabled();
  await page.getByRole("listitem", { name: "Pro" }).getByRole("button", { name: "Switch to Pro" }).click();
  await page.getByRole("button", { name: "Confirm switch" }).click();
  await expect(page.getByRole("status")).toHaveText("Your Workspace is now on Pro.");
  expect(api.planChanges).toEqual([{ plan: "pro", cycle: "monthly" }]);
});

test("past due shows a banner everywhere and the portal opens from it", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.vi.plan.pastDueBanner;
  await page.route("https://sandbox-customer-portal.paddle.com/**", (route) =>
    route.fulfill({ contentType: "text/html", body: "<title>Paddle</title>" }),
  );
  await signIn(EMAIL);
  api.setBilling(EMAIL, subscribedBilling("pro", "monthly", { status: "past_due" }));
  await page.goto("/vi/");
  const banner = page.getByRole("region", { name: m.title });
  await expect(banner).toBeVisible();
  await banner.getByRole("button", { name: m.action }).click();
  await expect(page).toHaveURL(PORTAL_URL);
});

test("back from Paddle the Plan page confirms the payment", async ({ page, signIn, api }) => {
  const p = planT("es-419");
  await signIn(EMAIL);
  api.setBilling(EMAIL, subscribedBilling("pro", "monthly"));
  await page.goto("/es-419/plan/?checkout=success");
  await expect(page.getByRole("status").filter({ hasText: p("checkoutSuccessTitle") })).toBeVisible();
  await expect(page.getByText(p("subscription.billedMonthly"))).toBeVisible();
  await expect(page.getByRole("button", { name: p("subscription.manage") })).toBeVisible();

  // Shown once: the address no longer carries `checkout`, a reload does not confirm again.
  await expect(page).toHaveURL(/\/es-419\/plan\/?$/);
  await page.reload();
  await expect(page.getByText(p("subscription.billedMonthly"))).toBeVisible();
  await expect(page.getByText(p("checkoutSuccessTitle"))).toHaveCount(0);
});

for (const locale of APP_LOCALES) {
  test(`a Regional Band shows its prices and checks out its price ids (${locale})`, async ({ page, signIn, api }) => {
    const t = pricingT(locale);
    const p = planT(locale);
    await stubPaddle(page);
    await signIn(EMAIL);
    api.setPriceBand("C");
    await page.goto(`/${locale}/plan/pricing/`);

    const note = page.getByTestId("regional-band");
    await expect(note).toContainText(t("regionalTitle"));
    const pro = page.getByRole("listitem", { name: p("names.pro"), exact: true });
    await expect(pro.getByTestId("price-pro")).toContainText("25");
    const starter = page.getByRole("listitem", { name: p("names.starter"), exact: true });
    await expect(starter.getByTestId("annual-only-starter")).toHaveText(t("annualOnly"));
    await starter.getByRole("button", { name: t("choose", { plan: p("names.starter") }) }).click();

    await expect.poll(async () => (await paddleState(page)).opened.length).toBe(1);
    expect((await paddleState(page)).opened[0]).toMatchObject({
      items: [{ priceId: "pri_starter_annual_c", quantity: 1 }],
    });
  });
}
