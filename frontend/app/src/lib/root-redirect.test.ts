import { matchLocale } from "@saas-template/i18n";
import { describe, expect, it } from "vitest";
import { rootRedirectScript } from "./root-redirect";

function run(languages: readonly string[] | undefined, language = "", search = "", hash = "") {
  let target = "";
  const fakeWindow = {
    navigator: { languages, language },
    location: { search, hash, replace: (url: string) => (target = url) },
  };
  new Function("window", rootRedirectScript())(fakeWindow);
  return target;
}

describe("rootRedirectScript", () => {
  it.each([[["pt-BR", "en"]], [["es-MX"]], [["pt-PT"]], [["zh"]], [["vi-VN"]], [["fr", "de"]], [["fr", "id-ID"]], [[]]])(
    "picks the same locale as matchLocale for %j",
    (languages) => {
      expect(run(languages)).toBe(`/${matchLocale(languages)}/`);
    },
  );

  it("falls back to navigator.language, then en", () => {
    expect(run(undefined, "vi")).toBe("/vi/");
    expect(run(undefined)).toBe("/en/");
  });

  it("keeps the query and hash", () => {
    expect(run(["en"], "", "?auth_error=x", "#top")).toBe("/en/?auth_error=x#top");
  });
});
