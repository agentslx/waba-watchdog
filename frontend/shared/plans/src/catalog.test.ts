import { describe, expect, it } from "vitest";
import { agencyPrice, annualSavingsUsd, PLANS, planPrice } from "./catalog.ts";

describe("planPrice", () => {
  it("Pro costs $49 per month on monthly billing", () => {
    expect(planPrice("pro", "monthly")).toEqual({ totalUsd: 49, perMonthUsd: 49 });
  });

  it("annual Starter is billed $190 once a year, about $15.83 per month", () => {
    const price = planPrice("starter", "annual");
    expect(price?.totalUsd).toBe(190);
    expect(price?.perMonthUsd).toBeCloseTo(15.83, 2);
  });

  it("Free costs nothing on either cycle", () => {
    expect(planPrice("free", "monthly")).toEqual({ totalUsd: 0, perMonthUsd: 0 });
    expect(planPrice("free", "annual")).toEqual({ totalUsd: 0, perMonthUsd: 0 });
  });

  it("Scale and Enterprise have no public price (Contact us)", () => {
    expect(planPrice("scale", "monthly")).toBeNull();
    expect(planPrice("enterprise", "annual")).toBeNull();
  });
});

describe("annualSavingsUsd", () => {
  it("annual Pro saves two months ($98) against paying monthly", () => {
    expect(annualSavingsUsd("pro")).toBe(98);
  });

  it("Free and Contact-us Plans have no savings", () => {
    expect(annualSavingsUsd("free")).toBe(0);
    expect(annualSavingsUsd("scale")).toBe(0);
  });
});

describe("agencyPrice", () => {
  it("10 projects cost the $149 base", () => {
    expect(agencyPrice(10, "monthly").totalUsd).toBe(149);
  });

  it("each project after the 10th adds $9 per month", () => {
    expect(agencyPrice(12, "monthly").totalUsd).toBe(167);
  });

  it("projects from the 51st on add $6 per month", () => {
    // 149 + 40 x 9 + 10 x 6
    expect(agencyPrice(60, "monthly").totalUsd).toBe(569);
  });

  it("annual billing charges 10 months for 12 ($1,490 base, $90 per extra project)", () => {
    expect(agencyPrice(11, "annual").totalUsd).toBe(1_580);
  });

  it("fewer than 10 projects still cost the base", () => {
    expect(agencyPrice(3, "monthly").totalUsd).toBe(149);
  });
});

describe("catalog", () => {
  it("highlights exactly one Plan, Pro", () => {
    expect(PLANS.filter((p) => p.highlighted).map((p) => p.id)).toEqual(["pro"]);
  });

  it("has no paid monthly price under $15", () => {
    const paid = PLANS.flatMap((p) => (p.pricing.kind === "fixed" && p.pricing.monthlyUsd > 0 ? [p.pricing.monthlyUsd] : []));
    expect(Math.min(...paid)).toBeGreaterThanOrEqual(15);
  });
});
