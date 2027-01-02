// Lint (`templates` API): GET/POST /templates/lint over `MOCK_LINT_PHRASES`, usage per
// Workspace, `setLintLimit` for the refused cases (403 lint_not_in_plan, 429 lint_limit_reached).
// AI Lint: `ai: true` starts a review (GET /templates/lint/reviews/{id}: `running` on the
// first poll, then `done` with `MOCK_AI_PHRASES` findings merged, or the failure set with
// `setAiOutcome`); `setAiAvailable`, `setAiLimit` (default 20; null = not in the Plan).
// Feature flags: GET /workspace/features answers `MOCK_FEATURES` (every flag the app
// reads, on, so other tests need no setup) changed per test with `setFeature`; Lint and
// /connections follow them like the backend (`lint_rules` / `waba_connections` off: 403
// feature_disabled; `ai_lint` off: `ai.state = "disabled"`, `ai.available: false`).
//
// In-memory fake of the `auth`, `workspace` and `billing` APIs as MSW handlers,
// shared by Vitest (msw/node) and Playwright (@msw/playwright). Mirrors the
// backend contract: /auth/* (email code, refresh cookie as mock state, see
// @waba/auth/testing), GET /workspace provisions, PATCH /workspace,
// PATCH /workspace/me, error bodies {"code": ...}. Bearer tokens are the
// mock's access tokens (email-code mode) or dev tokens (dev mode).
//
// Billing: GET /billing returns a running 14-day Pro trial unless a test sets
// another state with `setBilling` (see `trialBilling`, `endedTrialBilling`) or
// makes the call fail with `failBilling`. Payments (Paddle via the billing API):
// POST /billing/checkout prices like the backend (fake price ids `pri_<plan>_<cycle>`,
// Agency extra/bulk WABA lines) and records the order; POST /billing/subscription
// switches a live Subscription (see `subscribedBilling`); POST /billing/portal returns
// a fake Paddle portal URL (`PORTAL_URL`) or 404 `no_subscription`.
// Discount Codes at checkout (see `DISCOUNT_CODES`): `WELCOME20` is valid, `OLDCODE`
// expired, `USEDUP` used up, `ANNUALONLY` valid on annual only; anything else is
// `discount_code_invalid`. The founding-member offer is off unless a test calls
// `setFoundingOffer`; then annual checkouts without a code get `FOUNDING_DISCOUNT_ID`.
// Regional Band: `A` unless a test calls `setPriceBand`; checkout then prices with
// `pri_<plan>_<cycle>_<band>` ids and refuses a cycle the band does not sell (422
// `cycle_not_offered`, e.g. monthly Starter in B/C).
//
// Template monitoring (`templates` API): GET /templates/catalog (`?flagged=true`) and
// GET /templates/catalog/{id} over `MOCK_TEMPLATES`, seeded with a Workspace's first
// WABA 1001 connection (`seedConnection` or POST /connections); `template_monitoring`
// off: 403 feature_disabled.
// Appeal Pack: GET /templates/catalog/{id}/appeal-pack builds the pack from that history
// (`shipping_notice` 3004 is reclassified), POST/GET .../appeal-pack/draft runs the AI text
// (`running` on the first poll, then `done` with `MOCK_APPEAL_TEXT` or the failure of
// `setAiOutcome`; counted against the AI Lint usage). `setAppealPackInPlan(false)`: 403
// appeal_pack_not_in_plan; flags `appeal_pack` / `appeal_pack_ai_text` like the backend.
//
// Alerts (`alerts` API): GET /alerts (`?state=`, `?type=`), GET /alerts/{id}, POST
// /alerts/{id}/acknowledge|resolve over `MOCK_ALERTS` (texts in English for every
// `locale`), seeded with the same first WABA 1001 connection; `alerts` off: 403
// feature_disabled; resolved Alerts answer 409 alert_resolved.
// Channels (ticket 25): /alerts/channels CRUD per Workspace (owner email first, not
// removable; webhook URLs must be on hooks.slack.com / discord.com, returned masked),
// POST .../{id}/test (outcome from `setChannelTestOutcome`, 429 channel_test_cooldown on a
// second test within the cooldown unless `MockApi.testCooldown` is 0), Telegram links
// (`setTelegramAvailable`, a link turns `linked` after `telegramLinkAfter` checks or with
// `linkTelegram(code, title)`); `alert_channels` off: 403 feature_disabled. Action Webhooks
// (ticket 26): any public https URL, `signing_secret` in the create and POST
// .../{id}/signing-secret answers (`signingSecrets` lists them); `action_webhook` off: 403.
// Alert thresholds (ticket 40): GET /alerts/settings, PUT /alerts/settings/thresholds/{key}
// over `MOCK_ALERT_THRESHOLDS` with per-Workspace overrides kept for the session (null
// clears; 422 threshold_invalid_value, 404 threshold_not_found); `setThresholdsEditable(false)`
// answers `can_edit: false` and 403 forbidden on PUT; `addThreshold` adds a later entry.
//
// Estimated Spend (ticket 29, `spend` API): GET /spend/today, /spend/days?from&to and
// /spend/breakdown?date&dimension over fixed numbers (two currencies: USD 1000 messages
// $62.50 with 12 free and 3 unpriced, converted into the Workspace Currency; EUR 200
// messages €13.40; yesterday double, market rows Brazil/India and category rows
// marketing/utility/authentication_international);
// `setSpendEmpty()` clears them (the empty state); `failSpend` fails every spend call.
// Daily reconcile (ticket 31): GET /spend/reconcile?from&to compares fixed estimated
// totals with Meta cost (`compared`, `cost_not_returned`, `no_meta_data`).
// Meta App Connections (the `ingest` API, /connections): fake system user tokens in
// `META_TOKENS` (anything else is `token_invalid`); each connects WABA 1001 (EUR) unless
// noted. Rotation accepts any known token that reads the connection's WABAs.
// Webhook mode (`PUT /connections/:id/webhook`): App ID `MOCK_APP.id` with `MOCK_APP.secret`
// is valid (subscribed unless `setSubscriptionOutcome` says otherwise); `MOCK_APP.otherId`
// with the same secret is valid but the token belongs to another app.
// Tech Provider (`POST /connections/tech-provider`, flag `tech_provider`, off by default):
// code `MOCK_SIGNUP.code` with WABA `MOCK_SIGNUP.wabaId` connects WABA 1001 (single use);
// any other code is `signup_code_invalid`. Subscription as in Webhook mode.
import { isDisposable, MockAuthApi, type TokenClaims } from "@waba/auth/testing";
import { APP_LOCALES } from "@waba/i18n";

/** Any IANA name, old or modern (like the backend, which stores the modern one). */
function knownZone(zone: string): boolean {
  if (!zone.includes("/") && zone !== "UTC") return false;
  try {
    new Intl.DateTimeFormat("en", { timeZone: zone });
    return true;
  } catch {
    return false;
  }
}
import { type BillingCycle, cycleOffered, getPlan, type PlanId, type RegionalBandId, TRIAL_DAYS, TRIAL_PLAN } from "@waba/plans";
import { http, HttpResponse } from "msw";
import type {
  Billing,
  CheckoutOrder,
  CheckoutSession,
  ConnectedWaba,
  FoundingOffer,
  MetaConnection,
  PlanOrder,
  WebhookSubscriptionStatus,
  Profile,
  Subscription,
} from "../src/lib/api";
import type { Finding, LintRequest, LintResult, LintReview, LintUsage, ReviewFailure } from "../src/lib/lint-api";
import type { AppealDraft, AppealPack } from "../src/lib/appeal-api";
import type { AnalyticsConsent, TemplateDetail } from "../src/lib/templates-api";
import type { AlertDetail, AlertThreshold, AlertType, Channel, ChannelTest, ThresholdValue } from "../src/lib/alerts-api";
import type {
  BspComparison,
  BspComparisonRow,
  BspInvoiceRequest,
  BspInvoiceRowInput,
  BspRateCardComparison,
  InvoiceProblem,
} from "../src/lib/spend-api";

const body = (text: string, extra: object[] = []) => [{ type: "BODY", text }, ...extra];

/**
 * Templates of WABA 1001 as `templates` holds them after the first polls (seeded with
 * every connection): `order_update` has an Impending Reclassification (Utility to
 * Marketing), `shipping_notice` was reclassified (Applied, Meta gave no previous
 * Category), `spring_sale` is plain Marketing.
 */
export const MOCK_TEMPLATES: TemplateDetail[] = [
  {
    template: {
      id: "3001", waba_id: "1001", name: "order_update", language: "en_US", status: "APPROVED",
      category: "UTILITY", correct_category: "MARKETING", flag: "impending",
      impending_since: 1798400000, applies_at: null, applied: null, revision: 2,
      first_seen_at: 1798300000, changed_at: 1798400000,
    },
    volume: { period_days: 30, volume: 1000, source: "analytics" },
    cost_impact: {
      period_days: 30, volume: 1000, volume_source: "analytics", currency: "USD",
      gap_min_micros: 21600, gap_max_micros: 21600, min_micros: 21600000, max_micros: 21600000,
      converted: false, rate_date: null,
    },
    components: body("Hi {{1}}, your order {{2}} has shipped. Don't miss our new collection!", [
      { type: "FOOTER", text: "Acme Support" },
      { type: "BUTTONS", buttons: [{ type: "URL", text: "Track order" }] },
    ]),
    history: [
      {
        revision: 2, observed_at: 1798400000, changes: ["impending"], previous_category: null,
        status: "APPROVED", category: "UTILITY", correct_category: "MARKETING",
        components: body("Hi {{1}}, your order {{2}} has shipped. Don't miss our new collection!"),
      },
      {
        revision: 1, observed_at: 1798300000, changes: ["first_seen"], previous_category: null,
        status: "APPROVED", category: "UTILITY", correct_category: null,
        components: body("Hi {{1}}, your order {{2}} has shipped. Don't miss our new collection!"),
      },
    ],
  },
  {
    template: {
      id: "3004", waba_id: "1001", name: "shipping_notice", language: "pt_BR", status: "APPROVED",
      category: "MARKETING", correct_category: null, flag: "applied", impending_since: null, applies_at: null,
      applied: { from: "UTILITY", to: "MARKETING", at: 1798500000, appeal_until: 1803684000 },
      revision: 2, first_seen_at: 1798300000, changed_at: 1798500000,
    },
    volume: { period_days: 30, volume: 250, source: "webhook" },
    cost_impact: {
      period_days: 30, volume: 250, volume_source: "webhook", currency: "USD",
      gap_min_micros: 21600, gap_max_micros: 21600, min_micros: 5400000, max_micros: 5400000,
      converted: false, rate_date: null,
    },
    components: body("Seu pedido {{1}} saiu para entrega."),
    history: [
      {
        revision: 2, observed_at: 1798500000, changes: ["category_applied"], previous_category: "UTILITY",
        status: "APPROVED", category: "MARKETING", correct_category: null, components: body("Seu pedido {{1}} saiu para entrega."),
      },
      {
        revision: 1, observed_at: 1798300000, changes: ["first_seen"], previous_category: null,
        status: "APPROVED", category: "UTILITY", correct_category: null, components: body("Seu pedido {{1}} saiu para entrega."),
      },
    ],
  },
  {
    template: {
      id: "3002", waba_id: "1001", name: "spring_sale", language: "en_US", status: "APPROVED",
      category: "MARKETING", correct_category: null, flag: null, impending_since: null, applies_at: null,
      applied: null, revision: 1, first_seen_at: 1798300000, changed_at: 1798300000,
    },
    volume: null,
    cost_impact: null,
    components: body("Spring sale: 20% off everything this week."),
    history: [
      {
        revision: 1, observed_at: 1798300000, changes: ["first_seen"], previous_category: null,
        status: "APPROVED", category: "MARKETING", correct_category: null, components: body("Spring sale: 20% off everything this week."),
      },
    ],
  },
];

const playbookImpending = {
  what: "Meta announced that the Template order_update (WABA 1001) will move from Utility to Marketing. Meta did not say when; such changes usually apply within 24 hours or at the start of next month.",
  why: "Marketing messages cost more than Utility messages in most Markets.",
  steps: [
    { text: "Run a Lint on the Template's wording to find the phrases that read as promotional.", link: { kind: "lint" as const, path: "/templates/lint/?template=3001", label: "Run a Lint" } },
    { text: "Move any promotional content into a separate Marketing Template.", link: null },
    { text: "Check the Template, its Category history and its content snapshots.", link: { kind: "template" as const, path: "/templates/view/?id=3001", label: "View Template history" } },
  ],
};

/**
 * Alerts the backend opens for the flagged `MOCK_TEMPLATES` (seeded with the first WABA
 * 1001 connection): an open Impending one for `order_update` (emailed), and an Applied
 * one for `shipping_notice` that is acknowledged and whose email failed; plus an open
 * quality Alert (ticket 27) for Phone Number 2002 (GREEN -> YELLOW, newest).
 */
