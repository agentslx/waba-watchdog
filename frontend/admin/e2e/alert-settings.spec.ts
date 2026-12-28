// Alert settings per locale: Alert threshold defaults and the Playbook editor
// (MSW fake `alerts` admin routes).
import { ADMIN_LOCALES, ADMIN_MESSAGES } from "@waba/i18n";
import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

async function expectNoHorizontalScroll(page: Page) {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
}

for (const locale of ADMIN_LOCALES) {
  const m = ADMIN_MESSAGES[locale];
  const th = m.alertSettings.thresholds;
  const pb = m.alertSettings.playbooks;

  test.describe(`Alert settings, locale ${locale}`, () => {
    test.beforeEach(async ({ signIn }) => {
      await signIn("op@watchdog.example", { locale });
    });

    test("set an Alert threshold default with a reason; it shows in the audit log", async ({ page, api }) => {
      await page.goto("/workspaces");
      await page.getByRole("navigation", { name: m.nav.label }).getByRole("link", { name: m.nav["alert-settings"] }).click();
      await expect(page).toHaveURL("/alert-settings");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.alertSettings.title);

      const table = page.getByRole("table", { name: th.tableLabel });
      const label = th.catalog.reclassification_min_severity.label;
      await table.getByRole("button", { name: th.changeLabel.replace("{name}", label) }).click();
      const drawer = page.getByRole("dialog", { name: th.drawerTitle });
      await drawer.getByLabel(th.valueLabel).selectOption("critical");
      await drawer.getByRole("button", { name: th.save }).click();
      await expect(drawer.getByText(th.reasonRequired)).toBeVisible();
      await drawer.getByLabel(th.reasonLabel).fill("Only critical to Channels");
      await drawer.getByRole("button", { name: th.save }).click();
      await expect(page.getByText(th.saved.replace("{name}", label))).toBeVisible();
      const row = table.getByRole("row").filter({ hasText: label });
      await expect(row.getByText(th.sourceAdmin)).toBeVisible();
      expect(api.thresholdAdmin.get("reclassification_min_severity")?.value).toBe("critical");

      await page.getByRole("navigation", { name: m.nav.label }).getByRole("link", { name: m.nav.audit }).click();
      const audit = page.getByRole("table", { name: m.audit.tableLabel });
      await expect(audit.getByText(m.audit.actions.thresholdSet)).toBeVisible();
      await expect(audit.getByText("Only critical to Channels")).toBeVisible();
    });

    test("edit a Playbook in Vietnamese, preview and save it", async ({ page, api }) => {
      await page.goto("/alert-settings");
      const table = page.getByRole("table", { name: pb.tableLabel });
      await table.getByRole("button", { name: pb.openLabel.replace("{name}", pb.variants.impending_marketing) }).click();
      await expect(page).toHaveURL("/alert-settings?open=impending_marketing");
      const drawer = page.getByRole("dialog", { name: pb.drawerTitle.replace("{name}", pb.variants.impending_marketing) });

      await drawer.getByLabel(pb.localeLabel).selectOption("vi");
      await drawer.getByLabel(pb.whatLabel, { exact: true }).fill("Mẫu {template} sắp chuyển sang Marketing.");
      await drawer.getByRole("button", { name: pb.preview }).click();
      const preview = drawer.getByRole("region", { name: pb.previewTitle.replace("{language}", "Tiếng Việt") });
      await expect(preview.getByText("Mẫu order_update sắp chuyển sang Marketing.")).toBeVisible();
      await expect(preview.getByText("Kiểm tra bằng Lint", { exact: true })).toBeVisible();

      await drawer.getByLabel(pb.reasonLabel).fill("Câu ngắn gọn hơn");
      await drawer.getByRole("button", { name: pb.save }).click();
      await expect(drawer.getByText(pb.saved.replace("{version}", "1"))).toBeVisible();
      await expect(drawer.getByRole("region", { name: pb.historyTitle }).getByText("Câu ngắn gọn hơn")).toBeVisible();
      expect(api.playbookVersions.get("impending_marketing")?.[0]?.customized_locales).toEqual(["vi"]);
      await page.keyboard.press("Escape");
      await expect(table.getByText(pb.version.replace("{version}", "1"))).toBeVisible();
    });

    test("Alert settings fit a 375px screen, also with the Playbook drawer open", async ({ page }) => {
      await page.setViewportSize({ width: 375, height: 800 });
      await page.goto("/alert-settings");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.alertSettings.title);
      await expect(page.getByRole("table", { name: pb.tableLabel })).toBeVisible();
      await expectNoHorizontalScroll(page);
      await page.goto("/alert-settings?open=applied_marketing");
      await expect(page.getByRole("dialog").getByLabel(pb.whatLabel, { exact: true })).toBeVisible();
      await expectNoHorizontalScroll(page);
    });
  });
}
