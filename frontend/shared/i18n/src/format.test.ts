import { describe, expect, it } from "vitest";
import { formatCurrency, formatDate, formatDateTime, formatNumber, formatPercent } from "./format.ts";

// Intl output uses non-breaking spaces; normalize so expectations stay readable.
const plain = (s: string) => s.replace(/[\u00a0\u202f]/g, " ");

describe("formatCurrency", () => {
  it("formats Estimated Spend in the Workspace Currency for each locale", () => {
    expect(plain(formatCurrency("en", 1234.5, "USD"))).toBe("$1,234.50");
    expect(plain(formatCurrency("pt-BR", 1234.5, "BRL"))).toBe("R$ 1.234,50");
    expect(plain(formatCurrency("vi", 1234567, "VND"))).toBe("1.234.567 ₫");
  });

  it("accepts precision options for headline amounts and per-message rates", () => {
    expect(formatCurrency("en", 2785.4, "USD", { maximumFractionDigits: 0 })).toBe("$2,785");
    expect(formatCurrency("en", 0.0557, "USD", { maximumFractionDigits: 4 })).toBe("$0.0557");
  });
});

describe("formatNumber", () => {
  it("groups digits the way each locale expects", () => {
    expect(formatNumber("en", 1234567.891)).toBe("1,234,567.891");
    expect(formatNumber("es-419", 1234567.891)).toBe("1,234,567.891");
    expect(formatNumber("id", 1234567.891)).toBe("1.234.567,891");
    expect(formatNumber("vi", 1234567)).toBe("1.234.567");
  });
});

describe("formatPercent", () => {
  it("formats a ratio as a percentage with at most one decimal", () => {
    expect(formatPercent("en", 0.1234)).toBe("12.3%");
    expect(plain(formatPercent("pt-BR", 0.05))).toBe("5%");
    expect(plain(formatPercent("id", 0.1234))).toBe("12,3%");
  });
});

describe("formatDate", () => {
  // 2026-03-01 02:30 UTC is still Feb 28 in São Paulo (UTC-3).
  const instant = new Date("2026-03-01T02:30:00Z");

  it("shows the calendar date in the Workspace time zone", () => {
    expect(formatDate("en", instant, "America/Sao_Paulo")).toBe("Feb 28, 2026");
    expect(formatDate("pt-BR", instant, "America/Sao_Paulo")).toBe("28 de fev. de 2026");
    expect(formatDate("zh-CN", instant, "Asia/Shanghai")).toBe("2026年3月1日");
  });

  it("accepts ISO strings from the API", () => {
    expect(formatDate("en", "2026-03-01T02:30:00Z", "UTC")).toBe("Mar 1, 2026");
  });
});

describe("formatDateTime", () => {
  it("includes the local time in the Workspace time zone", () => {
    const instant = new Date("2026-03-01T02:30:00Z");
    expect(plain(formatDateTime("en", instant, "Asia/Ho_Chi_Minh"))).toBe("Mar 1, 2026, 9:30 AM");
    expect(plain(formatDateTime("vi", instant, "Asia/Ho_Chi_Minh"))).toBe("09:30 1 thg 3, 2026");
  });
});
