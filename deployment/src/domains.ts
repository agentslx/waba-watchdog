// The domain list: one entry = one Lambda (a crate in backend/features/<name>).
// Add a domain by adding one entry here; build, IAM, Function URL, log group,
// SNS subscription, schedules and the smoke test follow from it.

import type * as pulumi from "@pulumi/pulumi";

/** Stack-level values a domain's env can use (from Pulumi config). */
export interface DomainContext {
  stack: string;
  /** `APP_ENV` of the Lambdas: `dev` or `prod`. */
  appEnv: string;
  /** `iss` of our access tokens (e.g. the public API origin). */
  authIssuer: string;
  /** `aud` of our access tokens. */
  authAudience: string;
  /** Refresh cookie SameSite: `Strict` (app and API on one site), `Lax`, `None`. */
  authCookieSameSite: string;
  /** Verified SES identity for login code emails. */
  sesFromAddress: string;
  /**
   * Google OAuth client id ("Continue with Google", ticket 44). Unset = email
   * code only. Needs secret `oidc_google_client_secret` and `apiUrl` (the
   * redirect URI is `<apiUrl>/auth/oidc/google/callback`).
   */
  googleClientId?: string;
  /** Comma separated app + admin origins (edge CORS, auth CSRF origin check). */
  corsAllowedOrigins: pulumi.Input<string>;
  /**
   * Public API base URL (the edge Worker: `https://api.<domain>` or
   * `https://<script>.<account>.workers.dev`), for Lambdas that call another
   * domain's public route. Unset until the edge exists.
   */
  apiUrl?: string;
  /** App origin (Pages URL or custom domain): Paddle checkout success URL. */
  appUrl?: pulumi.Input<string>;
  /**
   * Paddle (ticket 10, docs/runbooks/paddle-setup.md). `priceIds` =
   * `PADDLE_PRICE_IDS` (all ten `<plan>_<cycle>=pri_...`). API key and
   * webhook secret are SSM secrets.
   */
  paddle: { environment: PaddleEnvironment; priceIds: string };
  /**
   * AI Lint model (ticket 36, ADR-0007): any OpenAI-compatible Chat
   * Completions API. Unset = AI Lint unavailable (rule Lint still works).
   * The key is the SSM secret `llm_api_key`.
   */
  llm?: { baseUrl: string; model: string; jsonSchema: boolean };
  /**
   * The product's own Meta app (Tech Provider Data Mode, ticket 41,
   * docs/runbooks/meta-tech-provider.md): `META_APP_ID` of `ingest`. Unset =
   * Tech Provider unavailable. Needs the secrets `meta_app_secret` and
   * `meta_webhook_verify_token`.
   */
  metaAppId?: string;
  /**
   * The product Telegram bot (ticket 25, docs/runbooks/third-party-setup.md
   * item 19): `TELEGRAM_BOT_USERNAME` of `alerts`, without `@`. Unset =
   * Telegram Channels unavailable. Needs the secret `telegram_bot_token`.
   */
  telegramBotUsername?: string;
}

export type PaddleEnvironment = "sandbox" | "production";

/** Cheap default model (same as the backend's `DEFAULT_LLM_MODEL`). */
export const DEFAULT_LLM_MODEL = "gemini-2.5-flash-lite";

export const PADDLE_ENVIRONMENTS: readonly PaddleEnvironment[] = ["sandbox", "production"];

/** An EventBridge Scheduler schedule that invokes the domain's Lambda. */
export interface ScheduleSpec {
  /** Unique within the domain, `[a-z0-9-]`. */
  name: string;
  /** `rate(1 day)`, `cron(0 3 * * ? *)`, ... */
  expression: string;
  /** IANA zone for cron expressions (default UTC). */
  timezone?: string;
  /** JSON payload the Lambda receives. */
  input?: Record<string, unknown>;
}

/** One request the smoke test sends to the Function URL (signed SigV4). */
export interface SmokeCheck {
  method: "GET" | "POST";
  path: string;
  body?: unknown;
  /** Status the Lambda itself returns (proves cold start + routing work). */
  expectStatus: number;
}