export const MOCK_ALERTS: AlertDetail[] = [
  {
    alert: {
      id: "1798400000aaaa000000000001", type: "reclassification_impending", state: "open", severity: "warning",
      title: "Reclassification coming: order_update",
      summary: "Meta plans to move the Template order_update from Utility to Marketing.",
      template: { waba_id: "1001", id: "3001", name: "order_update", language: "en_US" },
      from_category: "UTILITY", to_category: "MARKETING", applies_at: null, detected_at: 1798400000, appeal_until: null,
      cost_impact: {
        period_days: 30, volume: 1000, volume_source: "analytics", currency: "USD",
        gap_min_micros: 21600, gap_max_micros: 21600, min_micros: 21600000, max_micros: 21600000,
        converted: false, rate_date: null,
      },
      cost_impact_unknown: null,
      first_seen: false, created_at: 1798400000, updated_at: 1798400000, repeats: 0, acknowledged: null, resolved: null,
      phone_number: null, from_quality: null, to_quality: null,
      budget: null,
    },
    playbook: playbookImpending,
    deliveries: [{ channel_id: "owner-email", channel_name: null, channel: "email", status: "delivered", attempts: 1, last_attempt_at: 1798400000, next_attempt_at: null, delivered_at: 1798400000, last_error: null }],
  },
  {
    alert: {
      id: "1798500000bbbb000000000002", type: "reclassification_applied", state: "acknowledged", severity: "critical",
      title: "Template reclassified: shipping_notice",
      summary: "Meta moved the Template shipping_notice from Utility to Marketing.",
      template: { waba_id: "1001", id: "3004", name: "shipping_notice", language: "pt_BR" },
      from_category: "UTILITY", to_category: "MARKETING", applies_at: null, detected_at: 1798500000, appeal_until: 1803684000,
      cost_impact: {
        period_days: 30, volume: 250, volume_source: "webhook", currency: "USD",
        gap_min_micros: 21600, gap_max_micros: 21600, min_micros: 5400000, max_micros: 5400000,
        converted: false, rate_date: null,
      },
      cost_impact_unknown: null,
      first_seen: false, created_at: 1798500000, updated_at: 1798510000, repeats: 1,
      acknowledged: { at: 1798510000, by: "teammate@acme.example" }, resolved: null,
      phone_number: null, from_quality: null, to_quality: null,
      budget: null,
    },
    playbook: {
      what: "Meta moved the Template shipping_notice (WABA 1001) from Utility to Marketing.",
      why: "Every message now costs the Marketing rate. You can appeal within 60 days.",
      steps: [
        { text: "Check the Template, its Category history and its content snapshots.", link: { kind: "template", path: "/templates/view/?id=3004", label: "View Template history" } },
        { text: "If the Template is transactional, appeal the change in WhatsApp Manager by 2027-02-17.", link: { kind: "appeal", path: "/templates/appeal/?id=3004&revision=2", label: "Open the Appeal Pack" } },
      ],
    },
    deliveries: [
      { channel_id: "owner-email", channel_name: null, channel: "email", status: "delivered", attempts: 1, last_attempt_at: 1798500000, next_attempt_at: null, delivered_at: 1798500000, last_error: null },
      { channel_id: "c0ffee00000000000000000000000001", channel_name: "#ops-alerts", channel: "slack", status: "failed", attempts: 6, last_attempt_at: 1798540000, next_attempt_at: null, delivered_at: null, last_error: "HTTP 404: no_service" },
    ],
  },
  {
    // Ticket 27: Phone Number 2002 dropped from GREEN to YELLOW (open, emailed).
    alert: {
      id: "1798600000cccc000000000003", type: "quality_downgrade", state: "open", severity: "warning",
      title: "Quality Rating dropped: +1 555-0101",
      summary: "The Quality Rating of +1 555-0101 (Acme Sales) dropped from GREEN to YELLOW.",
      template: null, from_category: null, to_category: null,
      phone_number: { waba_id: "1001", id: "2002", display_phone_number: "+1 555-0101", verified_name: "Acme Sales" },
      from_quality: "GREEN", to_quality: "YELLOW",
      budget: null,
      applies_at: null, detected_at: 1798600000, appeal_until: null,
      cost_impact: null,
      cost_impact_unknown: null,
      first_seen: false, created_at: 1798600000, updated_at: 1798600000, repeats: 0, acknowledged: null, resolved: null,
    },
    playbook: {
      what: "The Quality Rating of +1 555-0101 (Acme Sales, WABA 1001) dropped from GREEN to YELLOW.",
      why: "Meta rates quality from recent user feedback such as blocks and reports. If it keeps falling, Meta may limit this Phone Number.",
      steps: [
        { text: "Look at what this Phone Number sent in the last days: new campaigns, new audiences, more messages.", link: null },
        { text: "Pause or slow down Marketing sends to users who did not opt in recently.", link: null },
        { text: "Check the rating and its history for this Phone Number.", link: { kind: "phone_number", path: "/settings/#phone-2002", label: "View the Phone Number" } },
      ],
    },
    deliveries: [{ channel_id: "owner-email", channel_name: null, channel: "email", status: "delivered", attempts: 1, last_attempt_at: 1798600000, next_attempt_at: null, delivered_at: 1798600000, last_error: null }],
  },
];

/** WABA 1001 as the fake Meta discovers it. */
export const MOCK_WABA: ConnectedWaba = {
  id: "1001",
  name: "Acme Support",
  currency: "EUR",
  phone_numbers: [
    { id: "2001", display_phone_number: "+1 555-0100", verified_name: "Acme", quality_rating: "GREEN", quality_checked_at: 1798600000, quality_changed_at: 1798300000 },
    { id: "2002", display_phone_number: "+1 555-0101", verified_name: "Acme Sales", quality_rating: "YELLOW", quality_checked_at: 1798600000, quality_changed_at: 1798600000 },
  ],
  template_count: 3,
  discovered_at: 1798300000,
  health: { state: "healthy", last_event_at: null, last_poll_at: 1798300000, last_error: null, subscription: null },
};

/** WABA 1002, only reachable by naming it (`META_TOKENS.noTargets`). */
export const MOCK_WABA_2: ConnectedWaba = {
  id: "1002",
  name: "Acme Brasil",
  currency: "BRL",
  phone_numbers: [
    { id: "2003", display_phone_number: "+55 11 5555-0100", verified_name: "Acme BR", quality_rating: "GREEN", quality_checked_at: null, quality_changed_at: null },
  ],
  template_count: 0,
  discovered_at: 1798300000,
  health: { state: "healthy", last_event_at: null, last_poll_at: 1798300000, last_error: null, subscription: null },
};

/** The user's own Meta app (Webhook mode). Fake values. */
export const MOCK_APP = { id: "4000", secret: "fake-meta-app-secret-0001", otherId: "4777" } as const;

/** Meta Embedded Signup result the fake backend accepts (Tech Provider). Fake values. */
export const MOCK_SIGNUP = { code: "fake-signup-code-0001", wabaId: "1001", phoneNumberId: "2001" } as const;

/** Fake system user tokens (test only). */
export const META_TOKENS = {
  readOnly: "EAAFakeTokenReadOnly0001",
  /** Another read-only token for WABA 1001 (rotation). */
  readOnly2: "EAAFakeTokenReadOnly0002",
  /** Can also send messages: `read_only: false`. */
  messaging: "EAAFakeTokenMessaging0001",
  /** Meta lists no WABA: `waba_id_required` unless `waba_id` 1002 is sent. */
  noTargets: "EAAFakeTokenNoTargets0001",
  /** Its WABA belongs to another Workspace. */
  taken: "EAAFakeTokenTakenWaba0001",
} as const;

/**
 * Lint fake (`templates` API): a few phrases per language instead of the backend rule set.
 * Findings carry code point offsets like the backend. Usage counts per Workspace; a test
 * can set the monthly limit (`setLintLimit`: a number, "unlimited", or null = not in Plan).
 */
export const MOCK_LINT_PHRASES: Record<string, { phrase: string; rule: string; signal: Finding["signal"]; severity: Finding["severity"] }[]> = {
  en: [
    { phrase: "special offer", rule: "promotion", signal: "promotion", severity: "high" },
    { phrase: "hurry", rule: "urgency", signal: "urgency", severity: "high" },
    { phrase: "shop now", rule: "call-to-action", signal: "call_to_action", severity: "medium" },
  ],
  "es-419": [{ phrase: "oferta especial", rule: "promotion", signal: "promotion", severity: "high" }],
  "pt-BR": [{ phrase: "oferta especial", rule: "promotion", signal: "promotion", severity: "high" }],
  id: [{ phrase: "penawaran spesial", rule: "promotion", signal: "promotion", severity: "high" }],
  "zh-CN": [{ phrase: "限时", rule: "urgency", signal: "urgency", severity: "high" }],
  vi: [{ phrase: "khuyến mãi", rule: "promotion", signal: "promotion", severity: "high" }],
};

/** Phrases the fake AI review flags (body only), one per language. */
export const MOCK_AI_PHRASES: Record<string, string> = {
  en: "new collection",
  "es-419": "nueva colección",
  "pt-BR": "nova coleção",
  id: "koleksi baru",
  "zh-CN": "新品",
  vi: "bộ sưu tập mới",
};

function mockFindings(
  language: string,
  part: Finding["location"]["part"],
  text: string,
  extra: Partial<Finding["location"]> = {},
  phrases = MOCK_LINT_PHRASES[language] ?? [],
  source: Finding["source"] = "rules",
): Finding[] {
  const chars = Array.from(text.toLowerCase());
  const out: Finding[] = [];
  for (const p of phrases) {
    const needle = Array.from(p.phrase);
    for (let i = 0; i + needle.length <= chars.length; i++) {
      if (needle.every((c, j) => chars[i + j] === c)) {
        out.push({
          source,
          rule_id: source === "rules" ? p.rule : null,
          signal: p.signal,
          severity: p.severity,
          location: { part, ...extra, start: i, end: i + needle.length },
          text: Array.from(text).slice(i, i + needle.length).join(""),
          rewrite: source === "rules" ? `Rewrite for ${p.rule}` : `AI rewrite for ${p.rule}`,
          note: null,
        });
      }
    }
  }
  return out;
}

/** Fake Paddle discount id of the founding-member offer. */
export const FOUNDING_DISCOUNT_ID = "dsc_01fakefoundingmember000000";

/** Discount Codes the fake checkout knows, with the error it answers (null = valid). */
export const DISCOUNT_CODES: Record<string, (order: PlanOrder) => string | null> = {
  WELCOME20: () => null,
  OLDCODE: () => "discount_code_expired",
  USEDUP: () => "discount_code_used_up",
  ANNUALONLY: (order) => (order.cycle === "annual" ? null : "discount_code_not_applicable"),
};

const NO_FOUNDING: FoundingOffer = { available: false, percent_off: 40, member: false };

/** Fake Paddle customer portal session URL. */
/** `/templates/lint` at an origin root only: `*\/templates/lint` would also catch the page `/<locale>/templates/lint/`. */
const LINT_API = /^https?:\/\/[^/]+\/templates\/lint$/;

/** The fake's feature flags (the backend defaults AI Lint off; the fake turns it on). */
export const MOCK_FEATURES = {
  lint_rules: true,
  ai_lint: true,
  waba_connections: true,
  webhook_mode: true,
  template_monitoring: true,
  tech_provider: false,
  appeal_pack: true,
  appeal_pack_ai_text: true,
  bsp_reconciliation: true,
  alerts: true,
  quality_monitoring: true,
  budgets: true,
  alert_channels: true,
  action_webhook: true,
} as const;

