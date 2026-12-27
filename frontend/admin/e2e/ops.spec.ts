// Operator tools per locale: Plan override in the Workspace drawer, feature
// flags, audit log, system health, Discount Codes and the founding-member offer,
// Rate Card versions (MSW fake API).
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

    test("lists the flag catalog and overrides a flag with a reason", async ({ page }) => {
      await page.goto("/flags");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.flags.title);
      const table = page.getByRole("table", { name: m.flags.tableLabel });
      const aiRow = table.getByRole("row").filter({ hasText: "ai_lint" });
      await expect(aiRow.getByText(m.flags.catalog.ai_lint)).toBeVisible();
      await expect(aiRow.getByText(m.flags.costlyBadge, { exact: true })).toBeVisible();
      // Default off, nothing set, off in effect.
      await expect(aiRow.getByText(m.flags.off, { exact: true })).toHaveCount(2);

      await aiRow.getByRole("button", { name: m.flags.change }).click();
      await expect(page.getByLabel(m.flags.flagLabel, { exact: true })).toHaveValue("ai_lint");
      await page.getByLabel(m.flags.scopeLabel, { exact: true }).selectOption("workspace");
      await page.getByLabel(m.flags.workspaceLabel, { exact: true }).fill("ws_pilot");
      await page.getByRole("button", { name: m.flags.submit }).click();
      await expect(page.getByText(m.flags.reasonRequired)).toBeVisible();
      await page.getByLabel(m.flags.reasonLabel, { exact: true }).fill("Pilot");
      await page.getByRole("button", { name: m.flags.submit }).click();
      await expect(aiRow.getByText("ws_pilot")).toBeVisible();
      await expect(aiRow.getByText(m.flags.on, { exact: true })).toBeVisible();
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

    test("create, edit and expire a Discount Code; set up the founding-member offer", async ({ page, api }) => {
      await page.goto("/discounts");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.discounts.title);
      const founding = page.getByRole("region", { name: m.founding.title });
      await founding.getByRole("button", { name: m.founding.setUp }).click();
      await expect(founding.getByText(m.founding.setUpDone)).toBeVisible();
      await expect(founding.getByRole("meter", { name: m.founding.meterLabel })).toBeVisible();

      await page.getByRole("button", { name: m.discounts.new }).click();
      const form = page.getByRole("dialog", { name: m.discounts.newTitle });
      await form.getByLabel(m.discounts.codeLabel).fill("summer10");
      await form.getByLabel(m.discounts.percentLabel).fill("10");
      await form.getByRole("button", { name: m.discounts.create }).click();
      const drawer = page.getByRole("dialog", { name: m.discounts.detailTitle });
      await expect(drawer.getByRole("status")).toContainText("SUMMER10");

      await drawer.getByLabel(m.discounts.percentLabel).fill("15");
      await drawer.getByRole("button", { name: m.discounts.save }).click();
      await expect(drawer.getByRole("status")).toContainText("SUMMER10");
      expect(api.discounts[0]?.percent).toBe(15);

      await drawer.getByRole("button", { name: m.discounts.expire }).click();
      await drawer.getByRole("button", { name: m.discounts.expireConfirmButton }).click();
      await expect(drawer.getByText(m.discounts.notActive)).toBeVisible();
      await page.keyboard.press("Escape");
      const table = page.getByRole("table", { name: m.discounts.tableLabel });
      await expect(table.getByText("SUMMER10")).toBeVisible();
      await expect(table.getByText(m.discounts.status.expired)).toBeVisible();
    });

    test("upload a Rate Card version, open its rates, see it in the audit log", async ({ page, api }) => {
      api.seedRateCard("2026-10-01");
      await page.goto("/rate-cards");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.rateCards.title);
      const table = page.getByRole("table", { name: m.rateCards.tableLabel });
      await expect(table.getByText(m.rateCards.status.active)).toBeVisible();

      await page.getByRole("button", { name: m.rateCards.upload }).click();
      const form = page.getByRole("dialog", { name: m.rateCards.uploadTitle });
      await form.getByLabel(m.rateCards.dateLabel).fill("2027-04-01");
      await form.getByLabel(m.rateCards.fileLabel).setInputFiles({
        name: "rates.csv",
        mimeType: "text/csv",
        buffer: Buffer.from(
          "market,countries,currency,marketing,utility,authentication,authentication_international\nIndia,IN,USD,0.0118,0.0014,0.0014,0.028\nOther,*,USD,0.06,,,\n",
        ),
      });
      await form.getByLabel(m.rateCards.reasonLabel).fill("Meta April card");
      await form.getByRole("button", { name: m.rateCards.submit }).click();

      const detail = page.getByRole("dialog", { name: m.rateCards.detailTitle });
      const rates = detail.getByRole("table", { name: m.rateCards.ratesLabel });
      await expect(rates.getByRole("row", { name: /India/ })).toBeVisible();
      await expect(rates.getByText(m.rateCards.everyOtherCountry)).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(table.getByText(m.rateCards.status.scheduled)).toBeVisible();

      await page.goto("/audit");
      const audit = page.getByRole("table", { name: m.audit.tableLabel });
      await expect(audit.getByText(m.audit.actions.rateCardUploaded)).toBeVisible();
      await expect(audit.getByText("Meta April card")).toBeVisible();
    });

    test("edit a Lint rule per language, add one, delete one; changes show in the audit log", async ({ page, api }) => {
      await page.goto("/workspaces");
      await page.getByRole("navigation", { name: m.nav.label }).getByRole("link", { name: m.nav["lint-rules"] }).click();
      await expect(page).toHaveURL("/lint-rules");
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(m.lintRules.title);

      await page.getByLabel(m.lintRules.languageLabel).selectOption("vi");
      await expect(page).toHaveURL("/lint-rules?language=vi");
      const table = page.getByRole("table", { name: m.lintRules.tableLabel.replace("{language}", "Tiếng Việt") });
      await table.getByRole("button", { name: m.lintRules.openRule.replace("{id}", "promotion") }).click();
      const drawer = page.getByRole("dialog", { name: m.lintRules.editTitle });
      await expect(drawer.getByLabel(m.lintRules.termsLabel)).toHaveValue("khuyến mãi\nưu đãi đặc biệt");
      await drawer.getByLabel(m.lintRules.termsLabel).fill("khuyến mãi\nưu đãi đặc biệt\nxả kho");
      await drawer.getByLabel(m.lintRules.reasonLabel).fill("Thêm cụm từ mùa Tết");
      await drawer.getByRole("button", { name: m.lintRules.save }).click();
      await expect(page.getByText(m.lintRules.saved.replace("{id}", "promotion"))).toBeVisible();
      expect(api.lintRules.get("vi")!.find((r) => r.id === "promotion")!.terms).toEqual(["khuyến mãi", "ưu đãi đặc biệt", "xả kho"]);

      await page.getByRole("button", { name: m.lintRules.new }).click();
      const create = page.getByRole("dialog", { name: m.lintRules.newTitle.replace("{language}", "Tiếng Việt") });
      await create.getByLabel(m.lintRules.idLabel).fill("freeship");
      await create.getByLabel(m.lintRules.signalLabel).selectOption("discount");
      await create.getByLabel(m.lintRules.termsLabel).fill("freeship\nmiễn phí vận chuyển");
      await create.getByLabel(m.lintRules.rewriteLabel).fill("Chỉ nêu phí vận chuyển của đơn hàng này.");
      await create.getByRole("button", { name: m.lintRules.create }).click();
      await expect(table.getByText("freeship")).toBeVisible();

      await table.getByRole("button", { name: m.lintRules.openRule.replace("{id}", "emoji") }).click();
      await drawer.getByRole("button", { name: m.lintRules.delete }).click();
      await drawer.getByRole("button", { name: m.lintRules.deleteConfirmButton }).click();
      await expect(page.getByText(m.lintRules.deleted.replace("{id}", "emoji"))).toBeVisible();
      await expect(table.getByText("emoji", { exact: true })).toHaveCount(0);
      await expectNoHorizontalScroll(page);

      await page.getByRole("navigation", { name: m.nav.label }).getByRole("link", { name: m.nav.audit }).click();
      const audit = page.getByRole("table", { name: m.audit.tableLabel });
      await expect(audit.getByText(m.audit.actions.lintRuleSet).first()).toBeVisible();
      await expect(audit.getByText(m.audit.actions.lintRuleDeleted)).toBeVisible();
    });

    test("operator pages fit a 375px screen", async ({ page, api }) => {
      api.seedDiscount("WELCOME20", { usage_limit: 100, times_used: 12 });
      api.seedRateCard("2026-10-01");
      await page.setViewportSize({ width: 375, height: 800 });
      for (const path of ["/flags", "/audit", "/health", "/discounts", "/rate-cards", "/lint-rules"]) {
        await page.goto(path);
        await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
        await expectNoHorizontalScroll(page);
      }
    });
  });
}
