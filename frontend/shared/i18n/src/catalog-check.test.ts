import { describe, expect, it } from "vitest";
import { checkCatalogs } from "./catalog-check.ts";

const en = {
  nav: { projects: "Projects", reports: "Reports" },
  title: "Dashboard",
};

describe("checkCatalogs", () => {
  it("reports nothing when every locale has exactly the en keys", () => {
    const vi = { nav: { projects: "Dự án", reports: "Báo cáo" }, title: "Tổng quan" };
    expect(checkCatalogs({ base: en, locales: { vi } })).toEqual([]);
  });

  it("reports keys missing from a locale and keys that en does not have", () => {
    const id = { nav: { projects: "Proyek" }, title: "Dasbor", old: "Lama" };
    expect(checkCatalogs({ base: en, locales: { id } })).toEqual([
      { locale: "id", key: "nav.reports", problem: "missing" },
      { locale: "id", key: "old", problem: "extra" },
    ]);
  });

  it("treats a string where en has a group (or the reverse) as a mismatch", () => {
    const es = { nav: "Navegación", title: { a: "x" } };
    expect(checkCatalogs({ base: en, locales: { "es-419": es } })).toEqual([
      { locale: "es-419", key: "nav.projects", problem: "missing" },
      { locale: "es-419", key: "nav.reports", problem: "missing" },
      { locale: "es-419", key: "title", problem: "missing" },
      { locale: "es-419", key: "nav", problem: "extra" },
      { locale: "es-419", key: "title.a", problem: "extra" },
    ]);
  });

  it("reports empty translations", () => {
    const vi = { nav: { projects: " ", reports: "Báo cáo" }, title: "Tổng quan" };
    expect(checkCatalogs({ base: en, locales: { vi } })).toEqual([
      { locale: "vi", key: "nav.projects", problem: "empty" },
    ]);
  });

  it("reports ICU arguments that differ from en, ignoring plural branch text", () => {
    const base = {
      open: "{count, plural, one {# open project} other {# open projects}} for {name}",
      spend: "Spend today: {amount}",
    };
    const ptBR = {
      open: "{count, plural, one {# projeto aberto} other {# projetos abertos}} para {name}",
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
      connect: "Connect Slack and Acme Drive to your Workspace.",
      drive: "Your drive is almost full",
    };
    const zh = {
      connect: "将 Slack 和 Acme 云盘连接到您的工作区。",
      // "drive" is lowercase prose in en, not the brand name, so no issue.
      drive: "您的存储空间即将用尽",
    };
    expect(checkCatalogs({ base, locales: { "zh-CN": zh }, glossary: ["Slack", "Acme Drive"] })).toEqual([
      { locale: "zh-CN", key: "connect", problem: "glossary", detail: "Acme Drive" },
    ]);
  });
});
