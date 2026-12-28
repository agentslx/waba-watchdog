// Client for Alerts (`alerts` Lambda, ticket 23): GET /alerts (newest first, `state`,
// `type`, cursor paging), GET /alerts/{id} (with its Playbook and Deliveries),
// POST /alerts/{id}/acknowledge|resolve, and the Workspace's Alert thresholds (ticket 40):
// GET /alerts/settings, PUT /alerts/settings/thresholds/{key}. Alert texts (title, summary, Playbook) come
// rendered from the backend in `locale`, so the app and the email say the same.
// Ids are strings; times are Unix seconds. Advisory only: nothing here acts on Meta.
// Quality Alerts (ticket 27, `quality_downgrade`) are about a Phone Number, not a Template:
// `template` is null and `phone_number`, `from_quality`, `to_quality` are set; they resolve
// by themselves when the rating recovers (`resolved.reason` `recovered`).
import { check, createJsonApi, decoder, JsonApiError } from "@waba/auth";
import { API_ERROR_CODES } from "./api";
import type { Auth } from "./auth/context";
import { config } from "./config";

export type AlertState = "open" | "acknowledged" | "resolved";
export type AlertType = "reclassification_impending" | "reclassification_applied" | "quality_downgrade";
export type AlertSeverity = "info" | "warning" | "critical";
export const ALERT_STATES: AlertState[] = ["open", "acknowledged", "resolved"];
export const ALERT_TYPES: AlertType[] = ["reclassification_impending", "reclassification_applied", "quality_downgrade"];

/** The Phone Number a quality Alert is about. */
export interface AlertPhoneNumber {
  waba_id: string;
  id: string;
  display_phone_number: string | null;
  verified_name: string | null;
}

export interface Alert {
  id: string;
  type: AlertType;
  state: AlertState;
  severity: AlertSeverity;
  title: string;
  summary: string;
  /** Reclassification Alerts only (null for quality Alerts). */
  template: { waba_id: string; id: string; name: string; language: string | null } | null;
  from_category: string | null;
  to_category: string | null;
  /** Quality Alerts only (null otherwise). */
  phone_number: AlertPhoneNumber | null;
  /** Quality Rating before the drop (GREEN, YELLOW, RED); null when not known before. */
  from_quality: string | null;
  /** Quality Rating after the drop (YELLOW, RED). */
  to_quality: string | null;
  applies_at: number | null;
  detected_at: number;
  /** Applied only: last day to appeal with Meta. */
  appeal_until: number | null;
  /** Found on the first read of the Template: shown here, not emailed. */
  first_seen: boolean;
  created_at: number;
  updated_at: number;
  repeats: number;
  acknowledged: { at: number; by: string } | null;
  /**
   * `by` null + reason `superseded`: a newer Alert about the same Template or Phone Number
   * replaced it; reason `recovered`: the Quality Rating recovered (`recovered_to`).
   */
  resolved: {
    at: number;
    by: string | null;
    reason: "by_user" | "superseded" | "recovered";
    superseded_by: string | null;
    recovered_to?: string | null;
  } | null;
}

export interface PlaybookStep {
  text: string;
  /** App path without the locale prefix (`/templates/view?id=...`). */
  link: { kind: "template" | "lint" | "appeal" | "phone_number"; path: string; label: string } | null;
}

export interface Playbook {
  what: string;
  why: string;
  steps: PlaybookStep[];
}

export interface Delivery {
  channel: "email" | "slack" | "discord" | "telegram";
  status: "pending" | "delivered" | "failed" | "skipped";
  attempts: number;
  last_attempt_at: number | null;
  next_attempt_at: number | null;
  delivered_at: number | null;
}

export interface AlertDetail {
  alert: Alert;
  playbook: Playbook;
  deliveries: Delivery[];
}

export const ALERT_ERROR_CODES = [
  ...API_ERROR_CODES,
  "workspace_not_found",
  "alert_not_found",
  "alert_resolved",
  "invalid_query",
  "threshold_not_found",
  "threshold_invalid_value",
] as const;
export type AlertErrorCode = (typeof ALERT_ERROR_CODES)[number];

export class AlertApiError extends JsonApiError<AlertErrorCode> {}

const api = createJsonApi(ALERT_ERROR_CODES, AlertApiError);

