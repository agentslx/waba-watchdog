// Lint page per locale over the MSW-mocked `templates` API (`MOCK_LINT_PHRASES`):
// open it from the Templates page, paste a draft with a sample, see the highlighted
// finding with its explanation and rewrite, and the refused case over the limit.
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import { MOCK_AI_PHRASES, MOCK_LINT_PHRASES } from "../test/mock-api";
import { expect, test } from "./fixtures";

const EMAIL = "owner@acme.example";

for (const locale of APP_LOCALES) {
  test(`Lint a pasted draft (${locale})`, async ({ page, signIn, api }) => {
    const m = APP_MESSAGES[locale];
    const phrase = MOCK_LINT_PHRASES[locale]![0]!;
    await signIn(EMAIL);
    await page.goto(`/${locale}/templates/`);
    await page.getByRole("link", { name: m.templates.lintLink }).click();
    await expect(page).toHaveURL(`/${locale}/templates/lint/`);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.lint.title);

    await page.getByLabel(m.lint.bodyLabel, { exact: true }).fill(`{{1}} ${phrase.phrase}`);
    await page.getByLabel(m.lint.sampleLabel.replace("{name}", "1"), { exact: true }).fill("Ana");
    await page.getByRole("button", { name: m.lint.submit }).click();

    await expect(page.getByText(m.lint.verdict.likely_marketing.title)).toBeVisible();
    await expect(page.locator("mark", { hasText: phrase.phrase }).first()).toBeVisible();
    await expect(page.getByText(m.lint.signals[phrase.signal].why)).toBeVisible();
    await expect(page.getByText(`Rewrite for ${phrase.rule}`)).toBeVisible();
    expect(api.lints[0]?.samples).toEqual({ "1": "Ana" });
    await expect(page.getByText(m.lint.advisory)).toBeVisible();
  });
}

for (const locale of APP_LOCALES) {
  test(`AI review adds its findings after the rules (${locale})`, async ({ page, signIn, api }) => {
    const m = APP_MESSAGES[locale];
    const phrase = MOCK_LINT_PHRASES[locale]![0]!;
    await signIn(EMAIL);
    await page.goto(`/${locale}/templates/lint/`);
    const toggle = page.getByLabel(m.lint.ai.toggleLabel, { exact: true });
    await expect(toggle).toBeChecked();
    await page.getByLabel(m.lint.bodyLabel, { exact: true }).fill(`${phrase.phrase} ${MOCK_AI_PHRASES[locale]}`);
    await page.getByRole("button", { name: m.lint.submit }).click();

    await expect(page.locator("mark", { hasText: phrase.phrase }).first()).toBeVisible();
    await expect(page.getByText(m.lint.ai.doneTitle)).toBeVisible({ timeout: 15_000 });
    await expect(page.getByTestId("finding-ai")).toHaveText(m.lint.ai.badge);
    await expect(page.locator("mark", { hasText: MOCK_AI_PHRASES[locale]! }).first()).toBeVisible();
    expect(api.lints[0]?.ai).toBe(true);
  });
}

test("AI review failure and missing AI Lints keep the rule Lint working", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en;
  await signIn(EMAIL);
  api.setAiOutcome("provider_error");
  await page.goto("/en/templates/lint/");
  await page.getByLabel(m.lint.bodyLabel, { exact: true }).fill("hurry, your order shipped");
  await page.getByRole("button", { name: m.lint.submit }).click();
  await expect(page.getByText(m.lint.ai.failed.title)).toBeVisible({ timeout: 15_000 });
  await expect(page.getByText(m.lint.verdict.likely_marketing.title)).toBeVisible();

  api.setAiLimit(EMAIL, null);
  await page.reload();
  await expect(page.getByText(m.lint.ai.usage.notIncluded)).toBeVisible();
  await expect(page.getByLabel(m.lint.ai.toggleLabel, { exact: true })).toBeDisabled();
});

test("over the monthly Lint Entitlement the Lint is refused with an upgrade link", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en;
  await signIn(EMAIL);
  api.setLintLimit(EMAIL, 0);
  await page.goto("/en/templates/lint/");
  await expect(page.getByText(m.lint.usage.remaining.replace("{remaining}", "0").replace("{limit}", "0"))).toBeVisible();
  await page.getByLabel(m.lint.bodyLabel, { exact: true }).fill("Your order shipped.");
  await page.getByRole("button", { name: m.lint.submit }).click();
  const alert = page.getByRole("alert");
  await expect(alert.getByText(m.lint.refused.lint_limit_reached.title)).toBeVisible();
  await expect(alert.getByRole("link", { name: m.lint.refused.upgrade })).toHaveAttribute("href", /\/en\/plan\/pricing\/?$/);
  expect(api.lints).toHaveLength(0);
});

test("disabled features are hidden: no AI review toggle, then no Lint at all", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en;
  api.setFeature("ai_lint", false);
  await signIn(EMAIL);
  await page.goto("/en/templates/lint/");
  await expect(page.getByLabel(m.lint.bodyLabel, { exact: true })).toBeVisible();
  await expect.poll(() => api.featureReads).toBeGreaterThan(0);
  await expect(page.getByLabel(m.lint.ai.toggleLabel, { exact: true })).toHaveCount(0);
  await page.getByLabel(m.lint.bodyLabel, { exact: true }).fill("Your order shipped.");
  await page.getByRole("button", { name: m.lint.submit }).click();
  await expect(page.getByText(m.lint.verdict.looks_utility.title)).toBeVisible();
  expect(api.lints[0]?.ai).toBeUndefined();

  api.setFeature("lint_rules", false);
  const reads = api.featureReads;
  await page.goto("/en/templates/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.templates.title);
  await expect.poll(() => api.featureReads).toBeGreaterThan(reads);
  await expect(page.getByRole("link", { name: m.templates.lintLink })).toHaveCount(0);
  await page.goto("/en/templates/lint/");
  await expect(page.getByText(m.lint.disabled.title)).toBeVisible();
  await expect(page.getByRole("button", { name: m.lint.submit })).toHaveCount(0);
});
