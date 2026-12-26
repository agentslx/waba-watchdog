import { describe, expect, it } from "vitest";
import { checkCatalogs } from "./catalog-check.ts";

const en = {
  nav: { alerts: "Alerts", templates: "Templates" },
  title: "Dashboard",
};

describe("checkCatalogs", () => {
  it("reports nothing when every locale has exactly the en keys", () => {
    const vi = { nav: { alerts: "Cảnh báo", templates: "Mẫu tin nhắn" }, title: "Tổng quan" };
    expect(checkCatalogs({ base: en, locales: { vi } })).toEqual([]);
  });

  it("reports keys missing from a locale and keys that en does not have", () => {
    const id = { nav: { alerts: "Peringatan" }, title: "Dasbor", old: "Lama" };
    expect(checkCatalogs({ base: en, locales: { id } })).toEqual([
      { locale: "id", key: "nav.templates", problem: "missing" },
      { locale: "id", key: "old", problem: "extra" },
    ]);
  });

  it("treats a string where en has a group (or the reverse) as a mismatch", () => {
    const es = { nav: "Navegación", title: { a: "x" } };
    expect(checkCatalogs({ base: en, locales: { "es-419": es } })).toEqual([
      { locale: "es-419", key: "nav.alerts", problem: "missing" },
      { locale: "es-419", key: "nav.templates", problem: "missing" },
      { locale: "es-419", key: "title", problem: "missing" },
      { locale: "es-419", key: "nav", problem: "extra" },
      { locale: "es-419", key: "title.a", problem: "extra" },
    ]);
  });

  it("reports empty translations", () => {
    const vi = { nav: { alerts: " ", templates: "Mẫu tin nhắn" }, title: "Tổng quan" };
    expect(checkCatalogs({ base: en, locales: { vi } })).toEqual([
      { locale: "vi", key: "nav.alerts", problem: "empty" },
    ]);
  });

  it("reports ICU arguments that differ from en, ignoring plural branch text", () => {
    const base = {
      open: "{count, plural, one {# open Alert} other {# open Alerts}} for {waba}",
      spend: "Spend today: {amount}",
    };
    const ptBR = {
      open: "{count, plural, one {# Alerta aberto} other {# Alertas abertos}} para {waba}",
      spend: "Gasto hoje: {valor}",
    };
    expect(checkCatalogs({ base, locales: { "pt-BR": ptBR } })).toEqual([
      {
        locale: "pt-BR",
        key: "spend",
        problem: "placeholders",
        detail: "expected {amount}, found {valor}",
      },
    ]);
  });

  it("reports never-translated glossary terms that a translation dropped", () => {
    const base = {
      reclass: "Meta moved this Template from Utility to Marketing.",
      service: "Customer service hours",
    };
    const zh = {
      reclass: "Meta 已将此模板从 Utility 调整为营销类。",
      // "service" is lowercase prose in en, not the Category name, so no issue.
      service: "客服时间",
    };
    expect(
      checkCatalogs({ base, locales: { "zh-CN": zh }, glossary: ["Meta", "Utility", "Marketing", "Service"] }),
    ).toEqual([{ locale: "zh-CN", key: "reclass", problem: "glossary", detail: "Marketing" }]);
  });
});
