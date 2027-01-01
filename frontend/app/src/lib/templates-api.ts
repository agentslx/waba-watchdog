// Client for Template monitoring (`templates` Lambda, ticket 22): GET /templates/catalog
// (Templates of the Workspace, `flagged=true` = only flagged ones, cursor paging) and
// GET /templates/catalog/{id} (one Template with its content and history: one revision
// with a snapshot per change, newest first). Read only: nothing here changes Meta.
// Ids are strings (Meta ids exceed 2^53); times are Unix seconds.
import { check, createJsonApi, decoder, JsonApiError } from "@waba/auth";
import { API_ERROR_CODES } from "./api";
import type { Auth } from "./auth/context";
import { config } from "./config";

/** `impending`: Meta's `correct_category` differs; `applied`: Meta changed the Category. */
export type TemplateFlag = "impending" | "applied";

export type TemplateChange =
  | "first_seen"
  | "category_applied"
  | "impending"
  | "impending_cleared"
  | "status_changed"
  | "content_changed";

export interface TemplateSummary {
  id: string;
  waba_id: string;
  name: string;
  language: string | null;
  status: string | null;
  /** Meta's Category, upper case (`UTILITY`). */
  category: string | null;
  /** Only while it differs from `category`. */
  correct_category: string | null;
  flag: TemplateFlag | null;
  impending_since: number | null;
  applies_at: number | null;
  /** `from` null: Meta did not say and we had not seen it before. */
  applied: { from: string | null; to: string; at: number; appeal_until: number } | null;
  revision: number;
  first_seen_at: number;
  changed_at: number;
}

/** Meta's `components` (header, body, footer, buttons); kept loose on purpose. */
export interface TemplateComponent {
  type?: string;
  format?: string;
  text?: string;
  buttons?: { type?: string; text?: string }[];
}

export interface TemplateRevision {
  revision: number;
  observed_at: number;
  changes: TemplateChange[];
  previous_category: string | null;
  status: string | null;
  category: string | null;
  correct_category: string | null;
  components: TemplateComponent[] | null;
}

export interface TemplateVolume {
  period_days: number;
  volume: number;
  source: "analytics" | "webhook";
}

/** Cost impact of a Reclassification (micros of `currency`). */
export interface CostImpact {
  period_days: number;
  volume: number;
  volume_source: "analytics" | "webhook";
  currency: string;
  gap_min_micros: number;
  gap_max_micros: number;
  min_micros: number;
  max_micros: number;
  converted: boolean;
  rate_date: string | null;
}

export interface TemplateDetail {
  template: TemplateSummary;
  components: TemplateComponent[] | null;
  history: TemplateRevision[];
  /** Last 30 days delivered volume when known. */
  volume?: TemplateVolume | null;
  /** Cost impact of the current Reclassification when volume and a gap are known. */
  cost_impact?: CostImpact | null;
}

export interface AnalyticsConsent {
  waba_id: string;
  connection_id: string;
  consented_by_id: string;
  consented_by_email: string;
  consented_at: number;
}

export const TEMPLATE_ERROR_CODES = [...API_ERROR_CODES, "workspace_not_found", "template_not_found", "invalid_query"] as const;
export type TemplateErrorCode = (typeof TEMPLATE_ERROR_CODES)[number];

export class TemplateApiError extends JsonApiError<TemplateErrorCode> {}

const api = createJsonApi(TEMPLATE_ERROR_CODES, TemplateApiError);

export const authorizedTemplates: <T>(auth: Pick<Auth, "getToken">, call: (token: string) => Promise<T>) => Promise<T> =
  api.authorized;

const summaryShape = check.shape({ id: check.string, waba_id: check.string, name: check.string, revision: check.number });
const decodeList = decoder<{ templates: TemplateSummary[]; next: string | null }>(
  "TemplateList",
  check.shape({ templates: check.arrayOf(summaryShape) }),
);
const decodeDetail = decoder<TemplateDetail>(
  "TemplateDetail",
  check.shape({
    template: summaryShape,
    history: check.arrayOf(check.shape({ revision: check.number, observed_at: check.number })),
  }),
);