/** Most Channels per Workspace (owner email included), as the backend. */
export const MOCK_CHANNEL_MAX = 20;
const CHANNEL_LOCALES = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"];
const WEBHOOK_HOSTS: Record<string, RegExp> = {
  slack: /^https:\/\/hooks\.slack\.com\/services\//,
  discord: /^https:\/\/(discord|discordapp)\.com\/api\/webhooks\//,
};
/** Action Webhook: any https URL except local / private hosts (the backend also checks DNS). */
const PUBLIC_HTTPS = /^https:\/\/(?!localhost|127\.|10\.|192\.168\.|169\.254\.|\[)[^/:@]+\.[^/:@]+(:\d+)?(\/|$)/;
const maskWebhook = (url: string) => `${new URL(url).host}/…${url.slice(-4)}`;
const ALERT_TYPE_NAMES: AlertType[] = [
  "reclassification_impending",
  "reclassification_applied",
  "quality_downgrade",
  "budget_warning",
  "budget_exceeded",
  "frequency_cap",
];

/** The AI appeal text the fake model drafts. */
export const MOCK_APPEAL_TEXT = "Hello Meta Support team, please review the Category of shipping_notice. [Your name]";

const APPEAL_WINDOW = 60 * 86_400;

/** A stored fake draft without its poll counter. */
const publicDraft = (d: AppealDraft & { polls: number }): AppealDraft => ({
  id: d.id,
  state: d.state,
  failure: d.failure,
  text: d.text,
  created_at: d.created_at,
});

/** The Appeal Pack the backend would assemble from `detail` (`null`: no Reclassification). */
export function mockAppealPack(detail: TemplateDetail, revision: number | null, now: number): Omit<AppealPack, "ai" | "draft"> | null {
  const timeline = [...detail.history].sort((a, b) => a.revision - b.revision);
  const applied = timeline.filter((r) => r.changes.includes("category_applied"));
  const after = revision ? applied.find((r) => r.revision === revision) : applied.at(-1);
  if (!after) return null;
  const before = [...timeline].reverse().find((r) => r.revision < after.revision) ?? null;
  const deadline = after.observed_at + APPEAL_WINDOW;
  const left = deadline - now;
  const t = detail.template;
  return {
    template: t,
    reclassification: {
      revision: after.revision, from: after.previous_category, to: after.category ?? "", at: after.observed_at, deadline,
      days_left: left > 0 ? Math.ceil(left / 86_400) : 0, expired: left <= 0,
    },
    before,
    after,
    content_unchanged: before ? JSON.stringify(before.components) === JSON.stringify(after.components) : null,
    category_history: timeline
      .filter((r) => r.changes.some((c) => c !== "status_changed" && c !== "content_changed"))
      .map((r) => ({ revision: r.revision, at: r.observed_at, category: r.category, correct_category: r.correct_category, previous_category: r.previous_category, changes: r.changes })),
    timeline,
    observations: timeline.map((r) => ({ observed_at: r.observed_at, category: r.category, correct_category: r.correct_category })),
    evidence: { unavailable: null, language: "pt-BR", verdict: "looks_utility", findings: [] },
    appeal_text: `Subject: Request to review the Category of Template "${t.name}" (ID ${t.id})\n\nHello Meta Support team,\n[Describe the transaction that triggers this message.]\n\n[Your name]`,
    generated_at: now,
  };
}
/** Template monitoring (`templates` API) at an origin root, with or without a query. */
const CATALOG_API = /^https?:\/\/[^/]+\/templates\/catalog(\?.*)?$/;
const TEMPLATE_API = /^https?:\/\/[^/]+\/templates\/catalog\/[^/?]+$/;
const ANALYTICS_CONSENTS_API = /^https?:\/\/[^/]+\/templates\/analytics\/consents$/;
/** The Alert thresholds the `alerts` API lists today (code defaults, no operator default). */
export const MOCK_ALERT_THRESHOLDS: AlertThreshold[] = [
  {
    key: "reclassification_min_severity",
    rule: "reclassification",
    kind: "choice",
    options: ["info", "warning", "critical"],
    code_default: "info",
    default: "info",
    override: null,
    value: "info",
    source: "code",
  },
  {
    key: "reclassification_notify_first_seen",
    rule: "reclassification",
    kind: "bool",
    code_default: false,
    default: false,
    override: null,
    value: false,
    source: "code",
  },
  {
    key: "budget_warning_percent",
    rule: "budget",
    kind: "int",
    min: 1,
    max: 100,
    unit: "percent",
    code_default: 80,
    default: 80,
    override: null,
    value: 80,
    source: "code",
  },
  {
    key: "budget_exceeded_percent",
    rule: "budget",
    kind: "int",
    min: 1,
    max: 100,
    unit: "percent",
    code_default: 100,
    default: 100,
    override: null,
    value: 100,
    source: "code",
  },
];
const THRESHOLDS_API = /^https?:\/\/[^/]+\/alerts\/settings(\?.*)?$/;
const THRESHOLD_API = /^https?:\/\/[^/]+\/alerts\/settings\/thresholds\/[^/?]+$/;

function thresholdValid(th: AlertThreshold, v: ThresholdValue): boolean {
  if (th.kind === "bool") return typeof v === "boolean";
  if (th.kind === "choice") return typeof v === "string" && (th.options ?? []).includes(v);
  return (
    typeof v === "number" &&
    Number.isInteger(v) &&
    (th.min === undefined || v >= th.min) &&
    (th.max === undefined || v <= th.max)
  );
}

/** Alerts (`alerts` API) at an origin root: not the app pages `/<locale>/alerts/...`. */
const ALERTS_API = /^https?:\/\/[^/]+\/alerts(\?.*)?$/;
const ALERT_API = /^https?:\/\/[^/]+\/alerts\/[^/?]+(\?.*)?$/;
const ALERT_ACTION_API = /^https?:\/\/[^/]+\/alerts\/[^/?]+\/(acknowledge|resolve)(\?.*)?$/;
const CHANNELS_API = /^https?:\/\/[^/]+\/alerts\/channels$/;
const CHANNEL_API = /^https?:\/\/[^/]+\/alerts\/channels\/[^/]+$/;
const CHANNEL_TEST_API = /^https?:\/\/[^/]+\/alerts\/channels\/[^/]+\/test$/;
const SIGNING_SECRET_API = /^https?:\/\/[^/]+\/alerts\/channels\/[^/]+\/signing-secret$/;
const TELEGRAM_LINKS_API = /^https?:\/\/[^/]+\/alerts\/channels\/telegram\/links$/;
const TELEGRAM_LINK_API = /^https?:\/\/[^/]+\/alerts\/channels\/telegram\/links\/[^/]+$/;
const REVIEW_API = /^https?:\/\/[^/]+\/templates\/lint\/reviews\/[^/]+$/;
const APPEAL_API = /^https?:\/\/[^/]+\/templates\/catalog\/[^/?]+\/appeal-pack(\?.*)?$/;
const APPEAL_DRAFT_API = /^https?:\/\/[^/]+\/templates\/catalog\/[^/?]+\/appeal-pack\/draft(\?.*)?$/;
// Spend (ticket 29, `spend` API): GET /spend/today, GET /spend/days?from&to and
// GET /spend/breakdown?date&dimension over fixed numbers (`MOCK_SPEND_ROWS`);
// `setSpendEmpty()` clears everything for the empty state. Dates are UTC days
// relative to now so the page's computed range always matches. Dates must be real
// `YYYY-MM-DD` days and `from <= to` (400 `invalid_query` otherwise). The breakdown
// returns today's rows for any valid date (no history).
const SPEND_TODAY_API = /^https?:\/\/[^/]+\/spend\/today(\?.*)?$/;
const SPEND_DAYS_API = /^https?:\/\/[^/]+\/spend\/days(\?.*)?$/;
const SPEND_BREAKDOWN_API = /^https?:\/\/[^/]+\/spend\/breakdown(\?.*)?$/;
// Spend (ticket 31): daily Meta vs estimate comparison.
const SPEND_RECONCILE_API = /^https?:\/\/[^/]+\/spend\/reconcile(\?.*)?$/;
const SPEND_BUDGETS_API = /^https?:\/\/[^/]+\/spend\/budgets$/;
const SPEND_BSP_API = /^https?:\/\/[^/]+\/spend\/bsp-reconciliation(\?.*)?$/;
const SPEND_BSP_ID_API = /^https?:\/\/[^/]+\/spend\/bsp-reconciliation\/[^/?]+$/;
const SPEND_DIMENSIONS = ["waba", "phone", "market", "category"] as const;
type SpendDimension = (typeof SPEND_DIMENSIONS)[number];
const SPEND_DATE_PATTERN = /^\d{4}-\d{2}-\d{2}$/;
const isSpendDate = (value: string | null): value is string => {
  if (!value || !SPEND_DATE_PATTERN.test(value)) return false;
  const date = new Date(`${value}T00:00:00Z`);
  return !Number.isNaN(date.getTime()) && date.toISOString().slice(0, 10) === value;
};

/** `YYYY-MM-DD` of `offset` days around now (UTC). */
const utcDay = (offset: number) => new Date(Date.now() + offset * 86_400_000).toISOString().slice(0, 10);

/** 1000 messages, $62.50 converted into the Workspace Currency; the breakdown rows reuse the same totals. */
const SPEND_USD = {
  currency: "USD",
  micros: 62_500_000,
  messages: 1000,
  free_messages: 12,
  unpriced_messages: 3,
  converted: true,
  rate_date: utcDay(0),
};
const SPEND_EUR = {
  currency: "EUR",
  micros: 13_400_000,
  messages: 200,
  free_messages: 0,
  unpriced_messages: 1,
  converted: false,
  rate_date: null,
};

const MOCK_SPEND_ROWS: Record<
  SpendDimension,
  {
    value: string;
    currency: string;
    micros: number;
    messages: number;
    free_messages: number;
    unpriced_messages: number;
    converted: boolean;
    rate_date: string | null;
  }[]
> = {
  waba: [
    { value: "1001", ...SPEND_USD },
    { value: "1002", ...SPEND_EUR },
  ],
  phone: [{ value: "2001", ...SPEND_USD }],
  market: [
    { value: "Brazil", ...SPEND_USD },
    { value: "India", ...SPEND_EUR },
  ],
  category: [
    { value: "marketing", ...SPEND_USD },
    { value: "utility", ...SPEND_EUR },
    { value: "authentication_international", ...SPEND_USD },
  ],
};
const MOCK_NOW = 1_798_500_000 + 7 * 86_400;

const verdictOf = (findings: Finding[]): LintResult["verdict"] =>
  findings.some((f) => f.severity === "high") ? "likely_marketing" : findings.length ? "needs_review" : "looks_utility";

export const PORTAL_URL ="https://sandbox-customer-portal.paddle.com/cpl_fake?token=pga_fake";

const DAY = 86_400;
/** 2026-12-26 00:00 UTC, the day the seeded Workspaces are created. */
const TRIAL_START = 1_798_243_200;

const snake = (id: string) => id.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

function entitlements(id: PlanId): Billing["entitlements"] {
  const { limits, features } = getPlan(id);
  return {
    limits: {
      wabas: limits.wabas,
      phone_numbers: limits.phoneNumbers,
      monitored_spend_usd: limits.monitoredSpendUsd,
      history_days: limits.historyDays,
      llm_lints_per_month: limits.llmLintsPerMonth,
      members: limits.members,
    },
    features: features.map(snake),
  };
}

const NOT_OVER: Billing["over_limit"] = {
  wabas: false,
  phone_numbers: false,
  monitored_spend_usd: false,
  llm_lints_per_month: false,
  members: false,
};

/** A running Pro trial with `daysLeft` days to go, nothing used yet but the owner. */
export function trialBilling(workspaceId: string, daysLeft = TRIAL_DAYS): Billing {
  const startedAt = TRIAL_START - (TRIAL_DAYS - daysLeft) * DAY;
  return {
    workspace_id: workspaceId,
    plan: TRIAL_PLAN,
    base_plan: "free",
    trial: { plan: TRIAL_PLAN, started_at: startedAt, ends_at: startedAt + TRIAL_DAYS * DAY, days_left: daysLeft },
    trial_ended_at: null,
    entitlements: entitlements(TRIAL_PLAN),
    usage: { period: "2026-12", wabas: 0, phone_numbers: 0, monitored_spend_usd: 0, llm_lints: 0, members: 1 },
    over_limit: NOT_OVER,
    any_over_limit: false,
    subscription: null,
    founding_offer: NO_FOUNDING,
    price_band: "A",
  };
}

/** The trial ended (on 2027-01-09) and the Workspace is back on Free. */
export function endedTrialBilling(workspaceId: string): Billing {
  return {
    ...trialBilling(workspaceId),
    plan: "free",
    trial: null,
    trial_ended_at: TRIAL_START + TRIAL_DAYS * DAY,
    entitlements: entitlements("free"),
    usage: { period: "2027-01", wabas: 0, phone_numbers: 0, monitored_spend_usd: 0, llm_lints: 0, members: 1 },
  };
}

/** A Workspace on `plan` without trial. */
export function planBilling(workspaceId: string, plan: PlanId): Billing {
  return { ...trialBilling(workspaceId), plan, base_plan: plan, trial: null, entitlements: entitlements(plan) };
}

/** 2027-02-02 09:00 UTC, the end of the current paid period. */
export const PERIOD_END = 1_801_558_800;

/** A paid Subscription on `plan` (status active unless given), renewing on PERIOD_END. */
export function subscribedBilling(
  plan: PlanId,
  cycle: BillingCycle = "monthly",
  overrides: Partial<Subscription> = {},
): (workspaceId: string) => Billing {
  return (workspaceId) => {
    const subscription: Subscription = {
      plan,
      cycle,
      status: "active",
      wabas: plan === "agency" ? 10 : 1,
      current_period_ends_at: PERIOD_END,
      cancel_at_period_end: false,
      ...overrides,
    };
    const access = ["trialing", "active", "past_due"].includes(subscription.status);
    const base = access ? plan : "free";
    return { ...planBilling(workspaceId, base), trial_ended_at: TRIAL_START, subscription };
  };
}

function priceItems({ plan, cycle, wabas = 1 }: PlanOrder, band: RegionalBandId = "A"): CheckoutSession["items"] {
  const suffix = band === "A" ? "" : `_${band.toLowerCase()}`;
  const items = [{ price_id: `pri_${plan}_${cycle}${suffix}`, quantity: 1 }];
  if (plan === "agency") {
    const extra = Math.max(0, Math.min(wabas, 50) - 10);
    const bulk = Math.max(0, wabas - 50);
    if (extra) items.push({ price_id: `pri_extra_${cycle}${suffix}`, quantity: extra });
    if (bulk) items.push({ price_id: `pri_bulk_${cycle}${suffix}`, quantity: bulk });
  }
  return items;
}

const PAID = ["starter", "pro", "agency"];

const error = (status: number, code: string) => HttpResponse.json({ code }, { status });

function decodeDevToken(header: string | null): TokenClaims | null {
  const token = header?.replace(/^Bearer /, "");
  if (!token?.startsWith("dev.")) return null;
  try {
    const json = atob(token.slice(4).replace(/-/g, "+").replace(/_/g, "/"));
    return JSON.parse(new TextDecoder().decode(Uint8Array.from(json, (c) => c.charCodeAt(0))));
  } catch {
    return null;
  }
}

/** Fixed time of mock BSP invoice submissions. */
const MOCK_BSP_TIME = 1_798_600_000;
const BSP_CATEGORY_VALUES = ["marketing", "utility", "authentication", "service"] as const;
const BSP_MARKET_RATES: Record<string, Partial<Record<(typeof BSP_CATEGORY_VALUES)[number], number>>> = {
  brazil: { marketing: 62_500, utility: 6_800, authentication: 6_800 },
  india: { marketing: 11_800, utility: 1_400 },
};
const BSP_MAX_CSV_BYTES = 128 * 1024;

interface MockBspInvoiceRow {
  category: (typeof BSP_CATEGORY_VALUES)[number];
  market: string | null;
  volume: number;
  amount_micros: number;
}

function bspGapPercent(amount: number, reference: number): number | null {
  const gap = amount - reference;
  if (reference === 0) return gap === 0 ? 0 : null;
  return gap / reference;
}

function bspComparisonRow(row: MockBspInvoiceRow, currency: string): BspComparisonRow {
  const inInvoiceCurrency = currency === "USD";
  const comparable = (amount: number, reference: number) => ({
    currency: "USD",
    converted: false,
    rate_date: null,
    gap_micros: inInvoiceCurrency ? amount - reference : null,
    gap_percent: inInvoiceCurrency ? bspGapPercent(amount, reference) : null,
  });
  const market = row.market ? BSP_MARKET_RATES[row.market.trim().toLowerCase()] : undefined;
  const rate = market?.[row.category];
  const metaVolume = row.volume;
  let meta: BspComparisonRow["meta"];
  let rateCard: BspRateCardComparison;
  if (row.category === "service") {
    meta = {
      state: "no_data",
      volume: null,
      volume_gap: null,
      cost_micros: null,
      currency: null,
      converted: false,
      rate_date: null,
      gap_micros: null,
      gap_percent: null,
    };
    rateCard = {
      state: "no_rate",
      rate_micros: null,
      rate_currency: "USD",
      estimate_micros: null,
      currency: null,
      converted: false,
      rate_date: null,
      gap_micros: null,
      gap_percent: null,
    };
  } else if (row.market === null) {
    const perMessage = row.category === "marketing" ? 60_000 : 3_400;
    const cost = perMessage * row.volume;
    meta = {
      state: "compared",
      volume: metaVolume,
      volume_gap: 0,
      cost_micros: cost,
      currency: "USD",
      ...(() => {
        const c = comparable(row.amount_micros, cost);
        return {
          converted: c.converted,
          rate_date: c.rate_date,
          gap_micros: c.gap_micros,
          gap_percent: c.gap_percent,
        };
      })(),
    };
    rateCard = {
      state: "unknown_market",
      rate_micros: null,
      rate_currency: null,
      estimate_micros: null,
      currency: null,
      converted: false,
      rate_date: null,
      gap_micros: null,
      gap_percent: null,
    };
  } else if (!market || rate === undefined) {
    meta = {
      state: "no_data",
      volume: null,
      volume_gap: null,
      cost_micros: null,
      currency: null,
      converted: false,
      rate_date: null,
      gap_micros: null,
      gap_percent: null,
    };
    rateCard = market
      ? {
          state: "no_rate",
          rate_micros: null,
          rate_currency: "USD",
          estimate_micros: null,
          currency: null,
          converted: false,
          rate_date: null,
          gap_micros: null,
          gap_percent: null,
        }
      : {
          state: "unknown_market",
          rate_micros: null,
          rate_currency: null,
          estimate_micros: null,
          currency: null,
          converted: false,
          rate_date: null,
          gap_micros: null,
          gap_percent: null,
        };
  } else if (row.category === "utility" && row.market.trim().toLowerCase() === "brazil") {
    meta = {
      state: "cost_not_returned",
      volume: metaVolume,
      volume_gap: 0,
      cost_micros: null,
      currency: null,
      converted: false,
      rate_date: null,
      gap_micros: null,
      gap_percent: null,
    };
    const estimate = rate * row.volume;
    const c = comparable(row.amount_micros, estimate);
    rateCard = {
      state: "estimated",
      rate_micros: rate,
      rate_currency: "USD",
      estimate_micros: estimate,
      currency: c.currency,
      converted: c.converted,
      rate_date: c.rate_date,
      gap_micros: c.gap_micros,
      gap_percent: c.gap_percent,
    };
  } else {
    const cost = Math.round(rate * 0.96) * row.volume;
    const c = comparable(row.amount_micros, cost);
    meta = {
      state: "compared",
      volume: metaVolume,
      volume_gap: 0,
      cost_micros: cost,
      currency: "USD",
      converted: c.converted,
      rate_date: c.rate_date,
      gap_micros: c.gap_micros,
      gap_percent: c.gap_percent,
    };
    const estimate = rate * row.volume;
    const r = comparable(row.amount_micros, estimate);
    rateCard = {
      state: "estimated",
      rate_micros: rate,
      rate_currency: "USD",
      estimate_micros: estimate,
      currency: r.currency,
      converted: r.converted,
      rate_date: r.rate_date,
      gap_micros: r.gap_micros,
      gap_percent: r.gap_percent,
    };
  }
  return {
    category: row.category,
    market: row.market,
    volume: row.volume,
    bsp_amount_micros: row.amount_micros,
    meta,
    rate_card: rateCard,
  };
}

function splitMockCsv(line: string): string[] | null {
  const out: string[] = [];
  let cur = "";
  let quoted = false;
  let atStart = true;
  for (let i = 0; i < line.length; i += 1) {
    const c = line[i]!;
    if (quoted) {
      if (c === '"' && line[i + 1] === '"') {
        cur += '"';
        i += 1;
      } else if (c === '"') {
        quoted = false;
        if (i + 1 < line.length && line[i + 1] !== ",") return null;
      } else cur += c;
      continue;
    }
    if (c === '"' && atStart) {
      quoted = true;
      atStart = false;
    } else if (c === '"') return null;
    else if (c === ",") {
      out.push(cur);
      cur = "";
      atStart = true;
    } else {
      cur += c;
      atStart = false;
    }
  }
  if (quoted) return null;
  out.push(cur);
  return out;
}

function parseMockAmount(text: string): number | null {
  const s = text.trim();
  if (!/^\d+(\.\d{1,6})?$/.test(s)) return null;
  const [whole, frac = ""] = s.split(".");
  const micros = Number(whole) * 1_000_000 + Number((frac + "000000").slice(0, 6));
  return Number.isSafeInteger(micros) ? micros : null;
}

function bspProblem(line: number, problem: InvoiceProblem) {
  return { status: 400 as const, body: { code: "invalid_invoice", line, problem } };
}

function validateMockInvoice(
  body: Partial<BspInvoiceRequest> | null,
): { rows: MockBspInvoiceRow[]; period: string; currency: string } | { status: 400; body: Record<string, unknown> } {
  if (!body) return { status: 400, body: { code: "invalid_body" } };
  const hasCsv = body.csv !== undefined && body.csv !== null;
  const hasRows = body.rows !== undefined && body.rows !== null;
  if (hasCsv === hasRows) return { status: 400, body: { code: "invalid_body" } };
  const period = typeof body.period === "string" ? body.period.trim() : "";
  if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(period) || Number(period.slice(0, 4)) < 2020)
    return bspProblem(0, "period");
  const currency = typeof body.currency === "string" ? body.currency.trim().toUpperCase() : "";
  if (!/^[A-Z]{3}$/.test(currency)) return bspProblem(0, "currency");
  const rows: MockBspInvoiceRow[] = [];
  const seen = new Set<string>();
  const pushRow = (
    rawCategory: string,
    rawMarket: string | null,
    volume: number,
    amount: number,
    line: number,
  ): { status: 400; body: Record<string, unknown> } | null => {
    const category = rawCategory.trim().toLowerCase() as MockBspInvoiceRow["category"];
    if (!(BSP_CATEGORY_VALUES as readonly string[]).includes(category)) return bspProblem(line, "category");
    const marketText = (rawMarket ?? "").trim();
    if (marketText.length > 80 || Array.from(marketText).some((ch) => ch.charCodeAt(0) < 32))
      return bspProblem(line, "market");
    const market = !marketText || marketText === "*" ? null : marketText;
    if (!Number.isInteger(volume) || volume < 0) return bspProblem(line, "volume");
    if (!Number.isInteger(amount) || amount < 0) return bspProblem(line, "amount");
    const key = `${category}:${market?.toLowerCase() ?? ""}`;
    if (seen.has(key)) return bspProblem(line, "duplicate_row");
    seen.add(key);
    if (rows.length >= 500) return bspProblem(line, "too_many_rows");
    rows.push({ category, market, volume, amount_micros: amount });
    return null;
  };
  if (hasCsv) {
    const text = String(body.csv);
    if (text.length > BSP_MAX_CSV_BYTES) return bspProblem(0, "too_large");
    const lines = text
      .replace(/^\uFEFF/, "")
      .split("\n")
      .map((l, i) => ({ line: i + 1, text: l.replace(/\r$/, "") }))
      .filter(({ text: l }) => l.trim() !== "" && !l.trimStart().startsWith("#"));
    const header = lines.shift();
    if (!header) return bspProblem(1, "header");
    const fields = splitMockCsv(header.text);
    const names = fields?.map((f) => f.trim().toLowerCase());
    const four =
      names?.length === 4 &&
      names[0] === "category" &&
      names[1] === "market" &&
      names[2] === "volume" &&
      names[3] === "amount";
    const three =
      names?.length === 3 && names[0] === "category" && names[1] === "volume" && names[2] === "amount";
    if (!four && !three) return bspProblem(header.line, "header");
    for (const { line, text: raw } of lines) {
      const f = splitMockCsv(raw);
      if (!f || f.length !== (four ? 4 : 3)) return bspProblem(line, "columns");
      const category = f[0]!;
      const market = four ? f[1]! : null;
      const volumeText = (four ? f[2]! : f[1]!).trim();
      const amountText = (four ? f[3]! : f[2]!).trim();
      const volume = /^\d{1,18}$/.test(volumeText) ? Number(volumeText) : NaN;
      const amount = parseMockAmount(amountText);
      const problem =
        pushRow(category, market, volume, amount ?? NaN, line);
      if (problem) return problem;
    }
    if (rows.length === 0) return bspProblem(header.line, "no_rows");
    return { rows, period, currency };
  }
  for (const raw of body.rows as BspInvoiceRowInput[]) {
    const problem = pushRow(
      typeof raw?.category === "string" ? raw.category : "",
      typeof raw?.market === "string" ? raw.market : null,
      typeof raw?.volume === "number" ? raw.volume : NaN,
      typeof raw?.amount_micros === "number" ? raw.amount_micros : NaN,
      0,
    );
    if (problem) return problem;
  }
  if (rows.length === 0) return bspProblem(0, "no_rows");
  return { rows, period, currency };
}

