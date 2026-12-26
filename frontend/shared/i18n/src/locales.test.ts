import { describe, expect, it } from "vitest";
import { matchLocale } from "./locales.ts";

describe("matchLocale", () => {
  it("picks an exact launch locale", () => {
    expect(matchLocale(["pt-BR", "en"])).toBe("pt-BR");
    expect(matchLocale(["zh-CN"])).toBe("zh-CN");
  });

  it("maps regional variants to the launch locale of the same language", () => {
    expect(matchLocale(["es-MX"])).toBe("es-419");
    expect(matchLocale(["es"])).toBe("es-419");
    expect(matchLocale(["pt-PT"])).toBe("pt-BR");
    expect(matchLocale(["zh"])).toBe("zh-CN");
    expect(matchLocale(["vi-VN"])).toBe("vi");
    expect(matchLocale(["en-GB"])).toBe("en");
  });

  it("is case-insensitive and respects preference order", () => {
    expect(matchLocale(["fr-FR", "ID", "en"])).toBe("id");
  });

  it("falls back to en when nothing matches", () => {
    expect(matchLocale(["ja-JP", "ko"])).toBe("en");
    expect(matchLocale([])).toBe("en");
  });
});
