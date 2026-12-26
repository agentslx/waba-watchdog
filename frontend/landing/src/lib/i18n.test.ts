import { describe, expect, it } from "vitest";
import { createTranslator, getTranslator, homePath } from "./i18n.ts";

describe("translator", () => {
  it("fills ICU plurals per locale", () => {
    const t = getTranslator("en");
    expect(t("pricing.limitWabas", { count: 1 })).toBe("1 WABA");
    expect(t("pricing.limitWabas", { count: 3 })).toBe("3 WABAs");
  });

  it("works on a catalog section, as islands receive it", () => {
    const t = createTranslator({ roi: { perYear: "{amount} per year" } }, "en");
    expect(t("roi.perYear", { amount: "$10" })).toBe("$10 per year");
  });

  it("fails loudly on a missing key", () => {
    const t = createTranslator({ a: "x" } as Record<string, string>, "en");
    expect(() => t("b")).toThrow("missing message b");
  });
});

describe("homePath", () => {
  it("serves en at the root and other locales under their prefix", () => {
    expect(homePath("en")).toBe("/");
    expect(homePath("pt-BR")).toBe("/pt-BR/");
  });
});
