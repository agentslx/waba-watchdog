// Action Webhook guide (ticket 26): `/alerts/channels/action-webhook`, linked from the
// Channel form and every Action Webhook card. For customers wiring the webhook into their
// own automation: advisory notice, request headers, payload schema v1 (fields and
// `suggested_action` values; per-type examples for Reclassification, Quality Rating and
// Frequency-Cap), signature verification (steps + Node.js example), n8n and
// Make recipes. Texts from `actionWebhookGuide`; header names, field names and code are
// not translated (they are the wire contract, defined in the backend
// `domain/entities/action_webhook.rs`).
import { Callout, Card } from "@waba/ui";
import { ArrowLeft, CircleAlert } from "lucide-react";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { Link } from "@/i18n/navigation";

const CHANNELS_PATH = "/alerts/channels";

const linkClass = "inline-flex items-center gap-1 text-sm font-medium text-primary underline-offset-2 hover:underline";

export const HEADERS = ["X-Watchdog-Timestamp", "X-Watchdog-Signature", "X-Watchdog-Event", "X-Watchdog-Delivery"] as const;
const HEADER_KEYS = { "X-Watchdog-Timestamp": "timestamp", "X-Watchdog-Signature": "signature", "X-Watchdog-Event": "event", "X-Watchdog-Delivery": "delivery" } as const;

const FIELDS = [
  ["schema_version", "schemaVersion"],
  ["event", "event"],
  ["id", "id"],
  ["sent_at", "sentAt"],
  ["advisory", "advisory"],
  ["notice", "notice"],
  ["locale", "locale"],
  ["workspace_id", "workspaceId"],
  ["suggested_action", "suggestedAction"],
  ["scope", "scope"],
  ["alert", "alert"],
  ["facts", "facts"],
  ["playbook", "playbook"],
] as const;

const ACTIONS = ["pause", "review", "none"] as const;

export const EXAMPLE_PAYLOAD = `{
  "schema_version": 1,
  "event": "alert.opened",
  "id": "1800007200a1b2c3d4e5f6a7b8",
  "sent_at": "2027-01-15T10:00:05Z",
  "advisory": true,
  "notice": "Advisory only: WABA Watchdog never acts on your systems. suggested_action is a suggestion; your automation decides what to do.",
  "locale": "en",
  "workspace_id": "ws_123",
  "suggested_action": { "action": "pause", "target": "template", "reason": "reclassified_to_marketing" },
  "scope": {
    "waba_id": "102290129340398",
    "template_id": "1234567890",
    "template_name": "order_update",
    "template_language": "en_US",
    "phone_number_id": null,
    "display_phone_number": null
  },
  "alert": {
    "id": "1800007200a1b2c3d4e5f6a7b8",
    "type": "reclassification_applied",
    "severity": "critical",
    "state": "open",
    "created_at": "2027-01-15T10:00:00Z",
    "title": "…",
    "summary": "…",
    "url": "https://app.example/en/alerts/view/?id=1800007200a1b2c3d4e5f6a7b8"
  },
  "facts": {
    "from_category": "UTILITY",
    "to_category": "MARKETING",
    "applies_at": null,
    "detected_at": "2027-01-15T10:00:00Z",
    "appeal_until": "2027-03-16T10:00:00Z",
    "cost_impact": {
      "period_days": 30, "volume": 1000, "volume_source": "analytics", "currency": "USD",
      "gap_min_micros": 21600, "gap_max_micros": 21600, "min_micros": 21600000, "max_micros": 21600000,
      "converted": false, "rate_date": null
    }
  },
  "playbook": { "what": "…", "why": "…", "steps": [{ "text": "…", "url": "https://app.example/…" }] }
}`;

export const EXAMPLE_QUALITY = `{
  "suggested_action": { "action": "review", "target": "phone_number", "reason": "quality_dropped_to_red" },
  "scope": {
    "waba_id": "102290129340398",
    "template_id": null,
    "template_name": null,
    "template_language": null,
    "phone_number_id": "106540352242922",
    "display_phone_number": "+1 555-0100"
  },
  "alert": { "type": "quality_downgrade", "severity": "critical", "…": "…" },
  "facts": {
    "from_quality": "YELLOW",
    "to_quality": "RED",
    "detected_at": "2027-01-15T10:00:00Z",
    "first_seen": false
  }
}`;

export const EXAMPLE_FREQUENCY_CAP = `{
  "suggested_action": { "action": "pause", "target": "waba", "reason": "frequency_cap_spike" },
  "scope": {
    "waba_id": "102290129340398",
    "template_id": null,
    "template_name": null,
    "template_language": null,
    "phone_number_id": null,
    "display_phone_number": null
  },
  "alert": { "type": "frequency_cap", "severity": "warning", "…": "…" },
  "facts": {
    "count": 20,
    "window_start": "2027-01-15T10:00:00Z",
    "window_minutes": 15,
    "detected_at": "2027-01-15T10:14:59Z"
  }
}`;

export const NODE_EXAMPLE = `import crypto from "node:crypto";

// rawBody: the request body exactly as received (a string, before JSON.parse).
export function verifyWatchdog(rawBody, headers, secret) {
  const timestamp = headers["x-watchdog-timestamp"];
  const signature = headers["x-watchdog-signature"] ?? "";
  if (!/^\\d+$/.test(timestamp ?? "")) return false;
  if (Math.abs(Date.now() / 1000 - Number(timestamp)) > 300) return false; // replay window
  const expected = "v1=" + crypto.createHmac("sha256", secret).update(\`\${timestamp}.\${rawBody}\`).digest("hex");
  const a = Buffer.from(expected);
  const b = Buffer.from(signature);
  return a.length === b.length && crypto.timingSafeEqual(a, b);
}`;

