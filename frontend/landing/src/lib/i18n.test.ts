import { describe, expect, it } from "vitest";
import { createTranslator, getTranslator, homePath } from "./i18n.ts";

describe("translator", () => {
  it("fills ICU plurals per locale", () => {
    const t = getTranslator("en");
    expect(t("pricing.limitProjects", { count: 1 })).toBe("1 project");
    expect(t("pricing.limitProjects", { count: 3 })).toBe("3 projects");
  });

  it("works on a catalog section, as islands receive it", () => {
    const t = createTranslator({ pricing: { billedYearly: "{amount} billed yearly" } }, "en");
    expect(t("pricing.billedYearly", { amount: "$10" })).toBe("$10 billed yearly");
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