export class MockApi {
  /** The `auth` API: codes, users, the refresh-cookie session. */
  readonly auth = new MockAuthApi();
  readonly profiles = new Map<string, Profile>();
  private readonly billings = new Map<string, Billing>();
  private billingFailure: { status: number; code: string } | null = null;
  /** Orders sent to POST /billing/checkout and POST /billing/subscription, in order. */
  readonly checkouts: CheckoutOrder[] = [];
  private foundingOffer: FoundingOffer = NO_FOUNDING;
  private priceBand: RegionalBandId = "A";
  readonly planChanges: PlanOrder[] = [];
  /** Bodies sent to POST /templates/lint, in order. */
  readonly lints: LintRequest[] = [];
  private readonly lintUsed = new Map<string, number>();
  private readonly lintLimits = new Map<string, LintUsage["limit"]>();
  private aiAvailable = true;
  private readonly features: Record<string, boolean> = { ...MOCK_FEATURES };
  /** Calls of GET /workspace/features. */
  featureReads = 0;
  private aiOutcome: "done" | ReviewFailure = "done";
  private readonly aiUsed = new Map<string, number>();
  private readonly aiLimits = new Map<string, LintUsage["limit"]>();
  private readonly reviews = new Map<string, { workspaceId: string; polls: number; result: LintResult }>();

  private appealInPlan = true;
  /** Estimated Spend (ticket 29): on until a test calls `setSpendEmpty`. */
  private spendEmpty = false;
  private spendFailure: { status: number; code: string } | null = null;
  /** Latest BSP Reconciliation comparison per Workspace id. */
  private readonly bsp = new Map<string, BspComparison>();
  private readonly bspById = new Map<string, BspComparison>();
  private bspSeq = 0;
  /** Daily Budgets (ticket 32) per Workspace id. */
  private readonly budgets = new Map<string, { workspace: number | null; wabas: Map<string, number> }>();
  /** AI appeal texts per `<workspace>:<template>:<revision>`. */
  readonly appealDrafts = new Map<string, AppealDraft & { polls: number }>();

