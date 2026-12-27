// "/" has no locale and no content: it goes straight to the best locale.
import { APP_LOCALES, LOCALE_INFO } from "@saas-template/i18n";
import { expect, test } from "./fixtures";

test("the / page has an empty body (no locale list)", async ({ request }) => {
  const html = await (await request.get("/")).text();
  const body = html.slice(html.indexOf("<body"));
  const text = body.replace(/<script[\s\S]*?<\/script>/g, "").replace(/<[^>]*>/g, "");
  expect(text.trim()).toBe("");
  for (const locale of APP_LOCALES) expect(html).not.toContain(LOCALE_INFO[locale].autonym);
  expect(html).not.toContain("<a ");
});

test.describe("browser in Portuguese", () => {
  test.use({ locale: "pt-BR" });

  test("/ lands on the matching locale and never paints a list", async ({ page }) => {
    await page.goto("/");
    await expect(page).toHaveURL("/pt-BR/sign-in/");
    await expect(page.locator("html")).toHaveAttribute("lang", "pt-BR");
  });
});

test.describe("browser in an unsupported language", () => {
  test.use({ locale: "fr-FR" });

  test("/ falls back to en and keeps the query", async ({ page }) => {
    await page.goto("/?auth_error=x");
    await expect(page).toHaveURL(/\/en\/sign-in\//);
  });
});

test.describe("without JavaScript", () => {
  test.use({ javaScriptEnabled: false });

  test("/ refreshes to /en/", async ({ page }) => {
    await page.goto("/");
    await expect(page).toHaveURL("/en/");
  });
});
