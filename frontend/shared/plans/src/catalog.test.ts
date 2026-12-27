import { describe, expect, it } from "vitest";
import {
  agencyPrice,
  annualSavingsUsd,
  cycleOffered,
  MAX_REGIONAL_DISCOUNT,
  PLANS,
  planPrice,
  REGIONAL_BANDS,
  regionalUsd,
} from "./catalog.ts";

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
  it("10 WABAs cost the $149 base", () => {
    expect(agencyPrice(10, "monthly").totalUsd).toBe(149);
  });

  it("each WABA after the 10th adds $9 per month", () => {
    expect(agencyPrice(12, "monthly").totalUsd).toBe(167);
  });

  it("WABAs from the 51st on add $6 per month", () => {
    // 149 + 40 x 9 + 10 x 6
    expect(agencyPrice(60, "monthly").totalUsd).toBe(569);
  });

  it("annual billing charges 10 months for 12 ($1,490 base, $90 per extra WABA)", () => {
    expect(agencyPrice(11, "annual").totalUsd).toBe(1_580);
  });

  it("fewer than 10 WABAs still cost the base", () => {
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

describe("regional bands", () => {
  it("bands A, B and C take 0%, 30% and 50% off, up to 50%", () => {
    expect(REGIONAL_BANDS.map((b) => [b.id, b.percentOff])).toEqual([
      ["A", 0],
      ["B", 30],
      ["C", 50],
    ]);
    expect(MAX_REGIONAL_DISCOUNT).toBe(0.5);
  });

  it("lists each country in at most one band, as ISO alpha-2 codes; A is everything else", () => {
    const all = REGIONAL_BANDS.flatMap((b) => b.countries);
    expect(new Set(all).size).toBe(all.length);
    expect(all.every((c) => /^[A-Z]{2}$/.test(c))).toBe(true);
    expect(REGIONAL_BANDS[0]!.countries).toEqual([]);
    expect(REGIONAL_BANDS[1]!.countries).toContain("BR");
    expect(REGIONAL_BANDS[2]!.countries).toContain("IN");
  });

  it("rounds a regional amount to whole dollars (half up)", () => {
    expect(regionalUsd(49, "A")).toBe(49);
    expect(regionalUsd(49, "B")).toBe(34);
    expect(regionalUsd(49, "C")).toBe(25);
    expect(regionalUsd(9, "C")).toBe(5);
  });

  it("regional annual billing is 10 regional months", () => {
    expect(planPrice("pro", "monthly", "C")).toEqual({ totalUsd: 25, perMonthUsd: 25 });
    expect(planPrice("pro", "annual", "B")?.totalUsd).toBe(340);
    expect(planPrice("pro", "annual", "A")?.totalUsd).toBe(490);
  });

  it("Agency's base and per-WABA prices are regional too", () => {
    // 104 + 40 x 6 + 10 x 4
    expect(agencyPrice(60, "monthly", "B").totalUsd).toBe(384);
    // 750 + 1 x 50
    expect(agencyPrice(11, "annual", "C").totalUsd).toBe(800);
  });

  it("offers no monthly price under $15: discounted Starter is annual-only", () => {
    expect(cycleOffered("starter", "monthly", "A")).toBe(true);
    expect(cycleOffered("starter", "monthly", "B")).toBe(false);
    expect(cycleOffered("starter", "monthly", "C")).toBe(false);
    expect(cycleOffered("starter", "annual", "C")).toBe(true);
    expect(cycleOffered("pro", "monthly", "C")).toBe(true);
    expect(cycleOffered("free", "monthly", "C")).toBe(true);
    for (const band of REGIONAL_BANDS)
      for (const plan of PLANS)
        if (plan.pricing.kind === "fixed" && plan.pricing.monthlyUsd > 0 && cycleOffered(plan.id, "monthly", band.id))
          expect(planPrice(plan.id, "monthly", band.id)!.totalUsd).toBeGreaterThanOrEqual(15);
  });
});