// Our body is compact JSON in a fixed key order, so JSON.stringify of the parsed body gives the
// exact bytes we signed.
export const N8N_EXPRESSION = `{{ $json.headers["x-watchdog-timestamp"] }}.{{ JSON.stringify($json.body) }}`;
export const N8N_CONDITION = `{{ "v1=" + $json.hmac === $json.headers["x-watchdog-signature"]
   && Math.abs($now.toSeconds() - Number($json.headers["x-watchdog-timestamp"])) <= 300 }}`;
export const MAKE_VARIABLES = `timestamp = {{get(map(1.__IMTHEADERS__; value; name; x-watchdog-timestamp); 1)}}
signature = {{get(map(1.__IMTHEADERS__; value; name; x-watchdog-signature); 1)}}
signed    = {{timestamp}}.{{1.value}}`;
export const MAKE_CONDITION = `v1={{sha256(signed; hex; whsec_…)}}   Equal to   {{signature}}`;

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <Card className="space-y-3">
      <h2 id={id} className="text-base font-semibold text-foreground">
        {title}
      </h2>
      {children}
    </Card>
  );
}

function Code({ code, label }: { code: string; label: string }) {
  return (
    <pre aria-label={label} dir="ltr" className="overflow-x-auto rounded-md border border-border bg-muted p-3 text-xs text-foreground">
      <code>{code}</code>
    </pre>
  );
}

function Steps({ items }: { items: string[] }) {
  return (
    <ol className="list-decimal space-y-1 ps-5 text-sm text-foreground">
      {items.map((s) => (
        <li key={s}>{s}</li>
      ))}
    </ol>
  );
}

export function ActionWebhookGuide() {
  const t = useTranslations("actionWebhookGuide");
  const steps = (key: "how" | "verify" | "n8n" | "make", n: number) =>
    Array.from({ length: n }, (_, i) => t(`${key}.step${i + 1}` as Parameters<typeof t>[0]));

  return (
    <div className="space-y-4">
      <Link href={CHANNELS_PATH} className={linkClass}>
        <ArrowLeft aria-hidden="true" className="size-4 rtl:-scale-x-100" />
        {t("back")}
      </Link>
      <Callout tone="info" icon={<CircleAlert className="size-5" />} title={t("advisoryTitle")}>
        {t("advisoryBody")}
      </Callout>

      <Section id="how" title={t("how.title")}>
        <Steps items={steps("how", 5)} />
      </Section>

      <Section id="request" title={t("request.title")}>
        <p className="text-sm text-foreground">{t("request.intro")}</p>
        <dl className="space-y-2 text-sm">
          {HEADERS.map((h) => (
            <div key={h}>
              <dt className="font-mono text-xs font-medium text-foreground" dir="ltr">
                {h}
              </dt>
              <dd className="text-muted-foreground">{t(`request.headers.${HEADER_KEYS[h]}`)}</dd>
            </div>
          ))}
        </dl>
        <p className="text-sm text-foreground">{t("request.answer")}</p>
      </Section>

      <Section id="payload" title={t("payload.title")}>
        <p className="text-sm text-foreground">{t("payload.intro")}</p>
        <dl className="space-y-2 text-sm">
          {FIELDS.map(([field, key]) => (
            <div key={field}>
              <dt className="font-mono text-xs font-medium text-foreground" dir="ltr">
                {field}
              </dt>
              <dd className="text-muted-foreground">{t(`payload.fields.${key}`)}</dd>
            </div>
          ))}
        </dl>
        <h3 className="text-sm font-semibold text-foreground">{t("payload.actionsTitle")}</h3>
        <dl className="space-y-2 text-sm">
          {ACTIONS.map((a) => (
            <div key={a}>
              <dt className="font-mono text-xs font-medium text-foreground" dir="ltr">
                {a}
              </dt>
              <dd className="text-muted-foreground">{t(`payload.actions.${a}`)}</dd>
            </div>
          ))}
        </dl>
        <p className="text-sm text-muted-foreground">{t("payload.versioning")}</p>
        <Code code={EXAMPLE_PAYLOAD} label={t("payload.example")} />
        <p className="text-sm text-foreground">{t("payload.exampleQuality")}</p>
        <Code code={EXAMPLE_QUALITY} label={t("payload.exampleQuality")} />
        <p className="text-sm text-foreground">{t("payload.exampleFrequencyCap")}</p>
        <Code code={EXAMPLE_FREQUENCY_CAP} label={t("payload.exampleFrequencyCap")} />
      </Section>

      <Section id="verify" title={t("verify.title")}>
        <Steps items={steps("verify", 5)} />
        <Code code={NODE_EXAMPLE} label={t("verify.example")} />
      </Section>

      <Section id="n8n" title={t("n8n.title")}>
        <Steps items={steps("n8n", 6)} />
        <p className="text-sm text-foreground">{t("n8n.expression")}</p>
        <Code code={N8N_EXPRESSION} label={t("n8n.expression")} />
        <p className="text-sm text-foreground">{t("n8n.condition")}</p>
        <Code code={N8N_CONDITION} label={t("n8n.condition")} />
      </Section>

      <Section id="make" title={t("make.title")}>
        <Steps items={steps("make", 6)} />
        <p className="text-sm text-foreground">{t("make.variables")}</p>
        <Code code={MAKE_VARIABLES} label={t("make.variables")} />
        <p className="text-sm text-foreground">{t("make.condition")}</p>
        <Code code={MAKE_CONDITION} label={t("make.condition")} />
      </Section>
    </div>
  );
}
