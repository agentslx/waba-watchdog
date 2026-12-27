import { afterEach, describe, expect, it, vi } from "vitest";
import { browserTimeZone, currencyOptions, timeZoneOptions } from "./settings-options";

function browserZoneIs(timeZone: string) {
  const real = Intl.DateTimeFormat.prototype.resolvedOptions;
  vi.spyOn(Intl.DateTimeFormat.prototype, "resolvedOptions").mockImplementation(function (this: Intl.DateTimeFormat) {
    return { ...real.call(this), timeZone };
  });
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("settings options", () => {
  it("lists UTC first and labels zones with their offset", () => {
    const zones = timeZoneOptions("en");
    expect(zones[0]!.value).toBe("UTC");
    expect(zones.find((z) => z.value === "Asia/Jakarta")!.label).toBe("(GMT+07:00) Asia/Jakarta");
  });

  it("lists modern zone names only, never the old aliases", () => {
    const values = timeZoneOptions("en").map((z) => z.value);
    expect(values).toEqual(expect.arrayContaining(["Asia/Ho_Chi_Minh", "Asia/Kolkata", "Europe/Kyiv", "America/Argentina/Buenos_Aires"]));
    for (const old of ["Asia/Saigon", "Asia/Calcutta", "Europe/Kiev", "America/Buenos_Aires", "Asia/Rangoon"]) {
      expect(values).not.toContain(old);
    }
    expect(timeZoneOptions("en", ["Asia/Saigon"]).map((z) => z.value)).not.toContain("Asia/Saigon");
  });

  it.each([
    ["Asia/Ho_Chi_Minh", "Asia/Ho_Chi_Minh"],
    ["Asia/Saigon", "Asia/Ho_Chi_Minh"],
    ["Asia/Kolkata", "Asia/Kolkata"],
    ["Asia/Calcutta", "Asia/Kolkata"],
    ["Mars/Olympus_Mons", "UTC"],
  ])("browser zone %s preselects %s", (reported, expected) => {
    browserZoneIs(reported);
    expect(browserTimeZone()).toBe(expected);
  });

  it("offers real currencies only, named in the UI locale", () => {
    const codes = currencyOptions("en").map((c) => c.value);
    expect(codes).toEqual(expect.arrayContaining(["USD", "VND", "BRL", "XOF"]));
    expect(codes).not.toContain("XAU");
    expect(currencyOptions("vi").find((c) => c.value === "VND")!.label).toMatch(/^VND · .*Việt Nam/);
  });
});
