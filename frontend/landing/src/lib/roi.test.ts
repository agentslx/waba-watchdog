import { describe, expect, it } from "vitest";
import { moneyAtRisk, parseVolume, planPaybackMultiple } from "./roi.ts";

// Rates from Meta's USD rate card effective 2026-10-01.
const BRAZIL = { marketingUsd: 0.0625, utilityUsd: 0.0068 };

describe("moneyAtRisk", () => {
  it("50,000 Utility messages a month reclassified in Brazil cost $2,785 more per month", () => {
    const risk = moneyAtRisk(50_000, BRAZIL);
    expect(risk.monthlyUsd).toBeCloseTo(2_785, 6);
  });

  it("a year of that is $33,420", () => {
    expect(moneyAtRisk(50_000, BRAZIL).yearlyUsd).toBeCloseTo(33_420, 6);
  });

  it("reports how many times more a Marketing message costs (Brazil about 9.2x)", () => {
    expect(moneyAtRisk(1, BRAZIL).priceMultiple).toBeCloseTo(9.19, 2);
  });

  it("treats an empty, negative or non-numeric volume as zero messages", () => {
    for (const volume of [Number.NaN, -500, Number.POSITIVE_INFINITY]) {
      expect(moneyAtRisk(volume, BRAZIL).monthlyUsd).toBe(0);
    }
  });

  it("never reports a negative risk when Marketing is not more expensive", () => {
    expect(moneyAtRisk(10_000, { marketingUsd: 0.01, utilityUsd: 0.02 }).monthlyUsd).toBe(0);
  });
});

describe("parseVolume", () => {
  it("reads the volume however the visitor groups digits", () => {
    for (const input of ["50000", "50,000", "50.000", "50 000"]) expect(parseVolume(input)).toBe(50_000);
  });

  it("rejects input without any digit", () => {
    expect(parseVolume("")).toBeNull();
    expect(parseVolume("many")).toBeNull();
  });
});

describe("planPaybackMultiple", () => {
  it("$2,785 at risk per month is about 57x the $49 Pro price", () => {
    expect(planPaybackMultiple(2_785, 49)).toBeCloseTo(56.8, 1);
  });

  it("is null for a free Plan", () => {
    expect(planPaybackMultiple(100, 0)).toBeNull();
  });
});
