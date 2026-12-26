import { describe, expect, it } from "vitest";
import { currencyOptions, timeZoneOptions } from "./settings-options";

describe("settings options", () => {
  it("lists UTC first and labels zones with their offset", () => {
    const zones = timeZoneOptions("en");
    expect(zones[0]!.value).toBe("UTC");
    expect(zones.find((z) => z.value === "Asia/Jakarta")!.label).toBe("(GMT+07:00) Asia/Jakarta");
  });

  it("offers real currencies only, named in the UI locale", () => {
    const codes = currencyOptions("en").map((c) => c.value);
    expect(codes).toEqual(expect.arrayContaining(["USD", "VND", "BRL", "XOF"]));
    expect(codes).not.toContain("XAU");
    expect(currencyOptions("vi").find((c) => c.value === "VND")!.label).toMatch(/^VND · .*Việt Nam/);
  });
});