/**
 * A path prefix the edge Worker (edge/) sends to this domain's Function URL,
 * path unchanged. Longest prefix wins; `/workspace` matches `/workspace` and
 * `/workspace/...`, a prefix ending in `/` matches everything below it.
 */
export interface EdgeRoute {
  prefix: string;
  /** Per-IP rate limit at the edge (auth-like public routes). */
  rateLimit?: boolean;
  /**
   * Operator-only path: behind a Cloudflare Access application (Pulumi,
   * src/pages.ts) and the edge verifies the Access JWT. The Lambda role
   * check (`AdminUser`) stays.
   */
  access?: boolean;
}

export type TableAccess = "read" | "readwrite";

/** Rows of the shared infra modules (`infra-flags`, `infra-health`, `infra-audit`). */
const FEATURE_FLAG = "feature_flag";
const HEALTH_COUNTER = "health_counter";
const AUDIT_ENTRY = "audit_entry";

/** Secret names known to `infra-secrets` (SSM `<SSM_PREFIX>/<name>`). */
export type SecretName = keyof typeof secrets;

export interface DomainSpec {
  /** Crate = binary = domain name. */
  name: string;
  memoryMb?: number;
  timeoutSeconds?: number;
  /**
   * DynamoDB entity tables (infra-db `Entity::TABLE` names) this Lambda
   * reaches, with the access it needs. Grants only items of these entities
   * (`dynamodb:LeadingKeys`, see `backend.ts`). None = no DynamoDB access.
   * Sets `DYNAMODB_TABLE`. `deploy-test` checks the list against the crate
   * and the infra modules it depends on.
   */
  tables?: Record<string, TableAccess>;
  /** Publishes to the event bus: sets `EVENT_BUS_TOPIC_ARN`, grants `sns:Publish`. */
  publishes?: boolean;
  /** Sends email via SES: grants `ses:SendEmail`, sets `SES_FROM_ADDRESS`. */
  sendsEmail?: boolean;
  /** Secrets read at cold start: sets `SSM_PREFIX`, grants `ssm:GetParameter` on these only. */
  secrets?: SecretName[];
  /** Event types (`event_type` attribute) delivered to this Lambda via SNS. */
  subscribes?: string[];
  schedules?: ScheduleSpec[];
  /** Extra env vars (besides the ones derived above). */
  env?: (ctx: DomainContext) => Record<string, pulumi.Input<string>>;
  /** Public paths behind the edge Worker. None = not reachable from the internet. */
  routes?: EdgeRoute[];
  smoke: SmokeCheck;
}

/**
 * SSM SecureString parameters (standard tier, AWS-managed key). The value
 * comes from the Pulumi config secret `config`; optional ones get a
 * placeholder until set.
 */
export const secrets = {
  cipher_master_keys: {
    config: "cipherMasterKeys",
    required: true,
    description: "infra-cipher keyring, \"<version>:<base64 32 bytes>,...\"",
  },
  // Required: phone numbers are guessable, so a known key would make every
  // Recipient Hash reversible.
  phone_hash_key: {
    config: "phoneHashKey",
    required: true,
    description: "Recipient Hash HMAC key, \"<version>:<base64 32 bytes>\" (ingest only)",
  },
  // Required: a placeholder value would be a known signing key.
  checkout_binding_key: {
    config: "checkoutBindingKey",
    required: true,
    description: "HMAC key(s) binding a Paddle checkout to its Workspace, \"<key>[,<older>]\" (billing only)",
  },
  auth_signing_key: {
    config: "authSigningKey",
    required: true,
    description: "access token signing key, \"<kid>:<base64 PKCS#8 Ed25519>\" (auth only)",
  },
  auth_verification_keys: {
    config: "authVerificationKeys",
    required: true,
    description: "access token public keys, \"<kid>:<base64 32 bytes>,...\"",
  },
  auth_code_key: {
    config: "authCodeKey",
    required: true,
    description: "HMAC key for login codes, base64 of 32 random bytes (auth only)",
  },
  paddle_api_key: {
    config: "paddleApiKey",
    required: true,
    description: "Paddle API key, pdl_sdbx_apikey_... / pdl_live_apikey_... (billing only)",
  },
  // Required: a placeholder would let anyone sign a webhook.
  paddle_webhook_secret: {
    config: "paddleWebhookSecret",
    required: true,
    description: "Paddle notification destination secret, pdl_ntfset_... (billing only)",
  },
  // Optional: only read when `llmBaseUrl` is set (index.ts checks both).
  llm_api_key: {
    config: "llmApiKey",
    required: false,
    description: "API key of the OpenAI-compatible LLM provider (templates only, AI Lint)",
  },
  // Optional: only read when `metaAppId` is set (index.ts checks all three).
  meta_app_secret: {
    config: "metaAppSecret",
    required: false,
    description: "App Secret of the product's Meta app (ingest only, Tech Provider: code exchange, webhook signatures)",
  },
  meta_webhook_verify_token: {
    config: "metaWebhookVerifyToken",
    required: false,
    description: "Verify token of the product Meta app's webhook (ingest only, Tech Provider)",
  },
  // Optional: only read when `telegramBotUsername` is set (index.ts checks both).
  telegram_bot_token: {
    config: "telegramBotToken",
    required: false,
    description: "Token of the product Telegram bot from @BotFather (alerts only, Telegram Channels)",
  },
  // Optional: only read when `googleClientId` is set (index.ts checks both).
  oidc_google_client_secret: {
    config: "oidcGoogleClientSecret",
    required: false,
    description: "Google OAuth client secret (auth only, Continue with Google)",
  },
} as const satisfies Record<string, { config: string; required: boolean; description: string }>;