  /** The Plan includes the Appeal Pack (default true: Pro trial). */
  setAppealPackInPlan(included: boolean): void {
    this.appealInPlan = included;
  }

  /** Clears every Estimated Spend number (the empty state of the spend page). */
  setSpendEmpty(): void {
    this.spendEmpty = true;
  }

  /** Sets a feature flag for every Workspace (see `MOCK_FEATURES`). */
  setFeature(name: keyof typeof MOCK_FEATURES, enabled: boolean): void {
    this.features[name] = enabled;
  }

  /** A model is configured (default true). */
  setAiAvailable(available: boolean): void {
    this.aiAvailable = available;
  }

  /** How the next AI reviews end (default `done`). */
  setAiOutcome(outcome: "done" | ReviewFailure): void {
    this.aiOutcome = outcome;
  }

  /** Monthly AI Lint limit of `email`'s Workspace (default 20; null = not in the Plan). */
  setAiLimit(email: string, limit: LintUsage["limit"]): void {
    const profile = this.profile(email);
    if (!profile) throw new Error(`seed ${email} first`);
    this.aiLimits.set(profile.workspace.id, limit);
  }

  private aiUsage(workspaceId: string): LintUsage {
    const used = this.aiUsed.get(workspaceId) ?? 0;
    const limit = this.aiLimits.has(workspaceId) ? this.aiLimits.get(workspaceId)! : 20;
    const remaining = limit === null ? 0 : typeof limit === "number" ? Math.max(0, limit - used) : null;
    return { period: "2026-12", used, limit, remaining };
  }

  /** Monthly Lint limit of `email`'s Workspace (default "unlimited"; null = not in the Plan). */
  setLintLimit(email: string, limit: LintUsage["limit"]): void {
    const profile = this.profile(email);
    if (!profile) throw new Error(`seed ${email} first`);
    this.lintLimits.set(profile.workspace.id, limit);
  }

  private lintUsage(workspaceId: string): LintUsage {
    const used = this.lintUsed.get(workspaceId) ?? 0;
    const limit = this.lintLimits.has(workspaceId) ? this.lintLimits.get(workspaceId)! : "unlimited";
    const remaining = limit === null ? 0 : typeof limit === "number" ? Math.max(0, limit - used) : null;
    return { period: "2026-12", used, limit, remaining };
  }

  /** Templates per Workspace id (`MOCK_TEMPLATES` arrive with the first connection). */
  readonly templates = new Map<string, TemplateDetail[]>();
  /** Per-WABA template analytics consents of each Workspace (ticket 38). */
  readonly analyticsConsents = new Map<string, AnalyticsConsent[]>();

  /** Alerts per Workspace id, newest first (`MOCK_ALERTS` arrive with the first connection). */
  readonly alerts = new Map<string, AlertDetail[]>();

  /** Stored Channels per Workspace id (the owner email only once changed). */
  readonly channels = new Map<string, Channel[]>();
  private channelSeq = 0;
  private telegramAvailable = true;
  /** Checks until a pending Telegram link turns `linked` by itself (0 = never). */
  telegramLinkAfter = 1;
  private readonly telegramLinks = new Map<string, { workspaceId: string; checks: number; chat: string | null }>();
  private channelTestOutcome: ChannelTest = { status: "delivered", retryable: false, reason: null };
  /** Test-send cooldown in calls (1 = a second test of the same Channel is refused once). */
  testCooldown = 0;
  private readonly lastTests = new Set<string>();
  /** Channel ids tested, in order. */
  readonly channelTests: string[] = [];

  /** The product Telegram bot is configured (default true). */
  setTelegramAvailable(available: boolean): void {
    this.telegramAvailable = available;
  }

  /** The chat `title` sent `/start <code>` to the bot. */
  linkTelegram(code: string, title = "Ops team"): void {
    const link = this.telegramLinks.get(code);
    if (link) link.chat = title;
  }

  /** How the next "Send test" ends (default delivered). */
  /** Signing secrets handed out, in order (fake: `whsec_` + a counter). */
  readonly signingSecrets: string[] = [];

  private newSigningSecret(): string {
    const secret = `whsec_${String(this.signingSecrets.length + 1).padStart(64, "0")}`;
    this.signingSecrets.push(secret);
    return secret;
  }

  setChannelTestOutcome(outcome: ChannelTest): void {
    this.channelTestOutcome = outcome;
  }

  private ownerChannel(profile: Profile): Channel {
    const stored = (this.channels.get(profile.workspace.id) ?? []).find((c) => c.owner);
    const base: Channel = stored ?? {
      id: "owner-email", kind: "email", owner: true, name: "", target: null, locale: null, alert_types: null, created_at: 0, updated_at: 0,
    };
    return { ...base, target: profile.user.email };
  }

  private channelList(profile: Profile): Channel[] {
    return [this.ownerChannel(profile), ...(this.channels.get(profile.workspace.id) ?? []).filter((c) => !c.owner)];
  }

