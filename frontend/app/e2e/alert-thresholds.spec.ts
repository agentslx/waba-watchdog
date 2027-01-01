// Alert thresholds (ticket 40) on the Workspace settings page over the MSW-mocked `alerts`
// API: set an override, it stays after a reload (mock state), clear it back to the
// default; per locale (en + vi) and at 390 px width.
import { APP_MESSAGES } from "@waba/i18n";
import { expect, test } from "./fixtures";

const SEVERITY = "reclassification_min_severity";
const FIRST_SEEN = "reclassification_notify_first_seen";

for (const locale of ["en", "vi"] as const) {
  const m = APP_MESSAGES[locale].alertThresholds;

  test(`set, reload and clear an Alert threshold (${locale})`, async ({ page, signIn }) => {
    await signIn(`thresholds-${locale}@acme.example`);
    await page.goto(`/${locale}/settings/`);
    await expect(page.getByRole("heading", { level: 2, name: m.title })).toBeVisible();

    const row = page.getByRole("form", { name: m.items[SEVERITY].label });
    await expect(row.getByText(m.source.default, { exact: true })).toBeVisible();
    await row.getByRole("combobox", { name: m.items[SEVERITY].label }).selectOption("warning");
    await row.getByRole("button", { name: m.save }).click();
    await expect(row.getByText(m.saved)).toBeVisible();
    await expect(row.getByText(m.source.workspace, { exact: true })).toBeVisible();

    const bool = page.getByRole("form", { name: m.items[FIRST_SEEN].label });
    await bool.getByRole("checkbox", { name: m.items[FIRST_SEEN].label }).check();
    await bool.getByRole("button", { name: m.save }).click();
    await expect(bool.getByText(m.saved)).toBeVisible();

    await page.reload();
    // The session is restored from the refresh cookie first; give a loaded machine time.
    await expect(row.getByRole("combobox", { name: m.items[SEVERITY].label })).toHaveValue("warning", { timeout: 15_000 });
    await expect(row.getByText(m.source.workspace, { exact: true })).toBeVisible();
    await expect(bool.getByRole("checkbox", { name: m.items[FIRST_SEEN].label })).toBeChecked();

    await row.getByRole("button", { name: m.useDefault }).click();
    await expect(row.getByText(m.cleared)).toBeVisible();
    await expect(row.getByRole("combobox", { name: m.items[SEVERITY].label })).toHaveValue("info");
    await expect(row.getByText(m.source.default, { exact: true })).toBeVisible();
  });
}

test("Alert thresholds fit a 390 px screen and are read-only for non-owners", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en.alertThresholds;
  await page.setViewportSize({ width: 390, height: 844 });
  api.setThresholdsEditable(false);
  api.addThreshold({
    key: "frequency_cap_window_minutes",
    rule: "frequency_cap",
    kind: "int",
    min: 15,
    max: 15,
    unit: "minutes",
    code_default: 15,
    default: 15,
    override: null,
    value: 15,
    source: "code",
  });
  await signIn("thresholds-narrow@acme.example");
  await page.goto("/en/settings/");
  const thresholds = page.getByRole("region", { name: m.title });
  await expect(thresholds.getByText(m.readOnly)).toBeVisible();
  await expect(thresholds.getByRole("combobox", { name: m.items[SEVERITY].label })).toBeDisabled();
  // The fixed-range Frequency-Cap window is a disabled value, and no row has Save or Use default.
  const fixed = thresholds.getByRole("form", { name: m.items.frequency_cap_window_minutes.label });
  await expect(fixed.getByRole("spinbutton", { name: m.items.frequency_cap_window_minutes.label })).toBeDisabled();
  await expect(fixed.getByRole("spinbutton", { name: m.items.frequency_cap_window_minutes.label })).toHaveValue("15");
  await expect(thresholds.getByRole("button", { name: m.save, exact: true })).toHaveCount(0);
  await expect(thresholds.getByRole("button", { name: m.useDefault, exact: true })).toHaveCount(0);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});
