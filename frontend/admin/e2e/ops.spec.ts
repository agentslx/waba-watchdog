// Operator tools per locale: Plan override in the Workspace drawer, feature
// flags, audit log, system health (MSW fake API).
import { ADMIN_LOCALES, ADMIN_MESSAGES } from "@waba/i18n";
import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

async function expectNoHorizontalScroll(page: Page) {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
}

for (const locale of ADMIN_LOCALES) {
  const m = ADMIN_MESSAGES[locale];

  test.describe(`operator tools, locale ${locale}`, () => {
    test.beforeEach(async ({ api, signIn }) => {
      api.seed("ann@acme.example");
      api.seedPlan("ws_001");
      api.health = [{ day: "2027-01-05", counters: { job_error: 3 } }];
      await signIn("op@watchdog.example", { locale });
    });

    test("override a Plan from the Workspace drawer, then see it in the audit log", async ({ page }) => {
      await page.goto("/workspaces?open=ws_001");
      const drawer = page.getByRole("dialog", { name: m.workspaces.detail.title });
      await expect(drawer.getByRole("heading", { name: m.plan.title })).toBeVisible();
      await expect(drawer.getByText(m.plan.noOverrides)).toBeVisible();

      await drawer.getByLabel(m.plan.targetLabel).selectOption("plan");
      await drawer.getByLabel(m.plan.valueLabel).selectOption("agency");
      await drawer.getByLabel(m.plan.reasonLabel).fill("Agency pilot");
      await drawer.getByRole("button", { name: m.plan.submit }).click();
      await expect(drawer.getByText(m.plan.saved)).toBeVisible();
      await expect(drawer.getByRole("list", { name: m.plan.overridesTitle })).toContainText("Agency pilot");
      await page.keyboard.press("Escape");

      await page.getByRole("navigation", { name: m.nav.label }).getByRole("link", { name: m.nav.audit }).click();
      await expect(page).toHaveURL("/audit");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.audit.title);
      const table = page.getByRole("table", { name: m.audit.tableLabel });
      await expect(table.getByText(m.audit.actions.overrideSet)).toBeVisible();
      await expect(table.getByText("Agency pilot")).toBeVisible();
    });

    test("set and toggle a feature flag", async ({ page }) => {
      await page.goto("/flags");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.flags.title);
      await expect(page.getByText(m.flags.emptyTitle)).toBeVisible();
      await page.getByLabel(m.flags.nameLabel).fill("new_dashboard");
      await page.getByRole("button", { name: m.flags.submit }).click();
      const table = page.getByRole("table", { name: m.flags.tableLabel });
      await expect(table.getByText("new_dashboard")).toBeVisible();
      await expect(table.getByText(m.flags.on, { exact: true })).toBeVisible();
      await table.getByRole("button", { name: new RegExp(`^${m.flags.turnOff} new_dashboard`) }).click();
      await expect(table.getByText(m.flags.off, { exact: true })).toBeVisible();
      await expectNoHorizontalScroll(page);
    });

    test("system health shows counters and the AWS free tier section", async ({ page }) => {
      await page.goto("/health");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.health.title);
      const table = page.getByRole("table", { name: m.health.tableLabel });
      await expect(table.getByText(m.health.counters.job_error)).toBeVisible();
      await expect(page.getByRole("heading", { name: m.health.freeTierTitle })).toBeVisible();
      await expect(page.getByText(m.health.freeTierNotConnected)).toBeVisible();
    });

    test("operator pages fit a 375px screen", async ({ page }) => {
      await page.setViewportSize({ width: 375, height: 800 });
      for (const path of ["/flags", "/audit", "/health"]) {
        await page.goto(path);
        await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
        await expectNoHorizontalScroll(page);
      }
    });
  });
}
