// catalog.json is the copy of the Plan catalog the backend reads (Rust parity test).
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { catalogJson } from "./catalog-json.ts";

const FILE = new URL("../catalog.json", import.meta.url);

describe("catalog.json", () => {
  it("matches the TypeScript Plan catalog", () => {
    expect(readFileSync(FILE, "utf8"), "catalog.json is stale: run `pnpm --filter @saas-template/plans export:catalog`").toBe(
      catalogJson(),
    );
  });

  it("lists the 14-day Pro trial and Free in the backend format", () => {
    const parsed = JSON.parse(catalogJson());
    expect(parsed.trial_days).toBe(14);
    expect(parsed.trial_plan).toBe("pro");
    expect(parsed.plans[0]).toEqual({
      id: "free",
      contact_only: false,
      limits: { projects: 1, integrations: 1, metered_usage_usd: 300, history_days: 7, ai_credits_per_month: 0, members: 1 },
      features: ["dashboards", "email_alerts", "data_export"],
    });
  });

  it("marks Scale and Enterprise as contact-only and keeps unlimited and custom limits", () => {
    const plans = JSON.parse(catalogJson()).plans as { id: string; contact_only: boolean; limits: Record<string, unknown> }[];
    expect(plans.map((p) => p.id)).toEqual(["free", "starter", "pro", "agency", "scale", "enterprise"]);
    expect(plans.filter((p) => p.contact_only).map((p) => p.id)).toEqual(["scale", "enterprise"]);
    expect(plans[3]!.limits.integrations).toBe("unlimited");
    expect(plans[5]!.limits.members).toBe("custom");
  });

  it("carries the Agency project tiers for the Paddle quantities", () => {
    const agency = JSON.parse(catalogJson()).plans[3];
    expect(agency.extra_project).toEqual({ included: 10, monthly_usd: 9, bulk_from: 51, bulk_monthly_usd: 6, max: 1000 });
  });
});
