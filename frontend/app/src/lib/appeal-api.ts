// Client for the Appeal Pack (`templates` Lambda, ticket 37):
// GET /templates/catalog/{id}/appeal-pack?revision= (the pack, assembled by the backend
// from stored history), POST /templates/catalog/{id}/appeal-pack/draft {revision} (start
// the AI appeal text, an async job) and GET .../appeal-pack/draft?revision= (poll it).
// Exports (CSV, JSON) are built here from the pack. Advisory only: nothing is sent to Meta.
import { check, createJsonApi, decoder, JsonApiError } from "@waba/auth";
import type { Finding, LintLanguage, LintUsage, ReviewFailure, ReviewState, Verdict } from "./lint-api";
import { config } from "./config";
import { draftOf, TEMPLATE_ERROR_CODES, type TemplateChange, type TemplateRevision, type TemplateSummary } from "./templates-api";

/** Why no AI text can start now, or `available`. */
export type AiTextState = "available" | "disabled" | "unavailable" | "not_in_plan" | "limit_reached";

export interface AppealDraft {
  id: string;
  state: ReviewState;
  failure: ReviewFailure | null;
  /** `done`: the drafted text (English). */
  text: string | null;
  created_at: number;
}

export interface AppealPack {
  template: TemplateSummary;
  reclassification: {
    revision: number;
    from: string | null;
    to: string;
    /** When we detected it (Unix seconds). */
    at: number;
    /** `at` + 60 days. */
    deadline: number;
    days_left: number;
    expired: boolean;
  };
  before: TemplateRevision | null;
  after: TemplateRevision;
  content_unchanged: boolean | null;
  category_history: {
    revision: number;
    at: number;
    category: string | null;
    correct_category: string | null;
    previous_category: string | null;
    changes: TemplateChange[];
  }[];
  timeline: TemplateRevision[];
  observations: { observed_at: number; category: string | null; correct_category: string | null }[];
  evidence: {
    unavailable: "no_content" | "language_unsupported" | null;
    language: LintLanguage | null;
    verdict: Verdict | null;
    findings: Finding[];
  };
  /** English fill-in text with `[...]` blanks. */
  appeal_text: string;
  ai: { state: AiTextState; usage: LintUsage };
  draft: AppealDraft | null;
  generated_at: number;
}

/** `state`: the draft's state, or why none started. */
export interface AppealDraftResponse {
  state: ReviewState | Exclude<AiTextState, "available"> | "none";
  draft: AppealDraft | null;
  usage: LintUsage;
}

export const APPEAL_ERROR_CODES = [...TEMPLATE_ERROR_CODES, "appeal_pack_not_in_plan", "reclassification_not_found"] as const;
export type AppealErrorCode = (typeof APPEAL_ERROR_CODES)[number];

export class AppealApiError extends JsonApiError<AppealErrorCode> {}

const api = createJsonApi(APPEAL_ERROR_CODES, AppealApiError);

export const authorizedAppeal = api.authorized;

const decodePack = decoder<AppealPack>(
  "AppealPack",
  check.shape({
    template: check.shape({ id: check.string, name: check.string }),
    reclassification: check.shape({ revision: check.number, deadline: check.number, days_left: check.number }),
    timeline: check.arrayOf(check.shape({ revision: check.number })),
    appeal_text: check.string,
  }),
);
const decodeDraft = decoder<AppealDraftResponse>("AppealDraft", check.shape({ state: check.string }));

const base = (id: string) => `${config.templatesApiUrl}/templates/catalog/${encodeURIComponent(id)}/appeal-pack`;

export const getAppealPack = (token: string, id: string, revision: number | null) =>
  api.request(`${base(id)}${revision ? `?revision=${revision}` : ""}`, "GET", token, undefined, decodePack);

export const startAppealDraft = (token: string, id: string, revision: number) =>
  api.request(`${base(id)}/draft`, "POST", token, { revision }, decodeDraft);

export const getAppealDraft = (token: string, id: string, revision: number) =>
  api.request(`${base(id)}/draft?revision=${revision}`, "GET", token, undefined, decodeDraft);

/** App path of a Template's Appeal Pack (static export: query values). */
export const appealPackPath = (id: string, revision?: number) =>
  `/templates/appeal?id=${encodeURIComponent(id)}${revision ? `&revision=${revision}` : ""}`;

const iso = (unix: number) => new Date(unix * 1000).toISOString();

function csvCell(value: string | number | null): string {
  const s = value === null ? "" : String(value);
  // Leading = + - @ would run as a formula in spreadsheets.
  const safe = /^[=+\-@\t\r]/.test(s) ? `'${s}` : s;
  return /[",\n\r]/.test(safe) ? `"${safe.replace(/"/g, '""')}"` : safe;
}

/**
 * The pack as CSV (English column names, ISO dates, Meta's values): one row per fact,
 * columns `section,date,revision,item,value`.
 */
export function appealPackCsv(pack: AppealPack, appealText: string): string {
  const rows: (string | number | null)[][] = [["section", "date", "revision", "item", "value"]];
  const t = pack.template;
  const r = pack.reclassification;
  rows.push(["template", null, null, "id", t.id], ["template", null, null, "name", t.name]);
  rows.push(["template", null, null, "language", t.language], ["template", null, null, "waba_id", t.waba_id]);
  rows.push(["reclassification", iso(r.at), r.revision, "from", r.from], ["reclassification", iso(r.at), r.revision, "to", r.to]);
  rows.push(["reclassification", iso(r.deadline), r.revision, "deadline", iso(r.deadline)]);
  for (const s of pack.category_history)
    rows.push(["category_history", iso(s.at), s.revision, s.changes.join(" "), [s.category, s.correct_category].filter(Boolean).join(" -> ")]);
  for (const v of pack.timeline) rows.push(["timeline", iso(v.observed_at), v.revision, v.changes.join(" "), v.category]);
  for (const o of pack.observations)
    rows.push(["observation", iso(o.observed_at), null, o.category ?? "", o.correct_category]);
  for (const [label, rev] of [["before", pack.before], ["after", pack.after]] as const) {
    if (!rev) continue;
    const d = draftOf(rev.components);
    for (const [part, text] of [["header", d.header], ["body", d.body], ["footer", d.footer], ["buttons", d.buttons.join(" | ")]] as const)
      if (text) rows.push([`content_${label}`, iso(rev.observed_at), rev.revision, part, text]);
  }
  if (pack.evidence.verdict) rows.push(["lint", null, null, "verdict", pack.evidence.verdict]);
  for (const f of pack.evidence.findings) rows.push(["lint", null, null, f.signal, f.text]);
  rows.push(["appeal_text", null, null, "text", appealText]);
  return rows.map((row) => row.map(csvCell).join(",")).join("\r\n") + "\r\n";
}

/** Starts a file download of `content` (browser only). */
export function download(name: string, type: string, content: string): void {
  const url = URL.createObjectURL(new Blob([content], { type }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}