export const authorizedAlerts: <T>(auth: Pick<Auth, "getToken">, call: (token: string) => Promise<T>) => Promise<T> =
  api.authorized;

const alertShape = check.shape({
  id: check.string,
  type: check.string,
  state: check.string,
  title: check.string,
  summary: check.string,
});
const decodeList = decoder<{ alerts: Alert[]; next: string | null }>(
  "AlertList",
  check.shape({ alerts: check.arrayOf(alertShape) }),
);
const decodeDetail = decoder<AlertDetail>(
  "AlertDetail",
  check.shape({
    alert: alertShape,
    playbook: check.shape({ what: check.string, why: check.string, steps: check.arrayOf(check.shape({ text: check.string })) }),
    deliveries: check.arrayOf(check.shape({ channel: check.string, status: check.string })),
  }),
);
const decodeOne = decoder<{ alert: Alert }>("Alert", check.shape({ alert: alertShape }));

export interface AlertQuery {
  state?: AlertState;
  type?: AlertType;
  cursor?: string | null;
  locale: string;
}

/** One page of Alerts (50), newest first. */
export function listAlerts(token: string, q: AlertQuery) {
  const query = new URLSearchParams({ locale: q.locale });
  if (q.state) query.set("state", q.state);
  if (q.type) query.set("type", q.type);
  if (q.cursor) query.set("cursor", q.cursor);
  return api.request(`${config.alertsApiUrl}/alerts?${query.toString()}`, "GET", token, undefined, decodeList);
}

export const getAlert = (token: string, id: string, locale: string) =>
  api.request(
    `${config.alertsApiUrl}/alerts/${encodeURIComponent(id)}?locale=${encodeURIComponent(locale)}`,
    "GET",
    token,
    undefined,
    decodeDetail,
  );

export const changeAlert = (token: string, id: string, action: "acknowledge" | "resolve", locale: string) =>
  api.request(
    `${config.alertsApiUrl}/alerts/${encodeURIComponent(id)}/${action}?locale=${encodeURIComponent(locale)}`,
    "POST",
    token,
    undefined,
    decodeOne,
  );

// --- Alert thresholds (ticket 40) ---

export type ThresholdKind = "bool" | "int" | "choice";
export type ThresholdUnit = "count" | "minutes" | "hours" | "percent";
export type ThresholdValue = boolean | number | string;

/**
 * One Alert threshold of the Workspace. `value` is in effect: the Workspace `override`,
 * else `default` (the operator's default if set, else `code_default`). Keys are open:
 * later tickets add entries; the UI shows a key only when the catalog names it.
 */
export interface AlertThreshold {
  key: string;
  rule: string;
  kind: ThresholdKind;
  /** `choice` only, in order. */
  options?: string[];
  /** `int` only. */
  min?: number;
  max?: number;
  unit?: ThresholdUnit;
  code_default: ThresholdValue;
  default: ThresholdValue;
  override: ThresholdValue | null;
  value: ThresholdValue;
  source: "code" | "admin" | "workspace";
}

export interface AlertSettings {
  thresholds: AlertThreshold[];
  /** Only the Workspace owner may change thresholds. */
  can_edit: boolean;
}

const isValue = (v: unknown) => check.boolean(v) || check.number(v) || check.string(v);
const thresholdShape = check.shape({
  key: check.string,
  kind: check.string,
  options: check.nullable(check.arrayOf(check.string)),
  default: isValue,
  override: check.nullable(isValue),
  value: isValue,
  source: check.string,
});
const decodeSettings = decoder<AlertSettings>(
  "AlertSettings",
  check.shape({ thresholds: check.arrayOf(thresholdShape), can_edit: check.boolean }),
);
const decodeThreshold = decoder<{ threshold: AlertThreshold }>("AlertThreshold", check.shape({ threshold: thresholdShape }));

export const getAlertSettings = (token: string) =>
  api.request(`${config.alertsApiUrl}/alerts/settings`, "GET", token, undefined, decodeSettings);

/** Sets the Workspace override of `key`; `null` clears it (the default applies again). */
export const setAlertThreshold = (token: string, key: string, value: ThresholdValue | null) =>
  api.request(
    `${config.alertsApiUrl}/alerts/settings/thresholds/${encodeURIComponent(key)}`,
    "PUT",
    token,
    { value },
    decodeThreshold,
  );