/**
 * Auth env of user-facing domains (`infra_auth::from_env`). Each such domain
 * also needs the `auth_verification_keys` secret.
 */
const authEnv = (ctx: DomainContext) => ({
  AUTH_MODE: "jwt",
  AUTH_ISSUER: ctx.authIssuer,
  AUTH_AUDIENCE: ctx.authAudience,
  // No CORS env: only the edge Worker sets CORS headers.
});

export const domains: DomainSpec[] = [
  {
    // Data acquisition (ADR-0005): Meta webhooks, and Meta App Connections
    // in Polling mode (ticket 20: token check, WABA discovery over the
    // Graph API, user auth on `/connections`). Discovery pages through
    // Templates and may wait out short Meta throttling. Template polling
    // (ticket 22) loops over every connected WABA in one scheduled run, so
    // the limit leaves room for many WABAs: 300 s.
    name: "ingest",
    timeoutSeconds: 300,
    // Observations, `workspace.currency_suggested`, `regional_band.countries`.
    publishes: true,
    // `meta_*`: Tech Provider (ticket 41), read only when `metaAppId` is set.
    secrets: [
      "cipher_master_keys",
      "phone_hash_key",
      "auth_verification_keys",
      "meta_app_secret",
      "meta_webhook_verify_token",
    ],
    tables: {
      meta_app_connection: "readwrite",
      waba_claim: "readwrite",
      connected_waba: "readwrite",
      waba_phone_number: "readwrite",
      webhook_dedupe: "readwrite",
      webhook_payload: "readwrite",
      observation_dedupe: "readwrite",
      // Connection health per WABA (ticket 21: last event, poll, error).
      connection_health: "readwrite",
      // Coverage Watermark per (WABA, data kind) (ticket 24: routine polls skip covered WABAs).
      coverage_watermark: "readwrite",
      // Webhook health counters (`infra-health`), read by admin.
      [HEALTH_COUNTER]: "readwrite",
      // The caller's Workspace (`workspace::directory` read model).
      user_profile: "read",
      workspace: "read",
      member: "read",
      // Feature flags `waba_connections` / `webhook_mode` / `tech_provider` gate `/connections`.
      [FEATURE_FLAG]: "read",
    },
    // Template polling (ticket 22, spec): daily, plus every 6 h in the last
    // 5 days of the month. EventBridge cannot say "last 5 days": the
    // month-end schedule fires on days 24-31 and the Lambda skips the days
    // outside the window (`poll_templates::in_month_end_window`).
    // Quality Rating (ticket 27, spec: hourly): one hourly schedule; the
    // 04:00 UTC run is the daily Safety Poll (`poll_quality::quality_run`).
    schedules: [
      { name: "poll-templates", expression: "cron(0 3 * * ? *)" },
      { name: "poll-templates-month-end", expression: "cron(0 0/6 24-31 * ? *)" },
      { name: "poll-quality", expression: "cron(0 * * * ? *)" },
    ],
    // Its own `phone_number_quality_update` Observations: Meta's payload has
    // no rating, so ingest re-reads that WABA's Phone Numbers at once.
    subscribes: ["observation.phone_quality_update"],
    env: (ctx) => ({
      ...authEnv(ctx),
      // Tech Provider (Embedded Signup); its webhooks: `/webhooks/meta/tech-provider`.
      ...(ctx.metaAppId ? { META_APP_ID: ctx.metaAppId } : {}),
    }),
    routes: [{ prefix: "/webhooks/meta/" }, { prefix: "/connections" }],
    // Unknown connection: 404 from the Lambda (cold start read SSM keys).
    smoke: { method: "GET", path: "/webhooks/meta/smoke-test-unknown", expectStatus: 404 },
  },
  {
    name: "workspace",
    // `workspace.created` (billing starts the trial).
    publishes: true,
    // Default Workspace Currency from the first WABA (ingest, ticket 20).
    subscribes: ["workspace.currency_suggested"],
    secrets: ["auth_verification_keys"],
    // Feature flags: reads the app's effective flags (`GET /workspace/features`).
    tables: {
      user_profile: "readwrite",
      workspace: "readwrite",
      member: "readwrite",
      [FEATURE_FLAG]: "read",
    },
    env: authEnv,
    routes: [{ prefix: "/workspace" }],
    // No token: 401 from the Lambda (cold start read the verification keys).
    smoke: { method: "GET", path: "/workspace", expectStatus: 401 },
  },
  {
    // Plans, trial, Entitlements (ticket 09), Paddle payments (ticket 10),
    // admin Plan/Entitlement overrides (ticket 12).
    name: "billing",
    // `entitlements.changed`.
    publishes: true,
    secrets: ["checkout_binding_key", "auth_verification_keys", "paddle_api_key", "paddle_webhook_secret"],
    // `lint.ai_usage`: AI Lints counted by `templates` (usage view).
    // `regional_band.countries`: monitored Phone Number countries from
    // `ingest` (Regional Band, ticket 34).
    subscribes: ["workspace.created", "lint.ai_usage", "regional_band.countries"],
    tables: {
      billing_webhook_event: "readwrite",
      billing_plan: "readwrite",
      billing_usage_gauges: "readwrite",
      billing_usage_month: "readwrite",
      billing_discount: "readwrite",
      billing_founding_offer: "readwrite",
      billing_founding_member: "readwrite",
      billing_band_countries: "readwrite",
      [AUDIT_ENTRY]: "readwrite",
      [HEALTH_COUNTER]: "readwrite",
    },
    schedules: [
      { name: "end-expired-trials", expression: "rate(1 hour)" },
      { name: "end-expired-overrides", expression: "rate(1 hour)" },
    ],
    env: (ctx) => ({
      ...authEnv(ctx),
      // `GET /billing` resolves the caller's Workspace via the public
      // `GET /workspace` (through the edge, so it is signed for the URL).
      ...(ctx.apiUrl ? { WORKSPACE_API_URL: ctx.apiUrl } : {}),
      ...(ctx.appUrl ? { APP_URL: ctx.appUrl } : {}),
      // The in-memory fake is refused with APP_ENV=prod; deployed stacks use Paddle.
      PAYMENTS_PROVIDER: "paddle",
      PADDLE_ENV: ctx.paddle.environment,
      PADDLE_PRICE_IDS: ctx.paddle.priceIds,
    }),
    routes: [
      { prefix: "/billing" },
      // Checkout checks typed Discount Codes with Paddle: rate limited per IP
      // so codes cannot be guessed (ticket 11).
      { prefix: "/billing/checkout", rateLimit: true },
      // Admin overrides, Discount Codes, founding-member offer (`AdminUser`, our access token with role admin).
      { prefix: "/billing/admin/", access: true },
      // Paddle notifications: no token, the `Paddle-Signature` HMAC over the
      // raw body is the auth (the edge forwards body and headers unchanged).
      { prefix: "/billing/webhooks/paddle" },
    ],
    // No token: 401 from the Lambda (cold start read the Paddle secrets).
    smoke: { method: "GET", path: "/billing", expectStatus: 401 },
  },
  {
    // Operator portal API (ticket 08): reads `workspace` tables; writes
    // feature flags and the audit log (ticket 12). Keeps a local Plan copy
    // per Workspace from billing's `entitlements.changed` (Workspace list).
    name: "admin",
    secrets: ["auth_verification_keys"],
    subscribes: ["entitlements.changed"],
    // Workspace read model (`workspace::directory`), flags, audit log, health,
    // own Plan copy.
    tables: {
      user_profile: "read",
      workspace: "read",
      member: "read",
      [FEATURE_FLAG]: "readwrite",
      [AUDIT_ENTRY]: "readwrite",
      [HEALTH_COUNTER]: "read",
      admin_workspace_plan: "readwrite",
    },
    env: authEnv,
    routes: [{ prefix: "/admin", access: true }],
    smoke: { method: "GET", path: "/admin/me", expectStatus: 401 },
  },
  {
    // Product-only (ADR-0008): Rate Card versions and the pricing engine
    // (ticket 28), Estimated Spend (ticket 29), daily ECB FX rates and
    // read-time Workspace Currency conversion (ticket 30), Frequency-Cap
    // Failure counts (ticket 33: publishes `frequency_cap.counted`). Seeds the
    // repo Rate Card CSVs at cold start; operators upload new versions (audited).
    name: "spend",
    // `budget.threshold_reached` (ticket 32) and `frequency_cap.counted`
    // (ticket 33) -> alerts.
    publishes: true,
    // `cipher_master_keys` opens the stored Meta tokens for `pricing_analytics`
    // polling (ticket 31).
    secrets: ["auth_verification_keys", "cipher_master_keys"],
    // Message statuses (ticket 29) -> per-message billing + Estimated Spend counters.
    subscribes: ["observation.message_status"],
    tables: {
      rate_card_version: "readwrite",
      message_billing: "readwrite",
      service_month: "readwrite",
      spend_day: "readwrite",
      // Frequency-Cap Failure counts per WABA and 15-minute window (ticket 33).
      frequency_cap_failure: "readwrite",
      frequency_cap_window_count: "readwrite",
      fx_rate: "readwrite",
      // `pricing_analytics` polling and daily reconcile (ticket 31): connected
      // WABAs and tokens (read), Coverage Watermark, Meta-Reported Spend.
      meta_app_connection: "read",
      connected_waba: "read",
      coverage_watermark: "readwrite",
      meta_reported_spend: "readwrite",
      // BSP invoice submissions (ticket 39).
      bsp_invoice: "readwrite",
      // Daily Budgets and once-per-day threshold markers (ticket 32).
      budget: "readwrite",
      budget_fired: "readwrite",
      // Budget percentage thresholds (Alert Thresholds, ticket 40): read-only.
      alert_threshold_default: "read",
      alert_threshold_override: "read",
      // Feature flag `budgets`.
      [FEATURE_FLAG]: "read",
      // The caller's Workspace and its timezone/currency (`workspace::directory`).
      workspace: "read",
      user_profile: "read",
      member: "read",
      [AUDIT_ENTRY]: "readwrite",
    },
    // Daily FX (ticket 30): one global fetch for all Workspaces (ECB publishes
    // around 16:00 CET). `pricing_analytics` (ticket 31): every 30 min for
    // Polling-only WABAs; push-mode WABAs reconcile completed UTC days once a
    // day in the same run.
    schedules: [
      { name: "update-fx", expression: "cron(0 16 * * ? *)" },
      { name: "poll-pricing-analytics", expression: "rate(30 minutes)" },
    ],
    env: authEnv,
    routes: [{ prefix: "/spend" }, { prefix: "/spend/admin/", access: true }],
    // No token: 401 from the Lambda (cold start read the verification keys).
    smoke: { method: "GET", path: "/spend/admin/rate-cards", expectStatus: 401 },
  },
  {
    // Lint (ticket 35): rule-based review of Template drafts, rules per
    // language (seeded defaults, edited in admin), monthly Lint Entitlement
    // from a local copy of billing's `entitlements.changed`. Template state,
    // history and Reclassification detection (ticket 22) from ingest's
    // `observation.template_state`; publishes `reclassification.detected`.
    // Appeal Pack (ticket 37): assembled from that history; the AI appeal
    // text is its own job (`appeal_pack.draft_requested`, same model).
    name: "templates",
    // AI Lint (ticket 36): the review job runs on this Lambda (it publishes
    // and consumes `lint.review_requested`) and calls the model for up to
    // `LLM_TIMEOUT_SECS` (40 s default, at most 50).
    timeoutSeconds: 60,
    // `lint.review_requested` + `appeal_pack.draft_requested` (own jobs),
    // `lint.ai_usage` (to billing),
    // `reclassification.detected` (to alerts).
    publishes: true,
    secrets: ["auth_verification_keys", "cipher_master_keys", "llm_api_key"],
    subscribes: [
      "entitlements.changed",
      "lint.review_requested",
      "appeal_pack.draft_requested",
      "observation.template_state",
      // Category webhooks (ticket 24): same detection as polls.
      "observation.template_category_update",
      // Delivered message statuses with a Template id: webhook volume for
      // cost impact without the template analytics opt-in (ticket 38).
      "observation.message_status",
    ],
    tables: {
      // The caller's Workspace (`workspace::directory`, Members by user).
      user_profile: "read",
      workspace: "read",
      member: "read",
      // Feature flags `lint_rules` / `ai_lint`.
      [FEATURE_FLAG]: "read",
      lint_rule: "readwrite",
      lint_rule_seed: "readwrite",
      lint_usage: "readwrite",
      ai_lint_usage: "readwrite",
      lint_review: "readwrite",
      templates_entitlements: "readwrite",
      // Template monitoring (ticket 22).
      template_state: "readwrite",
      template_revision: "readwrite",
      template_observation: "readwrite",
      // Appeal Pack AI appeal texts (ticket 37).
      appeal_draft: "readwrite",
      // Per-template analytics (ticket 38): opt-in consent, daily volume,
      // webhook volume, poll watermark; reads ingest's connected WABAs and
      // tokens, and spend's Rate Card/FX for cost impact.
      template_analytics_consent: "readwrite",
      template_analytics_daily: "readwrite",
      template_webhook_volume_daily: "readwrite",
      template_webhook_volume_seen: "readwrite",
      coverage_watermark: "readwrite",
      meta_app_connection: "read",
      connected_waba: "read",
      rate_card_version: "read",
      fx_rate: "read",
      // Lint rule and consent edits are audited.
      [AUDIT_ENTRY]: "readwrite",
    },
    // Template analytics poll (ticket 38): daily, consented WABAs only.
    schedules: [{ name: "poll-template-analytics", expression: "cron(0 2 * * ? *)" }],
    env: (ctx) => ({
      ...authEnv(ctx),
      ...(ctx.llm
        ? {
            LLM_BASE_URL: ctx.llm.baseUrl,
            LLM_MODEL: ctx.llm.model,
            LLM_JSON_SCHEMA: String(ctx.llm.jsonSchema),
          }
        : {}),
    }),
    routes: [
      { prefix: "/templates" },
      // Lint rule editor (`AdminUser`).
      { prefix: "/templates/admin/", access: true },
    ],
    smoke: { method: "GET", path: "/templates/lint", expectStatus: 401 },
  },
  {
    // Alerts (ticket 23): Alert-worthy signals in (`reclassification.detected`
    // from templates), Alerts + Playbooks, outbox delivery by email (SES) to
    // the Workspace owner, retried by `deliver-alerts`. Ticket 25: Channels
    // (Slack, Discord, Telegram, email recipients), routing per Alert type,
    // per-Channel language. Consumes only: no `publishes`.
    name: "alerts",
    // Cipher keys seal Slack / Discord webhook URLs (ticket 25); the bot
    // token is read only when `telegramBotUsername` is set.
    secrets: ["auth_verification_keys", "cipher_master_keys", "telegram_bot_token"],
    sendsEmail: true,
    // + `phone_quality.changed` from ingest (ticket 27: quality downgrade
    // Alerts, auto-resolved on recovery) + `budget.threshold_reached` from
    // spend (ticket 32: daily Budget 80%/100% Alerts) and
    // `frequency_cap.counted` from spend (ticket 33: Frequency-Cap Failure
    // spike Alerts).
    subscribes: [
      "reclassification.detected",
      "phone_quality.changed",
      "budget.threshold_reached",
      "frequency_cap.counted",
    ],
    schedules: [{ name: "deliver-alerts", expression: "rate(5 minutes)" }],
    tables: {
      // Owner (recipient, language), time zone, the caller's Workspace
      // (`workspace::directory`).
      user_profile: "read",
      workspace: "read",
      member: "read",
      // Feature flag `alerts`.
      [FEATURE_FLAG]: "read",
      // Failed deliveries (`delivery_failed`, admin health).
      [HEALTH_COUNTER]: "readwrite",
      alert: "readwrite",
      alert_signal: "readwrite",
      alert_active: "readwrite",
      alert_delivery: "readwrite",
      // Channels (ticket 25): settings, 'send test' cooldown, Telegram
      // link codes and the bot's update offset.
      alert_channel: "readwrite",
      alert_channel_test: "readwrite",
      alert_telegram_link: "readwrite",
      alert_telegram_offset: "readwrite",
      // Alert Thresholds (admin defaults, Workspace overrides) and operator
      // Playbook texts (ticket 40); operator changes are audited.
      alert_threshold_default: "readwrite",
      alert_threshold_override: "readwrite",
      alert_playbook_version: "readwrite",
      // Frequency-Cap spike cooldown per WABA (ticket 33).
      alert_frequency_cap_cooldown: "readwrite",
      [AUDIT_ENTRY]: "readwrite",
    },
    env: (ctx) => ({
      ...authEnv(ctx),
      // Deep links in Alert messages.
      ...(ctx.appUrl ? { APP_URL: ctx.appUrl } : {}),
      ...(ctx.telegramBotUsername ? { TELEGRAM_BOT_USERNAME: ctx.telegramBotUsername } : {}),
    }),
    routes: [
      { prefix: "/alerts" },
      // Alert Threshold defaults + Playbook editor (`AdminUser`).
      { prefix: "/alerts/admin/", access: true },
    ],
    smoke: { method: "GET", path: "/alerts", expectStatus: 401 },
  },
  {
    // Own auth (ADR-0009): email code login, Google (OIDC), TOTP two-step
    // verification (ticket 46), access tokens, refresh cookies. Verification
    // keys check our own tokens on the TOTP settings routes; the cipher keys
    // seal TOTP secrets.
    name: "auth",
    secrets: [
      "auth_signing_key",
      "auth_code_key",
      "auth_verification_keys",
      "cipher_master_keys",
      "oidc_google_client_secret",
    ],
    sendsEmail: true,
    tables: {
      auth_user: "readwrite",
      login_identity: "readwrite",
      login_code: "readwrite",
      session_family: "readwrite",
      refresh_token: "readwrite",
      oidc_pending_login: "readwrite",
      auth_rate_counter: "readwrite",
      auth_totp: "readwrite",
      mfa_challenge: "readwrite",
    },
    env: (ctx) => ({
      AUTH_ISSUER: ctx.authIssuer,
      AUTH_AUDIENCE: ctx.authAudience,
      AUTH_ALLOWED_ORIGINS: ctx.corsAllowedOrigins,
      AUTH_COOKIE_SAME_SITE: ctx.authCookieSameSite,
      ...(ctx.apiUrl ? { AUTH_PUBLIC_URL: ctx.apiUrl } : {}),
      ...(ctx.googleClientId
        ? { AUTH_OIDC_PROVIDERS: "google", AUTH_OIDC_GOOGLE_CLIENT_ID: ctx.googleClientId }
        : {}),
    }),
    // Also the browser navigations GET /auth/oidc/{provider}/{start,callback} (302 + cookies).
    routes: [{ prefix: "/auth/", rateLimit: true }],
    // No CSRF header: the Lambda answers 403 csrf_rejected (cold start read SSM keys).
    smoke: { method: "POST", path: "/auth/refresh", expectStatus: 403 },
  },
];

/** Path prefixes of the routes behind Cloudflare Access (admin API). */
export function accessPrefixes(list: DomainSpec[]): string[] {
  return list.flatMap((d) => (d.routes ?? []).filter((r) => r.access).map((r) => r.prefix));
}