/** Most pages one listing follows (100 Templates each). */
const MAX_PAGES = 20;

/** Every Template of the Workspace (or every flagged one), following cursors. */
export async function listTemplates(token: string, flagged = false): Promise<TemplateSummary[]> {
  const out: TemplateSummary[] = [];
  let cursor: string | null = null;
  for (let page = 0; page < MAX_PAGES; page++) {
    const query = new URLSearchParams();
    if (flagged) query.set("flagged", "true");
    if (cursor) query.set("cursor", cursor);
    const qs = query.toString();
    const res = await api.request(
      `${config.templatesApiUrl}/templates/catalog${qs ? `?${qs}` : ""}`,
      "GET",
      token,
      undefined,
      decodeList,
    );
    out.push(...res.templates);
    cursor = res.next ?? null;
    if (!cursor) break;
  }
  return out;
}

export const getTemplate = (token: string, id: string) =>
  api.request(
    `${config.templatesApiUrl}/templates/catalog/${encodeURIComponent(id)}`,
    "GET",
    token,
    undefined,
    decodeDetail,
  );

const decodeConsents = decoder<{ consents: AnalyticsConsent[] }>(
  "AnalyticsConsents",
  check.shape({ consents: check.arrayOf(check.shape({ waba_id: check.string, consented_at: check.number })) }),
);
const decodeConsent = decoder<{ consent: AnalyticsConsent }>(
  "AnalyticsConsent",
  check.shape({ consent: check.shape({ waba_id: check.string, consented_at: check.number }) }),
);

/** Per-WABA template analytics consents of the Workspace. */
export const listAnalyticsConsents = (token: string) =>
  api.request(`${config.templatesApiUrl}/templates/analytics/consents`, "GET", token, undefined, decodeConsents);

/** Records explicit consent and enables Meta's permanent per-template analytics for one WABA. */
export const giveAnalyticsConsent = (token: string, connectionId: string, wabaId: string) =>
  api.request(
    `${config.templatesApiUrl}/templates/analytics/consents`,
    "POST",
    token,
    { connection_id: connectionId, waba_id: wabaId },
    decodeConsent,
  );

/** Category key for the `templates.categories.*` labels; null for unknown values. */
export function categoryKey(category: string | null): "marketing" | "utility" | "authentication" | "service" | null {
  switch (category?.toUpperCase()) {
    case "MARKETING":
      return "marketing";
    case "UTILITY":
      return "utility";
    case "AUTHENTICATION":
      return "authentication";
    case "SERVICE":
      return "service";
    default:
      return null;
  }
}

/** A Template's text parts, from Meta's components (for the Lint draft and snapshots). */
export function draftOf(components: TemplateComponent[] | null): {
  header: string;
  body: string;
  footer: string;
  buttons: string[];
} {
  const parts = { header: "", body: "", footer: "", buttons: [] as string[] };
  for (const c of components ?? []) {
    const type = c.type?.toUpperCase();
    if (type === "HEADER" && (c.format ?? "TEXT").toUpperCase() === "TEXT") parts.header = c.text ?? "";
    else if (type === "BODY") parts.body = c.text ?? "";
    else if (type === "FOOTER") parts.footer = c.text ?? "";
    else if (type === "BUTTONS") parts.buttons = (c.buttons ?? []).map((b) => b.text ?? "").filter(Boolean);
  }
  return parts;
}

/** Lint language (app tag) from Meta's Template language (`en_US`, `pt_BR`, `es_MX`, `zh_CN`). */
export function lintLanguageOf(language: string | null): "en" | "es-419" | "pt-BR" | "id" | "zh-CN" | "vi" | null {
  const base = (language ?? "").toLowerCase().split(/[_-]/)[0];
  switch (base) {
    case "en":
      return "en";
    case "es":
      return "es-419";
    case "pt":
      return "pt-BR";
    case "id":
      return "id";
    case "zh":
      return "zh-CN";
    case "vi":
      return "vi";
    default:
      return null;
  }
}