  /** Validates a Channel body; a Response is the error. */
  private channelFields(
    b: Record<string, unknown>,
    kind: string,
    workspaceId: string,
    creating: boolean,
  ): Partial<Channel> | Response {
    const out: Partial<Channel> = {};
    if (b.name !== undefined || creating) {
      const name = typeof b.name === "string" ? b.name.trim() : "";
      if (!name || name.length > 60) return error(400, "invalid_channel_name");
      out.name = name;
    }
    if (b.locale !== undefined) {
      if (b.locale !== null && !CHANNEL_LOCALES.includes(String(b.locale))) return error(400, "invalid_locale");
      out.locale = (b.locale as string | null) || null;
    }
    if (b.alert_types !== undefined) {
      const types = b.alert_types as string[] | null;
      if (types !== null && types.some((x) => !ALERT_TYPE_NAMES.includes(x as AlertType))) return error(400, "invalid_alert_type");
      out.alert_types = types as AlertType[] | null;
    }
    const targets = ["email", "webhook_url", "telegram_link"].filter((k) => b[k] !== undefined);
    if (targets.length > 1 || (creating && targets.length === 0)) return error(400, "invalid_channel");
    if (b.email !== undefined) {
      if (kind !== "email") return error(400, "invalid_channel");
      const email = String(b.email).trim().toLowerCase();
      if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)) return error(400, "invalid_email");
      out.target = email;
    }
    if (b.webhook_url !== undefined) {
      const pattern = kind === "action_webhook" ? PUBLIC_HTTPS : WEBHOOK_HOSTS[kind];
      if (!pattern) return error(400, "invalid_channel");
      const url = String(b.webhook_url).trim();
      if (!pattern.test(url)) return error(400, "invalid_webhook_url");
      out.target = maskWebhook(url);
    }
    if (b.telegram_link !== undefined) {
      if (kind !== "telegram") return error(400, "invalid_channel");
      if (!this.telegramAvailable) return error(503, "telegram_unavailable");
      const link = this.telegramLinks.get(String(b.telegram_link));
      if (!link || link.workspaceId !== workspaceId) return error(404, "telegram_link_not_found");
      if (!link.chat) return error(409, "telegram_link_pending");
      out.target = link.chat;
      this.telegramLinks.delete(String(b.telegram_link));
    }
    return out;
  }

  private channelHandlers() {
    const gate = (request: Request): Profile | Response => {
      const profile = this.authed(request);
      if (profile instanceof Response) return profile;
      if (!this.features.alerts || !this.features.alert_channels) return error(403, "feature_disabled");
      return profile;
    };
    return [
      http.get(CHANNELS_API, ({ request }) => {
        const profile = gate(request);
        if (profile instanceof Response) return profile;
        return HttpResponse.json({ channels: this.channelList(profile), telegram: { available: this.telegramAvailable }, max: MOCK_CHANNEL_MAX });
      }),
      http.post(CHANNELS_API, async ({ request }) => {
        const profile = gate(request);
        if (profile instanceof Response) return profile;
        const b = (await request.json().catch(() => null)) as Record<string, unknown> | null;
        if (!b || typeof b.kind !== "string") return error(400, "invalid_body");
        if (!["email", "slack", "discord", "telegram", "action_webhook"].includes(b.kind)) return error(400, "invalid_channel");
        if (b.kind === "action_webhook" && !this.features.action_webhook) return error(403, "feature_disabled");
        if (b.kind === "telegram" && !this.telegramAvailable) return error(503, "telegram_unavailable");
        if (this.channelList(profile).length >= MOCK_CHANNEL_MAX) return error(409, "channel_limit_reached");
        const fields = this.channelFields(b, b.kind, profile.workspace.id, true);
        if (fields instanceof Response) return fields;
        this.channelSeq += 1;
        const now = 1798600000 + this.channelSeq;
        const channel: Channel = {
          id: `c0ffee${String(this.channelSeq).padStart(26, "0")}`,
          kind: b.kind as Channel["kind"],
          owner: false,
          name: fields.name ?? "",
          target: fields.target ?? null,
          locale: fields.locale ?? null,
          alert_types: fields.alert_types ?? null,
          created_at: now,
          updated_at: now,
        };
        const list = this.channels.get(profile.workspace.id) ?? [];
        this.channels.set(profile.workspace.id, [...list, channel]);
        if (channel.kind !== "action_webhook") return HttpResponse.json({ channel }, { status: 201 });
        return HttpResponse.json({ channel, signing_secret: this.newSigningSecret() }, { status: 201 });
      }),
      http.patch(CHANNEL_API, async ({ request }) => {
        const profile = gate(request);
        if (profile instanceof Response) return profile;
        const id = decodeURIComponent(new URL(request.url).pathname.split("/").pop() ?? "");
        const b = (await request.json().catch(() => null)) as Record<string, unknown> | null;
        if (!b) return error(400, "invalid_body");
        const current = this.channelList(profile).find((c) => c.id === id);
        if (!current) return error(404, "channel_not_found");
        if (current.owner && ["name", "email", "webhook_url", "telegram_link"].some((k) => b[k] !== undefined))
          return error(409, "channel_not_editable");
        const fields = this.channelFields(b, current.kind, profile.workspace.id, false);
        if (fields instanceof Response) return fields;
        const next: Channel = { ...current, ...fields, updated_at: current.updated_at + 1 };
        const list = (this.channels.get(profile.workspace.id) ?? []).filter((c) => c.id !== id);
        this.channels.set(profile.workspace.id, current.owner ? [next, ...list] : [...list, next].sort((a, c) => a.created_at - c.created_at));
        return HttpResponse.json({ channel: current.owner ? { ...next, target: profile.user.email } : next });
      }),
      http.delete(CHANNEL_API, ({ request }) => {
        const profile = gate(request);
        if (profile instanceof Response) return profile;
        const id = decodeURIComponent(new URL(request.url).pathname.split("/").pop() ?? "");
        if (id === "owner-email") return error(409, "channel_not_removable");
        const list = this.channels.get(profile.workspace.id) ?? [];
        if (!list.some((c) => c.id === id)) return error(404, "channel_not_found");
        this.channels.set(profile.workspace.id, list.filter((c) => c.id !== id));
        return new HttpResponse(null, { status: 204 });
      }),
      http.post(CHANNEL_TEST_API, ({ request }) => {
        const profile = gate(request);
        if (profile instanceof Response) return profile;
        const parts = new URL(request.url).pathname.split("/");
        parts.pop();
        const id = decodeURIComponent(parts.pop() ?? "");
        if (!this.channelList(profile).some((c) => c.id === id)) return error(404, "channel_not_found");
        const key = `${profile.workspace.id}:${id}`;
        if (this.testCooldown > 0 && this.lastTests.has(key)) return error(429, "channel_test_cooldown");
        this.lastTests.add(key);
        this.channelTests.push(id);
        return HttpResponse.json(this.channelTestOutcome);
      }),
      http.post(SIGNING_SECRET_API, ({ request }) => {
        const profile = gate(request);
        if (profile instanceof Response) return profile;
        if (!this.features.action_webhook) return error(403, "feature_disabled");
        const parts = new URL(request.url).pathname.split("/");
        parts.pop();
        const id = decodeURIComponent(parts.pop() ?? "");
        const channel = this.channelList(profile).find((c) => c.id === id);
        if (!channel) return error(404, "channel_not_found");
        if (channel.kind !== "action_webhook") return error(409, "channel_not_editable");
        return HttpResponse.json({ channel, signing_secret: this.newSigningSecret() });
      }),
      http.post(TELEGRAM_LINKS_API, ({ request }) => {
        const profile = gate(request);
        if (profile instanceof Response) return profile;
        if (!this.telegramAvailable) return error(503, "telegram_unavailable");
        const code = `tg${String(this.telegramLinks.size + 1).padStart(30, "0")}`;
        this.telegramLinks.set(code, { workspaceId: profile.workspace.id, checks: 0, chat: null });
        return HttpResponse.json(
          { code, chat_url: `https://t.me/WabaWatchdogBot?start=${code}`, group_url: `https://t.me/WabaWatchdogBot?startgroup=${code}`, expires_at: 1798601800 },
          { status: 201 },
        );
      }),
      http.get(TELEGRAM_LINK_API, ({ request }) => {
        const profile = gate(request);
        if (profile instanceof Response) return profile;
        if (!this.telegramAvailable) return error(503, "telegram_unavailable");
        const code = decodeURIComponent(new URL(request.url).pathname.split("/").pop() ?? "");
        const link = this.telegramLinks.get(code);
        if (!link || link.workspaceId !== profile.workspace.id) return error(404, "telegram_link_not_found");
        link.checks += 1;
        if (!link.chat && this.telegramLinkAfter > 0 && link.checks >= this.telegramLinkAfter) link.chat = "Ops team";
        return HttpResponse.json(link.chat ? { status: "linked", chat_title: link.chat } : { status: "pending", chat_title: null });
      }),
    ];
  }

  private readonly thresholdDefs: AlertThreshold[] = structuredClone(MOCK_ALERT_THRESHOLDS);
  /** Alert threshold overrides per Workspace id, by key. */
  readonly thresholdOverrides = new Map<string, Map<string, ThresholdValue>>();
  private thresholdsEditable = true;

  /** `false`: GET /alerts/settings answers `can_edit: false`, PUT 403 forbidden (not the owner). */
  setThresholdsEditable(editable: boolean): void {
    this.thresholdsEditable = editable;
  }

  /** Adds a threshold entry (e.g. one a later ticket adds, unknown to the app catalog). */
  addThreshold(threshold: AlertThreshold): void {
    this.thresholdDefs.push(structuredClone(threshold));
  }

  private threshold(workspaceId: string, def: AlertThreshold): AlertThreshold {
    const override = this.thresholdOverrides.get(workspaceId)?.get(def.key) ?? null;
    return {
      ...structuredClone(def),
      override,
      value: override ?? def.default,
      source: override !== null ? "workspace" : def.source === "workspace" ? "code" : def.source,
    };
  }

  /** Meta App Connections per Workspace id. */
  readonly connections = new Map<string, MetaConnection[]>();
  private connectionSeq = 0;
  private verifyTokenSeq = 0;
  /** What `subscribed_apps` answers for the next subscription attempt (then `subscribed`). */
  private subscriptionOutcome: WebhookSubscriptionStatus = "subscribed";

  /** The next webhook subscription attempt gets `status` (e.g. `not_permitted`). */
  setSubscriptionOutcome(status: WebhookSubscriptionStatus): void {
    this.subscriptionOutcome = status;
  }

  private subscribe(connection: MetaConnection, otherApp: boolean): void {
    const status = otherApp ? "token_from_other_app" : this.subscriptionOutcome;
    this.subscriptionOutcome = "subscribed";
    for (const waba of connection.wabas) {
      waba.health.subscription = { status, at: 1798400000 };
      waba.health.state = waba.health.last_event_at ? "healthy" : "awaiting_first_event";
    }
  }

  private newVerifyToken(): string {
    this.verifyTokenSeq += 1;
    return `fakeverifytoken${String(this.verifyTokenSeq).padStart(4, "0")}`;
  }

  /** The Workspace's connection, or an error response. */
  private ownConnection(request: Request, id: unknown, needsWebhook: boolean): MetaConnection | Response {
    const profile = this.authed(request);
    if (profile instanceof Response) return profile;
    if (!this.features.waba_connections || !this.features.webhook_mode) return error(403, "feature_disabled");
    const connection = (this.connections.get(profile.workspace.id) ?? []).find((c) => c.id === id);
    if (!connection) return error(404, "connection_not_found");
    if (needsWebhook && !connection.webhook) return error(409, "webhook_not_enabled");
    return connection;
  }

  /** Pre-connects WABA 1001 for `email`'s Workspace (token ending `0001`). */
  seedConnection(email: string): MetaConnection {
    const profile = this.profile(email);
    if (!profile) throw new Error(`seed ${email} first`);
    return this.addConnection(profile.workspace.id, META_TOKENS.readOnly, [MOCK_WABA]);
  }

  private readonly usedSignupCodes = new Set<string>();

  private addConnection(workspaceId: string, token: string, wabas: ConnectedWaba[]): MetaConnection {
    this.connectionSeq += 1;
    const connection: MetaConnection = {
      id: `conn-${this.connectionSeq}`,
      data_mode: "polling",
      token_last4: token.slice(-4),
      created_at: 1798300000,
      token_updated_at: null,
      webhook: null,
      wabas: structuredClone(wabas),
    };
    this.connections.set(workspaceId, [...(this.connections.get(workspaceId) ?? []), connection]);
    if (wabas.some((w) => w.id === MOCK_WABA.id) && !this.templates.has(workspaceId))
      this.templates.set(workspaceId, structuredClone(MOCK_TEMPLATES));
    if (wabas.some((w) => w.id === MOCK_WABA.id) && !this.alerts.has(workspaceId))
      this.alerts.set(workspaceId, structuredClone(MOCK_ALERTS).reverse());
    return connection;
  }

  /** Sets the billing state of `email`'s Workspace (default: `trialBilling`). */
  setBilling(email: string, billing: (workspaceId: string) => Billing): void {
    const profile = this.profile(email);
    if (!profile) throw new Error(`seed ${email} first`);
    this.billings.set(profile.workspace.id, billing(profile.workspace.id));
  }

  /** Sets the founding-member offer every GET /billing reports (default: not available). */
  setFoundingOffer(offer: Partial<FoundingOffer>): void {
    this.foundingOffer = { ...NO_FOUNDING, ...offer };
  }

  /** Sets the Regional Band every GET /billing reports and checkout charges (default `A`). */
  setPriceBand(band: RegionalBandId): void {
    this.priceBand = band;
  }

  /** Makes every GET /billing fail (e.g. 500 `generic`, 0 = network error); `null` heals it. */
  failBilling(status: number | null = 500, code = "generic"): void {
    this.billingFailure = status === null ? null : { status, code };
  }

  /** Makes every GET /spend call fail (e.g. 500 `generic`, 0 = network error); `null` heals it. */
  failSpend(status: number | null = 500, code = "generic"): void {
    this.spendFailure = status === null ? null : { status, code };
  }

  private budgetsJson(profile: Profile) {
    const ws = profile.workspace.id;
    const state = this.budgets.get(ws) ?? { workspace: null, wabas: new Map<string, number>() };
    const seen = new Set<string>();
    const wabas: Array<{ waba_id: string; name: string | null; budget_micros: number | null }> = [];
    for (const connection of this.connections.get(ws) ?? []) {
      for (const waba of connection.wabas) {
        if (seen.has(waba.id)) continue;
        seen.add(waba.id);
        wabas.push({ waba_id: waba.id, name: waba.name, budget_micros: state.wabas.get(waba.id) ?? null });
      }
    }
    for (const [id, amount] of state.wabas) {
      if (!seen.has(id)) wabas.push({ waba_id: id, name: null, budget_micros: amount });
    }
    wabas.sort((a, b) => a.waba_id.localeCompare(b.waba_id));
    return {
      currency: profile.workspace.currency,
      workspace_budget_micros: state.workspace,
      wabas,
      can_edit: profile.member.role === "owner",
    };
  }

  private spendFailureResponse() {
    if (!this.spendFailure) return null;
    if (this.spendFailure.status === 0) return HttpResponse.error();
    return error(this.spendFailure.status, this.spendFailure.code);
  }

  /** Pre-creates an profile (e.g. an already onboarded user) with its login user. */
  seed(email: string, overrides: { onboarded?: boolean; language?: Profile["user"]["language"] } = {}): Profile {
    const user = this.auth.seedUser(email);
    const profile = this.provision(user.id, email, false);
    profile.workspace.onboarding_completed = overrides.onboarded ?? true;
    profile.user.language = overrides.language ?? null;
    return profile;
  }

  profile(email: string): Profile | undefined {
    return this.profiles.get(email.toLowerCase());
  }

  private provision(sub: string, email: string, admin: boolean): Profile {
    const key = email.toLowerCase();
    let profile = this.profiles.get(key);
    if (!profile) {
      profile = {
        user: { id: sub, email: key, language: null, is_admin: admin },
        member: { role: "owner" },
        workspace: {
          id: `ws_${this.profiles.size + 1}`,
          timezone: "UTC",
          currency: "USD",
          onboarding_completed: false,
          created_at: 1798300000,
        },
      };
      this.profiles.set(key, profile);
    }
    return profile;
  }

  private authed(request: Request): Profile | Response {
    const header = request.headers.get("authorization");
    const claims = this.auth.claims(header) ?? decodeDevToken(header);
    if (claims === "invalid" || !claims?.email) return error(401, "unauthorized");
    if (isDisposable(claims.email)) return error(403, "disposable_email");
    return this.provision(claims.sub, claims.email, claims.role === "admin");
  }

  handlers() {
    return [
      ...this.auth.handlers(),
      http.get("*/workspace", ({ request }) => {
        const profile = this.authed(request);
        return profile instanceof Response ? profile : HttpResponse.json(profile);
      }),
      http.get("*/workspace/features", ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        this.featureReads += 1;
        return HttpResponse.json({ features: { ...this.features } }, { headers: { "cache-control": "private, max-age=30" } });
      }),
      http.patch("*/workspace", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const body = (await request.json()) as Record<string, unknown>;
        if (body.timezone !== undefined && !knownZone(String(body.timezone))) return error(422, "invalid_timezone");
        if (body.currency !== undefined && !/^[A-Za-z]{3}$/.test(String(body.currency)))
          return error(422, "invalid_currency");
        if (body.timezone !== undefined) profile.workspace.timezone = String(body.timezone);
        if (body.currency !== undefined) profile.workspace.currency = String(body.currency).toUpperCase();
        if (body.onboarding_completed !== undefined)
          profile.workspace.onboarding_completed = Boolean(body.onboarding_completed);
        return HttpResponse.json(profile);
      }),
      http.patch("*/workspace/me", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const { language } = (await request.json()) as { language: string };
        const locale = APP_LOCALES.find((l) => l === language);
        if (!locale) return error(422, "invalid_language");
        profile.user.language = locale;
        return HttpResponse.json(profile);
      }),
      http.get("*/connections", ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.waba_connections) return error(403, "feature_disabled");
        return HttpResponse.json({ connections: this.connections.get(profile.workspace.id) ?? [] });
      }),
      http.post("*/connections", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.waba_connections) return error(403, "feature_disabled");
        const body = (await request.json()) as { system_user_token?: string; waba_id?: string };
        const token = body.system_user_token?.trim() ?? "";
        const known = Object.values(META_TOKENS) as string[];
        if (!known.includes(token)) return error(422, "token_invalid");
        if (token === META_TOKENS.taken) return error(409, "waba_already_connected");
        let wabas = [MOCK_WABA];
        if (token === META_TOKENS.noTargets) {
          if (!body.waba_id) return error(422, "waba_id_required");
          if (body.waba_id !== MOCK_WABA_2.id) return error(422, "waba_not_accessible");
          wabas = [MOCK_WABA_2];
        }
        const mine = this.connections.get(profile.workspace.id) ?? [];
        if (mine.some((c) => c.wabas.some((w) => wabas.some((x) => x.id === w.id))))
          return error(409, "waba_already_in_workspace");
        const connection = this.addConnection(profile.workspace.id, token, wabas);
        return HttpResponse.json({ connection, read_only: token !== META_TOKENS.messaging }, { status: 201 });
      }),
      http.post("*/connections/tech-provider", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.waba_connections || !this.features.tech_provider) return error(403, "feature_disabled");
        const body = (await request.json()) as { code?: string; waba_id?: string };
        if (body.code !== MOCK_SIGNUP.code || this.usedSignupCodes.has(body.code)) return error(422, "signup_code_invalid");
        if (body.waba_id !== MOCK_SIGNUP.wabaId) return error(422, "waba_not_accessible");
        const mine = this.connections.get(profile.workspace.id) ?? [];
        if (mine.some((c) => c.wabas.some((w) => w.id === MOCK_WABA.id))) return error(409, "waba_already_in_workspace");
        this.usedSignupCodes.add(body.code);
        const connection = this.addConnection(profile.workspace.id, "", [MOCK_WABA]);
        connection.data_mode = "tech_provider";
        connection.token_last4 = null;
        this.subscribe(connection, false);
        return HttpResponse.json({ connection }, { status: 201 });
      }),
      http.post("*/connections/:id/tech-provider/subscribe", ({ request, params }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.waba_connections || !this.features.tech_provider) return error(403, "feature_disabled");
        const connection = (this.connections.get(profile.workspace.id) ?? []).find((c) => c.id === params.id);
        if (!connection) return error(404, "connection_not_found");
        if (connection.data_mode !== "tech_provider") return error(409, "tech_provider_connection");
        this.subscribe(connection, false);
        return HttpResponse.json({ connection });
      }),
      http.put("*/connections/:id/token", async ({ request, params }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.waba_connections) return error(403, "feature_disabled");
        const connection = (this.connections.get(profile.workspace.id) ?? []).find((c) => c.id === params.id);
        if (!connection) return error(404, "connection_not_found");
        const { system_user_token: token = "" } = (await request.json()) as { system_user_token?: string };
        const readers: string[] = [META_TOKENS.readOnly, META_TOKENS.readOnly2, META_TOKENS.messaging];
        if (!(Object.values(META_TOKENS) as string[]).includes(token)) return error(422, "token_invalid");
        if (!readers.includes(token)) return error(422, "waba_not_accessible");
        connection.token_last4 = token.slice(-4);
        connection.token_updated_at = 1798400000;
        return HttpResponse.json({ connection, read_only: token !== META_TOKENS.messaging });
      }),
      http.delete("*/connections/:id", ({ request, params }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.waba_connections) return error(403, "feature_disabled");
        const list = this.connections.get(profile.workspace.id) ?? [];
        if (!list.some((c) => c.id === params.id)) return error(404, "connection_not_found");
        this.connections.set(
          profile.workspace.id,
          list.filter((c) => c.id !== params.id),
        );
        return new HttpResponse(null, { status: 204 });
      }),
      http.put("*/connections/:id/webhook", async ({ request, params }) => {
        const connection = this.ownConnection(request, params.id, false);
        if (connection instanceof Response) return connection;
        const body = (await request.json()) as { app_id?: string; app_secret?: string };
        const appId = body.app_id?.trim() ?? "";
        if (!/^\d{1,32}$/.test(appId)) return error(422, "app_id_invalid");
        const known = appId === MOCK_APP.id || appId === MOCK_APP.otherId;
        if (!known || body.app_secret?.trim() !== MOCK_APP.secret) return error(422, "app_secret_invalid");
        connection.data_mode = "webhook";
        connection.webhook = { path: `/webhooks/meta/${connection.id}`, app_id: appId, configured_at: 1798400000 };
        this.subscribe(connection, appId === MOCK_APP.otherId);
        return HttpResponse.json({ connection, verify_token: this.newVerifyToken() });
      }),
      http.post("*/connections/:id/webhook/subscribe", ({ request, params }) => {
        const connection = this.ownConnection(request, params.id, true);
        if (connection instanceof Response) return connection;
        this.subscribe(connection, connection.webhook?.app_id === MOCK_APP.otherId);
        return HttpResponse.json({ connection });
      }),
      http.post("*/connections/:id/webhook/verify-token", ({ request, params }) => {
        const connection = this.ownConnection(request, params.id, true);
        if (connection instanceof Response) return connection;
        return HttpResponse.json({ connection, verify_token: this.newVerifyToken() });
      }),
      http.delete("*/connections/:id/webhook", ({ request, params }) => {
        const connection = this.ownConnection(request, params.id, true);
        if (connection instanceof Response) return connection;
        connection.data_mode = "polling";
        connection.webhook = null;
        for (const waba of connection.wabas) {
          waba.health.subscription = null;
          waba.health.state = "healthy";
        }
        return HttpResponse.json({ connection });
      }),
      http.get("*/billing", ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (this.billingFailure) {
          if (this.billingFailure.status === 0) return HttpResponse.error();
          return error(this.billingFailure.status, this.billingFailure.code);
        }
        const id = profile.workspace.id;
        const billing = this.billings.get(id) ?? trialBilling(id);
        return HttpResponse.json({ ...billing, founding_offer: this.foundingOffer, price_band: this.priceBand });
      }),
      http.post("*/billing/checkout", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const order = (await request.json()) as CheckoutOrder;
        if (!PAID.includes(order.plan)) return error(422, "invalid_plan");
        if (order.plan === "agency" && (order.wabas ?? 10) < 10) return error(422, "invalid_quantity");
        if (!cycleOffered(order.plan, order.cycle, this.priceBand)) return error(422, "cycle_not_offered");
        const id = profile.workspace.id;
        const sub = this.billings.get(id)?.subscription;
        if (sub && sub.status !== "canceled" && sub.status !== "paused") return error(409, "subscription_exists");
        const code = order.discount_code ?? null;
        if (code !== null) {
          const check = DISCOUNT_CODES[code];
          const refused = check ? check(order) : "discount_code_invalid";
          if (refused) return error(422, refused);
        }
        this.checkouts.push(order);
        const founding = code === null && order.cycle === "annual" && this.foundingOffer.available;
        const session: CheckoutSession = {
          items: priceItems(order, this.priceBand),
          custom_data: { workspace_id: id, workspace_token: `v1.fake-${id}` },
          customer: { email: profile.user.email },
          discount_code: code,
          discount_id: founding ? FOUNDING_DISCOUNT_ID : null,
          locale: ({ en: "en", "es-419": "es", "pt-BR": "pt-BR", "zh-CN": "zh-Hans" } as Record<string, string>)[order.locale] ?? null,
          success_url: `http://localhost:4310/${order.locale}/plan/?checkout=success`,
        };
        return HttpResponse.json(session);
      }),
      http.post("*/billing/subscription", async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const order = (await request.json()) as PlanOrder;
        const id = profile.workspace.id;
        const current = this.billings.get(id);
        const sub = current?.subscription;
        if (!current || !sub || sub.status === "canceled") return error(409, "no_subscription");
        if (!cycleOffered(order.plan, order.cycle, this.priceBand)) return error(422, "cycle_not_offered");
        this.planChanges.push(order);
        const next = subscribedBilling(order.plan, order.cycle, { ...sub, plan: order.plan, cycle: order.cycle, wabas: order.wabas ?? 1 })(id);
        this.billings.set(id, next);
        return HttpResponse.json({ ...next, price_band: this.priceBand });
      }),
      http.get(LINT_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const id = profile.workspace.id;
        if (!this.features.lint_rules) return error(403, "feature_disabled");
        return HttpResponse.json({
          languages: Object.keys(MOCK_LINT_PHRASES),
          usage: this.lintUsage(id),
          ai: { available: this.aiAvailable && !!this.features.ai_lint, usage: this.aiUsage(id) },
        });
      }),
      http.post(LINT_API, async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const body = (await request.json()) as LintRequest;
        if (!this.features.lint_rules) return error(403, "feature_disabled");
        if (!MOCK_LINT_PHRASES[body.language]) return error(422, "lint_language_unsupported");
        if (!body.draft?.body?.trim() || Array.from(body.draft.body).length > 1024) return error(422, "lint_draft_invalid");
        const id = profile.workspace.id;
        const usage = this.lintUsage(id);
        if (usage.limit === null) return HttpResponse.json({ code: "lint_not_in_plan", usage }, { status: 403 });
        if (usage.remaining === 0) return HttpResponse.json({ code: "lint_limit_reached", usage }, { status: 429 });
        this.lints.push(body);
        this.lintUsed.set(id, usage.used + 1);
        const { header, footer, buttons = [] } = body.draft;
        const findings = [
          ...(header ? mockFindings(body.language, "header", header) : []),
          ...mockFindings(body.language, "body", body.draft.body),
          ...(footer ? mockFindings(body.language, "footer", footer) : []),
          ...buttons.flatMap((b, index) => mockFindings(body.language, "button", b, { index })),
          ...Object.entries(body.samples ?? {}).flatMap(([variable, v]) => mockFindings(body.language, "sample", v, { variable })),
        ];
        let ai: LintResult["ai"] = { state: "off", usage: this.aiUsage(id) };
        if (body.ai) {
          const aiUsage = this.aiUsage(id);
          if (!this.features.ai_lint) ai = { state: "disabled", usage: aiUsage };
          else if (!this.aiAvailable) ai = { state: "unavailable", usage: aiUsage };
          else if (aiUsage.limit === null) ai = { state: "not_in_plan", usage: aiUsage };
          else if (aiUsage.remaining === 0) ai = { state: "limit_reached", usage: aiUsage };
          else {
            this.aiUsed.set(id, aiUsage.used + 1);
            const reviewId = `review-${this.reviews.size + 1}`;
            const phrase = MOCK_AI_PHRASES[body.language];
            const extra = phrase
              ? mockFindings(body.language, "body", body.draft.body, {}, [
                  { phrase, rule: "ai", signal: "promotion", severity: "medium" },
                ], "llm")
              : [];
            const merged = [...findings, ...extra];
            this.reviews.set(reviewId, {
              workspaceId: id,
              polls: 0,
              result: { language: body.language, verdict: verdictOf(merged), findings: merged, usage: aiUsage, ai: { state: "off", usage: aiUsage } },
            });
            ai = { state: "pending", review_id: reviewId, usage: this.aiUsage(id) };
          }
        }
        const result: LintResult = { language: body.language, verdict: verdictOf(findings), findings, usage: this.lintUsage(id), ai };
        return HttpResponse.json(result);
      }),
      http.get(CATALOG_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.template_monitoring) return error(403, "feature_disabled");
        const flagged = new URL(request.url).searchParams.get("flagged") === "true";
        const list = (this.templates.get(profile.workspace.id) ?? [])
          .map((t) => t.template)
          .filter((t) => !flagged || t.flag)
          .sort((a, b) => a.id.localeCompare(b.id));
        return HttpResponse.json({ templates: list, next: null });
      }),
      http.get(APPEAL_DRAFT_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.appeal_pack) return error(403, "feature_disabled");
        if (!this.appealInPlan) return error(403, "appeal_pack_not_in_plan");
        const url = new URL(request.url);
        const id = decodeURIComponent(url.pathname.split("/").at(-3) ?? "");
        const ws = profile.workspace.id;
        const draft = this.appealDrafts.get(`${ws}:${id}:${url.searchParams.get("revision")}`);
        if (draft && (draft.state === "pending" || draft.state === "running")) {
          draft.polls += 1;
          if (draft.polls < 2) draft.state = "running";
          else if (this.aiOutcome === "done") Object.assign(draft, { state: "done", text: MOCK_APPEAL_TEXT });
          else {
            Object.assign(draft, { state: "failed", failure: this.aiOutcome });
            this.aiUsed.set(ws, Math.max(0, (this.aiUsed.get(ws) ?? 1) - 1));
          }
        }
        return HttpResponse.json({ state: draft?.state ?? "none", draft: draft ? publicDraft(draft) : null, usage: this.aiUsage(ws) });
      }),
      http.post(APPEAL_DRAFT_API, async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.appeal_pack) return error(403, "feature_disabled");
        if (!this.appealInPlan) return error(403, "appeal_pack_not_in_plan");
        const { revision } = (await request.json()) as { revision: number };
        const id = decodeURIComponent(new URL(request.url).pathname.split("/").at(-3) ?? "");
        const ws = profile.workspace.id;
        const found = (this.templates.get(ws) ?? []).find((t) => t.template.id === id);
        if (!found) return error(404, "template_not_found");
        if (!mockAppealPack(found, revision, MOCK_NOW)) return error(404, "reclassification_not_found");
        const usage = this.aiUsage(ws);
        const refuse = (state: string) => HttpResponse.json({ state, draft: null, usage });
        if (!this.features.appeal_pack_ai_text) return refuse("disabled");
        if (!this.aiAvailable) return refuse("unavailable");
        if (usage.limit === null) return refuse("not_in_plan");
        if (usage.remaining === 0) return refuse("limit_reached");
        const key = `${ws}:${id}:${revision}`;
        const current = this.appealDrafts.get(key);
        if (current && (current.state === "pending" || current.state === "running")) {
          return HttpResponse.json({ state: current.state, draft: publicDraft(current), usage });
        }
        this.aiUsed.set(ws, usage.used + 1);
        const draft = { id: `draft-${this.appealDrafts.size + 1}`, state: "pending" as const, failure: null, text: null, created_at: MOCK_NOW, polls: 0 };
        this.appealDrafts.set(key, draft);
        return HttpResponse.json({ state: "pending", draft: publicDraft(draft), usage: this.aiUsage(ws) });
      }),
      http.get(APPEAL_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.appeal_pack) return error(403, "feature_disabled");
        if (!this.appealInPlan) return error(403, "appeal_pack_not_in_plan");
        const url = new URL(request.url);
        const id = decodeURIComponent(url.pathname.split("/").at(-2) ?? "");
        const ws = profile.workspace.id;
        const found = (this.templates.get(ws) ?? []).find((t) => t.template.id === id);
        if (!found) return error(404, "template_not_found");
        const revision = Number(url.searchParams.get("revision")) || null;
        const pack = mockAppealPack(found, revision, MOCK_NOW);
        if (!pack) return error(404, "reclassification_not_found");
        const usage = this.aiUsage(ws);
        const state = !this.features.appeal_pack_ai_text
          ? "disabled"
          : !this.aiAvailable
            ? "unavailable"
            : usage.limit === null
              ? "not_in_plan"
              : usage.remaining === 0
                ? "limit_reached"
                : "available";
        const draft = this.appealDrafts.get(`${ws}:${id}:${pack.reclassification.revision}`);
        return HttpResponse.json({ ...pack, ai: { state, usage }, draft: draft ? publicDraft(draft) : null });
      }),
      http.get(ANALYTICS_CONSENTS_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.template_monitoring) return error(403, "feature_disabled");
        return HttpResponse.json({ consents: this.analyticsConsents.get(profile.workspace.id) ?? [] });
      }),
      http.post(ANALYTICS_CONSENTS_API, async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.template_monitoring) return error(403, "feature_disabled");
        if (profile.member.role !== "owner") return error(403, "forbidden");
        const body = (await request.json().catch(() => null)) as { connection_id?: string; waba_id?: string } | null;
        if (!body || typeof body.connection_id !== "string" || typeof body.waba_id !== "string") return error(400, "invalid_body");
        const ws = profile.workspace.id;
        const connection = (this.connections.get(ws) ?? []).find((c) => c.id === body.connection_id);
        const waba = connection?.wabas.find((w) => w.id === body.waba_id);
        if (!connection || !waba) return error(404, "connection_not_found");
        const list = this.analyticsConsents.get(ws) ?? [];
        let consent = list.find((c) => c.waba_id === body.waba_id);
        if (!consent) {
          consent = {
            waba_id: body.waba_id,
            connection_id: body.connection_id,
            consented_by_id: profile.user.id,
            consented_by_email: profile.user.email,
            consented_at: MOCK_NOW,
          };
          this.analyticsConsents.set(ws, [...list, consent]);
        }
        return HttpResponse.json({ consent }, { status: 201 });
      }),
      http.get(TEMPLATE_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.template_monitoring) return error(403, "feature_disabled");
        const id = decodeURIComponent(new URL(request.url).pathname.split("/").pop() ?? "");
        const found = (this.templates.get(profile.workspace.id) ?? []).find((t) => t.template.id === id);
        return found ? HttpResponse.json(found) : error(404, "template_not_found");
      }),
      // Daily Budgets (ticket 32).
      http.get(SPEND_BUDGETS_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const failed = this.spendFailureResponse();
        if (failed) return failed;
        return HttpResponse.json(this.budgetsJson(profile));
      }),
      http.put(SPEND_BUDGETS_API, async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (profile.member.role !== "owner") return error(403, "forbidden");
        const body = (await request.json()) as { scope?: string; waba_id?: string | null; amount_micros?: number | null };
        const scope = body.scope;
        if (scope !== "workspace" && scope !== "waba") return error(422, "invalid_budget_scope");
        if (scope === "workspace" && body.waba_id != null && body.waba_id !== "") return error(422, "invalid_budget_scope");
        const wabaId = scope === "waba" ? body.waba_id : null;
        if (scope === "waba" && (typeof wabaId !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(wabaId))) return error(422, "invalid_waba");
        const amount = body.amount_micros ?? null;
        if (amount !== null && (!Number.isInteger(amount) || amount <= 0 || amount > 1_000_000_000_000_000)) return error(422, "invalid_budget_amount");
        const state = this.budgets.get(profile.workspace.id) ?? { workspace: null, wabas: new Map<string, number>() };
        if (scope === "workspace") state.workspace = amount;
        else if (amount === null) state.wabas.delete(wabaId!);
        else state.wabas.set(wabaId!, amount);
        this.budgets.set(profile.workspace.id, state);
        return HttpResponse.json(this.budgetsJson(profile));
      }),
      // Spend (ticket 29): no feature flag (core product, like the backend);
      // `today` falls back to the Workspace Currency when nothing is billed yet.
      // BSP Reconciliation (ticket 39): the backend's flag, validation and
      // comparison states over a small fixed rate table.
      http.get(SPEND_BSP_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.bsp_reconciliation) return error(403, "feature_disabled");
        const failed = this.spendFailureResponse();
        if (failed) return failed;
        const latest = this.bsp.get(profile.workspace.id);
        return latest ? HttpResponse.json(latest) : error(404, "not_found");
      }),
      http.get(SPEND_BSP_ID_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.bsp_reconciliation) return error(403, "feature_disabled");
        const failed = this.spendFailureResponse();
        if (failed) return failed;
        const id = decodeURIComponent(new URL(request.url).pathname.split("/").pop() ?? "");
        const found = this.bspById.get(`${profile.workspace.id}:${id}`);
        return found ? HttpResponse.json(found) : error(404, "not_found");
      }),
      http.post(SPEND_BSP_API, async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.bsp_reconciliation) return error(403, "feature_disabled");
        if (profile.member.role !== "owner") return error(403, "forbidden");
        const failed = this.spendFailureResponse();
        if (failed) return failed;
        const sent = (await request.json().catch(() => null)) as Partial<BspInvoiceRequest> | null;
        const parsed = validateMockInvoice(sent);
        if ("status" in parsed) return HttpResponse.json(parsed.body, { status: parsed.status });
        this.bspSeq += 1;
        const id = `bsp-${String(this.bspSeq).padStart(4, "0")}`;
        const comparison: BspComparison = {
          submission: {
            id,
            period: parsed.period,
            currency: parsed.currency,
            submitted_at: MOCK_BSP_TIME,
            submitted_by: profile.user.id,
            row_count: parsed.rows.length,
          },
          rows: parsed.rows.map((row) => bspComparisonRow(row, parsed.currency)),
        };
        this.bsp.set(profile.workspace.id, comparison);
        this.bspById.set(`${profile.workspace.id}:${id}`, comparison);
        return HttpResponse.json(comparison, { status: 201 });
      }),
      http.get(SPEND_TODAY_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const failed = this.spendFailureResponse();
        if (failed) return failed;
        if (this.spendEmpty)
          return HttpResponse.json({
            date: utcDay(0),
            totals: [{
              currency: profile.workspace.currency,
              micros: 0,
              messages: 0,
              free_messages: 0,
              unpriced_messages: 0,
              converted: false,
              rate_date: null,
            }],
          });
        return HttpResponse.json({ date: utcDay(0), totals: [SPEND_USD, SPEND_EUR] });
      }),
      http.get(SPEND_DAYS_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const failed = this.spendFailureResponse();
        if (failed) return failed;
        const url = new URL(request.url);
        const from = url.searchParams.get("from");
        const to = url.searchParams.get("to");
        if (!isSpendDate(from) || !isSpendDate(to) || from > to) return error(400, "invalid_query");
        if (this.spendEmpty) return HttpResponse.json({ days: [] });
        // The seeded three days: today (USD + EUR), yesterday (USD only) and the
        // day before (USD + EUR again).
        const days = [
          { date: utcDay(0), ...SPEND_USD },
          { date: utcDay(0), ...SPEND_EUR },
          { date: utcDay(-1), ...SPEND_USD, rate_date: utcDay(-1), micros: 125_000_000, messages: 2000, free_messages: 0, unpriced_messages: 0 },
          { date: utcDay(-2), ...SPEND_USD, rate_date: utcDay(-2) },
          { date: utcDay(-2), ...SPEND_EUR },
        ];
        return HttpResponse.json({ days: days.filter((d) => d.date >= from && d.date <= to) });
      }),
      http.get(SPEND_BREAKDOWN_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const failed = this.spendFailureResponse();
        if (failed) return failed;
        const query = new URL(request.url).searchParams;
        const date = query.get("date");
        const dimension = query.get("dimension");
        if (!isSpendDate(date) || !SPEND_DIMENSIONS.includes(dimension as SpendDimension))
          return error(400, "invalid_query");
        // The mock has no history: any valid date returns today's rows.
        return HttpResponse.json({
          date: utcDay(0),
          dimension,
          rows: this.spendEmpty ? [] : MOCK_SPEND_ROWS[dimension as SpendDimension],
        });
      }),
      http.get(SPEND_RECONCILE_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const failed = this.spendFailureResponse();
        if (failed) return failed;
        const url = new URL(request.url);
        const from = url.searchParams.get("from");
        const to = url.searchParams.get("to");
        if (!isSpendDate(from) || !isSpendDate(to) || from > to) return error(400, "invalid_query");
        if (this.spendEmpty) return HttpResponse.json({ days: [] });
        const yesterday = {
          currency: "USD",
          micros: 125_000_000,
          messages: 2000,
          free_messages: 0,
          unpriced_messages: 0,
          converted: false,
          rate_date: null,
        };
        const days = [
          {
            date: utcDay(-2),
            currency: "USD",
            state: "no_meta_data",
            estimated: SPEND_USD,
            meta: null,
            accuracy: null,
            gap_micros: null,
            volume_gap: null,
          },
          {
            date: utcDay(-1),
            currency: "USD",
            state: "cost_not_returned",
            estimated: yesterday,
            meta: { volume: 2000, cost_micros: null },
            accuracy: null,
            gap_micros: null,
            volume_gap: 0,
          },
          {
            date: utcDay(0),
            currency: "USD",
            state: "compared",
            estimated: SPEND_USD,
            meta: { volume: 1000, cost_micros: 60_000_000 },
            accuracy: 62_500_000 / 60_000_000,
            gap_micros: 2_500_000,
            volume_gap: 0,
          },
        ];
        return HttpResponse.json({ days: days.filter((d) => d.date >= from && d.date <= to) });
      }),
      http.get(REVIEW_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        const reviewId = decodeURIComponent(new URL(request.url).pathname.split("/").pop() ?? "");
        const review = this.reviews.get(reviewId);
        if (!review || review.workspaceId !== profile.workspace.id) return error(404, "lint_review_not_found");
        review.polls += 1;
        const base = { id: reviewId, failure: null, report: null };
        let body: LintReview;
        if (review.polls < 2) body = { ...base, state: "running", usage: this.aiUsage(review.workspaceId) };
        else if (this.aiOutcome === "done") {
          const { language, verdict, findings } = review.result;
          body = { ...base, state: "done", report: { language, verdict, findings }, usage: this.aiUsage(review.workspaceId) };
        } else {
          if (review.polls === 2) this.aiUsed.set(review.workspaceId, Math.max(0, (this.aiUsed.get(review.workspaceId) ?? 1) - 1));
          body = { ...base, state: "failed", failure: this.aiOutcome, usage: this.aiUsage(review.workspaceId) };
        }
        return HttpResponse.json(body);
      }),
      // Before ALERT_API: `/alerts/channels` would match `/alerts/{id}`.
      ...this.channelHandlers(),
      http.get(ALERTS_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.alerts) return error(403, "feature_disabled");
        const q = new URL(request.url).searchParams;
        const state = q.get("state");
        const type = q.get("type");
        const list = (this.alerts.get(profile.workspace.id) ?? [])
          .map((a) => a.alert)
          .filter((a) => (!state || a.state === state) && (!type || a.type === type))
          .sort((a, b) => b.id.localeCompare(a.id));
        return HttpResponse.json({ alerts: list, next: null });
      }),
      http.get(THRESHOLDS_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.alerts) return error(403, "feature_disabled");
        return HttpResponse.json({
          thresholds: this.thresholdDefs.map((d) => this.threshold(profile.workspace.id, d)),
          can_edit: this.thresholdsEditable && profile.member.role === "owner",
        });
      }),
      http.put(THRESHOLD_API, async ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.alerts) return error(403, "feature_disabled");
        if (!this.thresholdsEditable || profile.member.role !== "owner") return error(403, "forbidden");
        const key = decodeURIComponent(new URL(request.url).pathname.split("/").pop() ?? "");
        const def = this.thresholdDefs.find((d) => d.key === key);
        if (!def) return error(404, "threshold_not_found");
        const sent = (await request.json().catch(() => null)) as { value?: unknown } | null;
        if (!sent || typeof sent !== "object" || !("value" in sent)) return error(400, "invalid_body");
        const value = sent.value as ThresholdValue | null;
        const workspaceId = profile.workspace.id;
        if (!this.thresholdOverrides.has(workspaceId)) this.thresholdOverrides.set(workspaceId, new Map());
        const overrides = this.thresholdOverrides.get(workspaceId)!;
        if (value === null) overrides.delete(key);
        else if (!thresholdValid(def, value)) return error(422, "threshold_invalid_value");
        else overrides.set(key, value);
        return HttpResponse.json({ threshold: this.threshold(workspaceId, def) });
      }),
      http.get(ALERT_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.alerts) return error(403, "feature_disabled");
        const id = decodeURIComponent(new URL(request.url).pathname.split("/").pop() ?? "");
        const found = (this.alerts.get(profile.workspace.id) ?? []).find((a) => a.alert.id === id);
        return found ? HttpResponse.json(found) : error(404, "alert_not_found");
      }),
      http.post(ALERT_ACTION_API, ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.features.alerts) return error(403, "feature_disabled");
        const parts = new URL(request.url).pathname.split("/");
        const action = parts.pop();
        const id = decodeURIComponent(parts.pop() ?? "");
        const found = (this.alerts.get(profile.workspace.id) ?? []).find((a) => a.alert.id === id);
        if (!found) return error(404, "alert_not_found");
        const a = found.alert;
        if (a.state === "resolved") return error(409, "alert_resolved");
        const now = 1798600000;
        if (action === "acknowledge" && a.state === "open") {
          a.state = "acknowledged";
          a.acknowledged = { at: now, by: profile.user.email };
        } else if (action === "resolve") {
          a.state = "resolved";
          a.resolved = { at: now, by: profile.user.email, reason: "by_user", superseded_by: null, recovered_to: null };
        }
        a.updated_at = now;
        return HttpResponse.json({ alert: a });
      }),
      http.post("*/billing/portal", ({ request }) => {
        const profile = this.authed(request);
        if (profile instanceof Response) return profile;
        if (!this.billings.get(profile.workspace.id)?.subscription) return error(404, "no_subscription");
        return HttpResponse.json({ url: PORTAL_URL });
      }),
    ];
  }
}
