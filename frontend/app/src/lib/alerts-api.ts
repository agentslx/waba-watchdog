// Client for Alerts (`alerts` Lambda, ticket 23): GET /alerts (newest first, `state`,
// `type`, cursor paging), GET /alerts/{id} (with its Playbook and Deliveries),
// POST /alerts/{id}/acknowledge|resolve, and the Workspace's Alert thresholds (ticket 40):
// GET /alerts/settings, PUT /alerts/settings/thresholds/{key}. Alert texts (title, summary, Playbook) come
// rendered from the backend in `locale`, so the app and the email say the same.
// Ids are strings; times are Unix seconds. Advisory only: nothing here acts on Meta.
// Quality Alerts (ticket 27, `quality_downgrade`) are about a Phone Number, not a Template:
// `template` is null and `phone_number`, `from_quality`, `to_quality` are set; they resolve
// by themselves when the rating recovers (`resolved.reason` `recovered`).
// Channels (ticket 25): /alerts/channels CRUD, POST /alerts/channels/{id}/test, Telegram
// chat linking (POST /alerts/channels/telegram/links, GET .../links/{code}). Webhook URLs
// are secrets: sent once, returned masked (`target`).
import { check, createJsonApi, decoder, JsonApiError } from "@waba/auth";
import { API_ERROR_CODES } from "./api";
import type { Auth } from "./auth/context";
import type { CostImpact } from "./templates-api";
import { config } from "./config";

export type AlertState = "open" | "acknowledged" | "resolved";
export type AlertType =
  | "reclassification_impending"
  | "reclassification_applied"
  | "quality_downgrade"
  | "budget_warning"
  | "budget_exceeded"
  | "frequency_cap";
export type AlertSeverity = "info" | "warning" | "critical";
export const ALERT_STATES: AlertState[] = ["open", "acknowledged", "resolved"];
export const ALERT_TYPES: AlertType[] = [
  "reclassification_impending",
  "reclassification_applied",
  "quality_downgrade",
  "budget_warning",
  "budget_exceeded",
  "frequency_cap",
];

/** The Phone Number a quality Alert is about. */
export interface AlertPhoneNumber {
  waba_id: string;
  id: string;
  display_phone_number: string | null;
  verified_name: string | null;
}

export interface AlertBudget {
  scope: "workspace" | "waba";
  waba_id: string | null;
  local_date: string;
  threshold_percent: number;
  budget_micros: number;
  spent_micros: number;
  currency: string;
  /** True when some spend had no FX rate and was evaluated unconverted. */
  conversion_missing: boolean;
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
  /** Budget Alerts only (null otherwise). */
  budget: AlertBudget | null;
  applies_at: number | null;
  detected_at: number;
  /** Applied only: last day to appeal with Meta. */
  appeal_until: number | null;
  /** Reclassification cost impact; null when unknown. */
  cost_impact: CostImpact | null;
  /** Why the cost impact is unknown (`volume`/`gap`); null when known. */
  cost_impact_unknown: "volume" | "gap" | null;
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
  link: { kind: "template" | "lint" | "appeal" | "phone_number" | "spend" | "budget"; path: string; label: string } | null;
}

export interface Playbook {
  what: string;
  why: string;
  steps: PlaybookStep[];
}

export type ChannelKind = "email" | "slack" | "discord" | "telegram" | "action_webhook";
export const CHANNEL_KINDS: ChannelKind[] = ["slack", "discord", "telegram", "email", "action_webhook"];

