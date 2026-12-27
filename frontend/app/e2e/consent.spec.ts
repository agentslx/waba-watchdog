// Consent gating against the static build: no request to GA4, PostHog or Clarity
// before consent or after reject; all three after accept. Provider domains are stubbed.
// Needs the fake analytics ids that `make fe-e2e` puts into the build.
import { APP_LOCALES, APP_MESSAGES } from "@saas-template/i18n";
import type { BrowserContext, Page } from "@playwright/test";
import { expect, test } from "./fixtures";

const PROVIDERS = { ga4: /googletagmanager\.com/, posthog: /posthog\.com/, clarity: /clarity\.ms/ } as const;
const ANY_PROVIDER = /^https:\/\/([a-z0-9-]+\.)*(googletagmanager\.com|posthog\.com|clarity\.ms)\//;
const m = APP_MESSAGES.en.consent;

test.skip(!process.env.NEXT_PUBLIC_GA4_MEASUREMENT_ID, "build has no analytics ids (run make fe-e2e)");
// Start with no stored choice (the config pre-seeds one for the other suites).
test.use({ storageState: { cookies: [], origins: [] } });

async function watchProviders(context: BrowserContext, page: Page) {
  const urls: string[] = [];
  await context.route(ANY_PROVIDER, (route) => route.fulfill({ status: 200, contentType: "text/javascript", body: "" }));
  page.on("request", (r) => {
    if (ANY_PROVIDER.test(r.url())) urls.push(r.url());
  });
  return urls;
}

async function settle(page: Page) {
  await page.waitForLoadState("networkidle");
  await page.waitForTimeout(500);
}

const banner = (page: Page) => page.getByRole("region", { name: m.bannerTitle });

test("nothing loads before consent, all providers after accept", async ({ context, page }) => {
  const urls = await watchProviders(context, page);
  await page.goto("/en/sign-in/");
  await expect(banner(page)).toBeVisible();
  await settle(page);
  expect(urls).toEqual([]);
  expect(await context.cookies()).toEqual([]);

  await banner(page).getByRole("button", { name: m.acceptAll }).click();
  await expect(banner(page)).toBeHidden();
  await expect.poll(() => Object.values(PROVIDERS).every((re) => urls.some((u) => re.test(u)))).toBe(true);

  // The choice is kept: next page view loads directly, no banner.
  urls.length = 0;
  await page.reload();
  await expect.poll(() => urls.some((u) => PROVIDERS.ga4.test(u))).toBe(true);
  await expect(banner(page)).toBeHidden();
});

test("nothing loads after reject, also on the next page view", async ({ context, page }) => {
  const urls = await watchProviders(context, page);
  await page.goto("/en/sign-in/");
  await banner(page).getByRole("button", { name: m.rejectAll }).click();
  await expect(banner(page)).toBeHidden();
  await settle(page);
  await page.reload();
  await settle(page);
  await expect(banner(page)).toBeHidden();
  expect(urls).toEqual([]);
});

test("cookie settings in the footer reopen the preferences and the choice can change", async ({ context, page }) => {
  const urls = await watchProviders(context, page);
  await page.goto("/en/sign-in/");
  await banner(page).getByRole("button", { name: m.rejectAll }).click();

  await page.getByRole("button", { name: m.settings }).click();
  const dialog = page.getByRole("dialog", { name: m.dialogTitle });
  await expect(dialog).toBeVisible();
  const analytics = dialog.getByRole("switch", { name: m.analyticsTitle });
  await expect(analytics).not.toBeChecked();
  await analytics.check();
  await dialog.getByRole("button", { name: m.save }).click();
  await expect(dialog).toBeHidden();
  await expect.poll(() => urls.some((u) => PROVIDERS.ga4.test(u))).toBe(true);
});

for (const locale of APP_LOCALES) {
  test(`banner is translated (${locale})`, async ({ page }) => {
    const t = APP_MESSAGES[locale].consent;
    await page.goto(`/${locale}/sign-in/`);
    const region = page.getByRole("region", { name: t.bannerTitle });
    await expect(region.getByRole("button", { name: t.acceptAll })).toBeVisible();
    await expect(region.getByRole("button", { name: t.rejectAll })).toBeVisible();
    const policy = region.getByRole("link", { name: t.cookiePolicy });
    await expect(policy).toHaveAttribute("href", new RegExp(`${locale === "en" ? "" : `/${locale}`}/cookies/$`));
  });
}
