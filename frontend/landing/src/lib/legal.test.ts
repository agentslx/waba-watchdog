import en from "@saas-template/i18n/messages/legal/en.json" with { type: "json" };
import { describe, expect, it } from "vitest";
import { LANDING_LOCALES } from "./i18n.ts";
import { LEGAL_DOCS, legalDoc, type LegalSlug } from "./legal.ts";
import { LEGAL_VALUES } from "./legal-config.ts";
import { COOKIES, SUBPROCESSORS } from "./legal-tables.ts";
import { splitEmails } from "./text.ts";

const SLUGS = Object.keys(LEGAL_DOCS) as LegalSlug[];

describe("legal documents", () => {
  it("resolve in every locale with every placeholder filled from legal-config", () => {
    for (const locale of LANDING_LOCALES) {
      for (const slug of SLUGS) {
        const doc = legalDoc(locale, slug);
        expect(doc.title).not.toBe("");
        expect(doc.sections.length).toBeGreaterThan(0);
        for (const s of doc.sections) expect(s.blocks.length).toBeGreaterThan(0);
      }
    }
  });

  it("only use placeholders that legal-config defines", () => {
    const used = new Set(JSON.stringify(en).match(/\{[A-Z_]+\}/g)?.map((p) => p.slice(1, -1)));
    for (const name of used) expect(Object.keys(LEGAL_VALUES)).toContain(name);
  });

  it("fill values into the text", () => {
    const terms = legalDoc("en", "terms");
    const law = terms.sections.find((s) => s.id === "law");
    expect(law?.blocks[0]).toMatchObject({ kind: "p", text: expect.stringContaining(String(LEGAL_VALUES.GOVERNING_LAW)) });
  });

  it("keep the output disclaimer and the Paddle reseller clause in the Terms", () => {
    const text = JSON.stringify(legalDoc("en", "terms"));
    expect(text).toContain("are not legal, financial or tax advice");
    expect(text).toContain("Paddle.com is the Merchant of Record for all our orders");
  });

  it("have a catalog row for every subprocessor and cookie", () => {
    for (const p of SUBPROCESSORS) expect(Object.keys(en.subprocessors.items)).toContain(p.id);
    for (const c of COOKIES) expect(Object.keys(en.cookieItems)).toContain(c.id);
  });
});

describe("splitEmails", () => {
  it("separates addresses from text and drops a sentence dot", () => {
    expect(splitEmails("Write to a.b@example.com.")).toEqual([
      { kind: "text", value: "Write to " },
      { kind: "email", value: "a.b@example.com" },
      { kind: "text", value: "." },
    ]);
    expect(splitEmails("{CONTACT_EMAIL}")).toEqual([{ kind: "text", value: "{CONTACT_EMAIL}" }]);
  });
});
