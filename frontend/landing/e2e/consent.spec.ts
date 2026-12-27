// Consent gating against the static build: no request to GA4, PostHog or Clarity
// before consent or after reject; all three after accept. Provider domains are stubbed.
// Needs the fake analytics ids that `make fe-e2e` puts into the build.
import type { BrowserContext, Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { homePath, LANDING_LOCALES, LANDING_MESSAGES } from "../src/lib/i18n.ts";

const PROVIDERS = { ga4: /googletagmanager\.com/, posthog: /posthog\.com/, clarity: /clarity\.ms/ } as const;
const ANY_PROVIDER = /^https:\/\/([a-z0-9-]+\.)*(googletagmanager\.com|posthog\.com|clarity\.ms)\//;
const m = LANDING_MESSAGES.en.consent;

test.skip(!process.env.PUBLIC_GA4_MEASUREMENT_ID, "build has no analytics ids (run make fe-e2e)");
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
  await page.goto("/");
  await expect(banner(page)).toBeVisible();
  await settle(page);
  expect(urls).toEqual([]);
  expect(await context.cookies()).toEqual([]);

  await banner(page).getByRole("button", { name: m.acceptAll }).click();
  await expect(banner(page)).toBeHidden();
  await expect.poll(() => Object.values(PROVIDERS).every((re) => urls.some((u) => re.test(u)))).toBe(true);
});

test("nothing loads after reject, also on the next page view", async ({ context, page }) => {
  const urls = await watchProviders(context, page);
  await page.goto("/");
  await banner(page).getByRole("button", { name: m.rejectAll }).click();
  await expect(banner(page)).toBeHidden();
  await settle(page);
  await page.goto("/vi/");
  await settle(page);
  await expect(page.getByRole("region", { name: LANDING_MESSAGES.vi.consent.bannerTitle })).toBeHidden();
  expect(urls).toEqual([]);
});

test("customize: analytics off, functional on loads nothing; footer link reopens it", async ({ context, page }) => {
  const urls = await watchProviders(context, page);
  await page.goto("/");
  await banner(page).getByRole("button", { name: m.customize }).click();
  const dialog = page.getByRole("dialog", { name: m.dialogTitle });
  await dialog.getByRole("switch", { name: m.functionalTitle }).check();
  await dialog.getByRole("button", { name: m.save }).click();
  await expect(dialog).toBeHidden();
  await settle(page);
  expect(urls).toEqual([]);

  await page.getByRole("contentinfo").getByRole("button", { name: m.settings }).click();
  await expect(dialog.getByRole("switch", { name: m.functionalTitle })).toBeChecked();
  await dialog.getByRole("switch", { name: m.analyticsTitle }).check();
  await dialog.getByRole("button", { name: m.save }).click();
  await expect.poll(() => urls.some((u) => PROVIDERS.clarity.test(u))).toBe(true);
});

test("Search Console verification tag is set from env", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator('meta[name="google-site-verification"]')).toHaveAttribute(
    "content",
    process.env.PUBLIC_GOOGLE_SITE_VERIFICATION ?? "",
  );
});

for (const locale of LANDING_LOCALES) {
  test(`banner is translated and links the Cookie Policy (${locale})`, async ({ page }) => {
    const t = LANDING_MESSAGES[locale].consent;
    await page.goto(homePath(locale));
    const region = page.getByRole("region", { name: t.bannerTitle });
    await expect(region.getByRole("button", { name: t.acceptAll })).toBeVisible();
    await expect(region.getByRole("button", { name: t.rejectAll })).toBeVisible();
    await expect(region.getByRole("link", { name: t.cookiePolicy })).toHaveAttribute("href", `${homePath(locale)}cookies/`);
  });
}
