// Client for Lint (`templates` Lambda, backend/features/templates): GET /templates/lint
// (languages + monthly usage of Lint and AI Lint), POST /templates/lint (rule findings
// for a Template draft; with `ai: true` it also starts the AI review, an async job),
// GET /templates/lint/reviews/{id} (poll the AI review until `done` or `failed`).
// Lint only reads the draft the user sends; it never changes a Template on Meta.
import { check, createJsonApi, decoder, JsonApiError } from "@waba/auth";
import { API_ERROR_CODES } from "./api";
import type { Auth } from "./auth/context";
import { config } from "./config";

/** Lint languages (app locale tags); the backend also accepts Meta codes like `pt_BR`. */
export const LINT_LANGUAGES = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"] as const;
export type LintLanguage = (typeof LINT_LANGUAGES)[number];

export type Signal = "promotion" | "discount" | "call_to_action" | "urgency" | "emoji" | "url" | "variable_sample";
export type Severity = "low" | "medium" | "high";
export type Part = "header" | "body" | "footer" | "button" | "sample";
export type Verdict = "looks_utility" | "needs_review" | "likely_marketing";

/** Offsets are Unicode code points (`Array.from(text)`), end exclusive. */
export interface Finding {
  /** `rules` = rule engine, `llm` = AI review (checked against the draft). */
  source: "rules" | "llm";
  rule_id: string | null;
  signal: Signal;
  severity: Severity;
  location: { part: Part; index?: number; variable?: string; start: number; end: number };
  text: string;
  /** Utility-safe rewrite, in the Template's language. */
  rewrite: string;
  note: string | null;
}

export interface LintUsage {
  /** "YYYY-MM" (UTC). */
  period: string;
  used: number;
  /** null = Lint is not in the Plan. */
  limit: number | "unlimited" | "custom" | null;
  /** null = no fixed cap. */
  remaining: number | null;
}

export interface LintInfo {
  languages: string[];
  usage: LintUsage;
  /** AI Lint: `available` = a model is configured and the `ai_lint` flag is on; `usage.limit` null = not in the Plan. */
  ai: { available: boolean; usage: LintUsage };
}

/** Why there is (no) AI review for a Lint. `pending`: poll `getReview(review_id)`. */
/** `disabled`: the `ai_lint` feature flag is off (not counted). */
export type AiState = "off" | "disabled" | "unavailable" | "not_in_plan" | "limit_reached" | "pending" | "failed";

export interface LintReport {
  language: LintLanguage;
  verdict: Verdict;
  findings: Finding[];
}

export interface LintResult extends LintReport {
  usage: LintUsage;
  ai: { state: AiState; review_id?: string; usage: LintUsage };
}

export type ReviewState = "pending" | "running" | "done" | "failed";
export type ReviewFailure = "timed_out" | "provider_error" | "invalid_output";

export interface LintReview {
  id: string;
  state: ReviewState;
  failure: ReviewFailure | null;
  /** `done`: rule and AI findings merged, verdict over both. */
  report: LintReport | null;
  /** AI Lints this month (a failed review is not counted). */
  usage: LintUsage;
}

export interface TemplateDraft {
  header?: string;
  body: string;
  footer?: string;
  buttons?: string[];
}

export interface LintRequest {
  language: LintLanguage;
  draft: TemplateDraft;
  /** Variable name ("1", "order_id") -> sample value. */
  samples: Record<string, string>;
  /** Also start the AI review (counted against the monthly AI Lint Entitlement). */
  ai?: boolean;
}

export const LINT_ERROR_CODES = [
  ...API_ERROR_CODES,
  "workspace_not_found",
  "lint_language_unsupported",
  "lint_draft_invalid",
  "lint_not_in_plan",
  "lint_limit_reached",
  "lint_review_not_found",
] as const;
export type LintErrorCode = (typeof LINT_ERROR_CODES)[number];

export class LintApiError extends JsonApiError<LintErrorCode> {}

const api = createJsonApi(LINT_ERROR_CODES, LintApiError);

export const authorizedLint: <T>(auth: Pick<Auth, "getToken">, call: (token: string) => Promise<T>) => Promise<T> =
  api.authorized;

const usageShape = check.shape({ period: check.string, used: check.number });
const aiShape = check.shape({ available: check.boolean, usage: usageShape });
const decodeInfo = decoder<LintInfo>(
  "LintInfo",
  check.shape({ languages: check.arrayOf(check.string), usage: usageShape, ai: aiShape }),
);
const findingsShape = check.arrayOf(
  check.shape({
    source: check.string,
    signal: check.string,
    severity: check.string,
    location: check.shape({ part: check.string, start: check.number, end: check.number }),
    text: check.string,
    rewrite: check.string,
  }),
);
const decodeResult = decoder<LintResult>(
  "LintResult",
  check.shape({
    language: check.string,
    verdict: check.string,
    findings: findingsShape,
    usage: usageShape,
    ai: check.shape({ state: check.string, usage: usageShape }),
  }),
);
const decodeReview = decoder<LintReview>(
  "LintReview",
  check.shape({ id: check.string, state: check.string, usage: usageShape }),
);

export const getLintInfo = (token: string) =>
  api.request(`${config.templatesApiUrl}/templates/lint`, "GET", token, undefined, decodeInfo);

export const runLint = (token: string, request: LintRequest) =>
  api.request(`${config.templatesApiUrl}/templates/lint`, "POST", token, request, decodeResult);

export const getReview = (token: string, id: string) =>
  api.request(
    `${config.templatesApiUrl}/templates/lint/reviews/${encodeURIComponent(id)}`,
    "GET",
    token,
    undefined,
    decodeReview,
  );

/** Variable names in order of first use: `{{1}}`, `{{ 2 }}`, `{{order_id}}`. */
export function variablesOf(...texts: string[]): string[] {
  const seen: string[] = [];
  for (const text of texts)
    for (const m of text.matchAll(/\{\{\s*([A-Za-z0-9_]+)\s*\}\}/g)) if (!seen.includes(m[1]!)) seen.push(m[1]!);
  return seen;
}

export interface Segment {
  text: string;
  /** Indexes into the findings that cover this segment (empty = plain text). */
  findings: number[];
}

/**
 * Splits `text` at finding boundaries (code point offsets), so overlapping
 * findings stay visible: each segment lists every finding covering it.
 */
export function segments(text: string, spans: { start: number; end: number }[]): Segment[] {
  const chars = Array.from(text);
  const cuts = new Set<number>([0, chars.length]);
  for (const s of spans) {
    cuts.add(Math.max(0, Math.min(chars.length, s.start)));
    cuts.add(Math.max(0, Math.min(chars.length, s.end)));
  }
  const points = [...cuts].sort((a, b) => a - b);
  const out: Segment[] = [];
  for (let i = 0; i + 1 < points.length; i++) {
    const [from, to] = [points[i]!, points[i + 1]!];
    if (from === to) continue;
    const covering = spans.flatMap((s, idx) => (s.start <= from && to <= s.end ? [idx] : []));
    out.push({ text: chars.slice(from, to).join(""), findings: covering });
  }
  return out;
}
