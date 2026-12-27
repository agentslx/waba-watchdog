// Legal documents (shared/i18n/messages/legal). Build time only.
// A document is { title, description, intro, sections: { <id>: { heading, p1.., ul.. } } }.
// Section and block order is the key order of the en catalog (the source of truth);
// texts come from the locale catalog at the same path. Keys starting with "p" are
// paragraphs, keys starting with "ul" are bullet lists.
import en from "@saas-template/i18n/messages/legal/en.json" with { type: "json" };
import es419 from "@saas-template/i18n/messages/legal/es-419.json" with { type: "json" };
import id from "@saas-template/i18n/messages/legal/id.json" with { type: "json" };
import ptBR from "@saas-template/i18n/messages/legal/pt-BR.json" with { type: "json" };
import vi from "@saas-template/i18n/messages/legal/vi.json" with { type: "json" };
import zhCN from "@saas-template/i18n/messages/legal/zh-CN.json" with { type: "json" };
import type { LandingLocale } from "./i18n.ts";
import { LEGAL_VALUES } from "./legal-config.ts";
import { createTranslator, type MessageKey, type Translator } from "./translator.ts";

export type LegalMessages = typeof en;

const LEGAL_MESSAGES: Record<LandingLocale, LegalMessages> = {
  en,
  "es-419": es419,
  "pt-BR": ptBR,
  id,
  "zh-CN": zhCN,
  vi,
};

/** URL slug -> catalog key of the legal documents. */
export const LEGAL_DOCS = {
  terms: "terms",
  privacy: "privacy",
  refund: "refund",
  cookies: "cookies",
  dpa: "dpa",
  "acceptable-use": "acceptableUse",
  subprocessors: "subprocessors",
} as const satisfies Record<string, keyof LegalMessages>;
export type LegalSlug = keyof typeof LEGAL_DOCS;

export type LegalBlock = { kind: "p"; text: string } | { kind: "ul"; items: string[] };
export interface LegalSection {
  id: string;
  heading: string;
  blocks: LegalBlock[];
}
export interface LegalDoc {
  title: string;
  description: string;
  intro: string;
  sections: LegalSection[];
}

type Tree = { readonly [key: string]: string | Tree };

/** Translator over the legal catalog that always fills the founder's legal values. */
export function getLegalTranslator(locale: LandingLocale): Translator<LegalMessages> {
  const t = createTranslator(LEGAL_MESSAGES[locale], locale);
  return (key, values) => t(key, { ...LEGAL_VALUES, ...values });
}

/** Resolves a document into ordered sections and blocks for one locale. */
export function legalDoc(locale: LandingLocale, slug: LegalSlug): LegalDoc {
  const docKey = LEGAL_DOCS[slug];
  const t = getLegalTranslator(locale);
  // Paths are built from the en catalog, so they are valid message keys.
  const msg = (path: string) => t(path as MessageKey<LegalMessages>);
  const sections = (en[docKey] as { sections: Tree }).sections;
  return {
    title: msg(`${docKey}.title`),
    description: msg(`${docKey}.description`),
    intro: msg(`${docKey}.intro`),
    sections: Object.entries(sections).map(([sectionId, section]) => {
      const base = `${docKey}.sections.${sectionId}`;
      const blocks: LegalBlock[] = [];
      for (const [key, value] of Object.entries(section as Tree)) {
        if (key.startsWith("ul") && typeof value === "object") {
          blocks.push({ kind: "ul", items: Object.keys(value).map((item) => msg(`${base}.${key}.${item}`)) });
        } else if (key.startsWith("p")) {
          blocks.push({ kind: "p", text: msg(`${base}.${key}`) });
        }
      }
      return { id: sectionId, heading: msg(`${base}.heading`), blocks };
    }),
  };
}