export interface Delivery {
  /** `owner-email` or an added Channel's id. */
  channel_id: string;
  /** Name of an added Channel; null: owner email or a removed Channel. */
  channel_name: string | null;
  channel: ChannelKind;
  status: "pending" | "delivered" | "failed" | "skipped";
  attempts: number;
  last_attempt_at: number | null;
  next_attempt_at: number | null;
  delivered_at: number | null;
  /** Last failure reason from the Channel (no addresses or tokens). */
  last_error: string | null;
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
  "invalid_channel_name",
  "invalid_locale",
  "invalid_alert_type",
  "invalid_email",
  "invalid_webhook_url",
  "invalid_channel",
  "telegram_unavailable",
  "telegram_link_pending",
  "telegram_link_not_found",
  "channel_limit_reached",
  "channel_not_found",
  "channel_not_editable",
  "channel_not_removable",
  "channel_test_cooldown",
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

// --- Channels (ticket 25) ---

export interface Channel {
  id: string;
  kind: ChannelKind;
  /** The owner email Channel: always there, only routing and language change. */
  owner: boolean;
  /** Empty for the owner email Channel. */
  name: string;
  /** Email address, Telegram chat title, or masked webhook URL; owner: the owner's address. */
  target: string | null;
  /** Language override; null = the recipient's language, else English. */
  locale: string | null;
  /** null = every Alert type (also types added later). */
  alert_types: AlertType[] | null;
  created_at: number;
  updated_at: number;
}

export interface ChannelList {
  channels: Channel[];
  telegram: { available: boolean };
  max: number;
}

export interface NewChannel {
  kind: ChannelKind;
  name: string;
  locale: string | null;
  alert_types: AlertType[] | null;
  email?: string;
  /** Slack / Discord webhook URL, or the Action Webhook's HTTPS endpoint. */
  webhook_url?: string;
  telegram_link?: string;
}

/** A change: absent fields stay; `locale: null` clears, `alert_types: null` = every type. */
export type ChannelPatch = Partial<Omit<NewChannel, "kind">>;

export interface ChannelTest {
  status: "delivered" | "failed";
  retryable: boolean;
  reason: string | null;
}

export interface TelegramLink {
  code: string;
  chat_url: string;
  group_url: string;
  expires_at: number;
}

export interface TelegramLinkState {
  status: "pending" | "linked";
  chat_title: string | null;
}

const channelShape = check.shape({ id: check.string, kind: check.string, owner: check.boolean, name: check.string });
const decodeChannels = decoder<ChannelList>(
  "ChannelList",
  check.shape({ channels: check.arrayOf(channelShape), telegram: check.shape({ available: check.boolean }), max: check.number }),
);
/** Create / update / rotate answer; `signing_secret`: Action Webhook only, shown once (create, rotate). */
export interface ChannelSaved {
  channel: Channel;
  signing_secret?: string;
}
const decodeChannel = decoder<ChannelSaved>("Channel", check.shape({ channel: channelShape }));
const decodeTest = decoder<ChannelTest>("ChannelTest", check.shape({ status: check.string, retryable: check.boolean }));
const decodeLink = decoder<TelegramLink>(
  "TelegramLink",
  check.shape({ code: check.string, chat_url: check.string, group_url: check.string }),
);
const decodeLinkState = decoder<TelegramLinkState>("TelegramLinkState", check.shape({ status: check.string }));

const channelsUrl = () => `${config.alertsApiUrl}/alerts/channels`;
const channelUrl = (id: string) => `${channelsUrl()}/${encodeURIComponent(id)}`;

export const listChannels = (token: string) => api.request(channelsUrl(), "GET", token, undefined, decodeChannels);

export const createChannel = (token: string, body: NewChannel) => api.request(channelsUrl(), "POST", token, body, decodeChannel);

export const updateChannel = (token: string, id: string, patch: ChannelPatch) =>
  api.request(channelUrl(id), "PATCH", token, patch, decodeChannel);

/** Action Webhook: a new signing secret, in effect at once (the old one stops working). */
export const rotateSigningSecret = (token: string, id: string) =>
  api.request(`${channelUrl(id)}/signing-secret`, "POST", token, undefined, decodeChannel);

export const removeChannel = (token: string, id: string) =>
  api.request<null>(channelUrl(id), "DELETE", token);

export const testChannel = (token: string, id: string) =>
  api.request(`${channelUrl(id)}/test`, "POST", token, undefined, decodeTest);

export const startTelegramLink = (token: string) =>
  api.request(`${channelsUrl()}/telegram/links`, "POST", token, undefined, decodeLink);

export const checkTelegramLink = (token: string, code: string) =>
  api.request(`${channelsUrl()}/telegram/links/${encodeURIComponent(code)}`, "GET", token, undefined, decodeLinkState);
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
