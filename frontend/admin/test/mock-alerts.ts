// Data and rules of the fake `alerts` admin routes (Alert thresholds and
// Playbooks), used by MockApi. Same validation codes as the backend.
// Must not import values from src/lib/* (Playwright loads it without Vite env).
import type { PlaybookContent, PlaybookLocaleContent, PlaybookPreview, PlaybookTexts, Threshold } from "../src/lib/api";
import { MOCK_PLAYBOOK_TEXTS } from "./mock-playbook-texts";

export const MOCK_CONTENT_LOCALES = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"] as const;
type ContentLocale = (typeof MOCK_CONTENT_LOCALES)[number];
export const MOCK_PLACEHOLDERS = ["template", "from", "to", "waba", "deadline"];
/** Backend limit per text. */
const TEXT_MAX = 1000;

export type MockThresholdDef = Pick<Threshold, "key" | "rule" | "kind" | "options" | "min" | "max" | "unit" | "code_default">;

/** Threshold catalog of the fake (as the `alerts` Lambda today). Tests may push more. */
export const mockThresholdCatalog = (): MockThresholdDef[] => [
  { key: "reclassification_min_severity", rule: "reclassification", kind: "choice", options: ["info", "warning", "critical"], code_default: "info" },
  { key: "reclassification_notify_first_seen", rule: "reclassification", kind: "bool", code_default: false },
];

/** Checks a value against a threshold definition. */
export function thresholdValueOk(def: MockThresholdDef, value: unknown): boolean {
  if (def.kind === "bool") return typeof value === "boolean";
  if (def.kind === "choice") return typeof value === "string" && (def.options ?? []).includes(value);
  if (def.kind === "int") {
    return Number.isInteger(value) && (value as number) >= (def.min ?? 0) && (value as number) <= (def.max ?? Number.MAX_SAFE_INTEGER);
  }
  return false;
}

export interface MockPlaybookDef {
  variant: "impending_marketing" | "impending_other" | "applied_marketing" | "applied_other";
  alert_type: "reclassification_impending" | "reclassification_applied";
  steps: string[];
}

export const MOCK_PLAYBOOK_VARIANTS: readonly MockPlaybookDef[] = [
  { variant: "impending_marketing", alert_type: "reclassification_impending", steps: ["lint_wording", "split_promotion", "review_template", "expect_cost"] },
  { variant: "impending_other", alert_type: "reclassification_impending", steps: ["review_template", "confirm_use"] },
  { variant: "applied_marketing", alert_type: "reclassification_applied", steps: ["review_template", "appeal", "resubmit_rewrite", "expect_cost", "watch_frequency_cap"] },
  { variant: "applied_other", alert_type: "reclassification_applied", steps: ["review_template", "confirm_use"] },
];

export function builtInTexts(def: MockPlaybookDef): Record<string, PlaybookTexts> {
  return Object.fromEntries(
    MOCK_CONTENT_LOCALES.map((l) => {
      const texts = MOCK_PLAYBOOK_TEXTS[l];
      return [
        l,
        {
          what: texts.variants[def.variant].what,
          why: texts.variants[def.variant].why,
          steps: Object.fromEntries(def.steps.map((s) => [s, texts.steps[s as keyof typeof texts.steps]])),
        },
      ];
    }),
  );
}

/** Validates and normalizes saved/previewed content: an error code, or the content with empty texts dropped. */
export function normalizeContent(def: MockPlaybookDef, content: unknown): string | PlaybookContent {
  if (!content || typeof content !== "object" || Array.isArray(content)) return "invalid_body";
  const out: PlaybookContent = {};
  for (const [locale, raw] of Object.entries(content as Record<string, unknown>)) {
    if (!MOCK_CONTENT_LOCALES.includes(locale as ContentLocale)) return "playbook_unknown_locale";
    if (!raw || typeof raw !== "object") return "invalid_body";
    const c = raw as PlaybookLocaleContent;
    const entry: PlaybookLocaleContent = {};
    const texts: string[] = [];
    for (const field of ["what", "why"] as const) {
      const v = c[field];
      if (v === null || v === undefined) continue;
      if (typeof v !== "string") return "invalid_body";
      if (v.trim()) {
        entry[field] = v.trim();
        texts.push(v);
      }
    }
    const steps: Record<string, string> = {};
    for (const [step, v] of Object.entries(c.steps ?? {})) {
      if (!def.steps.includes(step)) return "playbook_unknown_step";
      if (typeof v !== "string") return "invalid_body";
      if (v.trim()) {
        steps[step] = v.trim();
        texts.push(v);
      }
    }
    for (const text of texts) {
      if (text.length > TEXT_MAX) return "playbook_text_too_long";
      // Braces must pair up around a name; control characters are refused.
      // eslint-disable-next-line no-control-regex
      if (/[\u0000-\u0008\u000b-\u001f]/.test(text)) return "playbook_text_invalid";
      const stripped = text.replace(/\{([a-z_]+)\}/g, (_, name: string) => (MOCK_PLACEHOLDERS.includes(name) ? "" : "\u0000unknown"));
      if (stripped.includes("\u0000unknown")) return "playbook_unknown_placeholder";
      if (/[{}]/.test(stripped)) return "playbook_text_invalid";
    }
    if (Object.keys(steps).length) entry.steps = steps;
    if (Object.keys(entry).length) out[locale] = entry;
  }
  return out;
}

/** Sample values of the preview (a sample Template). */
const SAMPLE: Record<string, string> = {
  template: "order_update",
  from: "Utility",
  to: "Marketing",
  waba: "1001",
  deadline: "2027-03-01",
};
const SAMPLE_TEMPLATE_ID = "1234567890";

const STEP_LINKS: Record<string, "template" | "lint" | "appeal"> = {
  lint_wording: "lint",
  review_template: "template",
  appeal: "appeal",
  resubmit_rewrite: "lint",
};
const LINK_PATHS = {
  template: `/templates/view/?id=${SAMPLE_TEMPLATE_ID}`,
  lint: `/templates/lint/?template=${SAMPLE_TEMPLATE_ID}`,
  appeal: `/templates/appeal/?id=${SAMPLE_TEMPLATE_ID}&revision=1`,
};

const fill = (text: string) => text.replace(/\{([a-z_]+)\}/g, (m, name: string) => SAMPLE[name] ?? m);

export function renderPreview(def: MockPlaybookDef, content: PlaybookContent, locale: ContentLocale): PlaybookPreview {
  const texts = MOCK_PLAYBOOK_TEXTS[locale];
  const built = builtInTexts(def)[locale]!;
  const custom = content[locale] ?? {};
  const kind = def.alert_type === "reclassification_impending" ? "impending" : "applied";
  return {
    locale,
    title: fill(texts.title[kind]),
    summary: fill(texts.summary[kind]),
    what: fill(custom.what || built.what),
    why: fill(custom.why || built.why),
    steps: def.steps.map((s) => {
      const link = STEP_LINKS[s];
      return {
        text: fill(custom.steps?.[s] || built.steps[s]!),
        link: link ? { kind: link, label: texts.links[link], path: LINK_PATHS[link] } : null,
      };
    }),
    labels: texts.labels,
  };
}
