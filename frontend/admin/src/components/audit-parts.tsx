// Rendering of audit entries (shared by the audit page and the Workspace drawer).
import { ArrowRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AuditEntry } from "@/lib/api";
import { Mono, useUtcDateTime } from "./format";

const ACTION_KEYS = {
  "flag.set": "flagSet",
  "flag.cleared": "flagCleared",
  "billing.override.set": "overrideSet",
  "billing.override.cleared": "overrideCleared",
  "billing.override.expired": "overrideExpired",
  "billing.discount.created": "discountCreated",
  "billing.discount.updated": "discountUpdated",
  "billing.discount.expired": "discountExpired",
  "billing.founding.set_up": "foundingSetUp",
  "spend.rate_card.uploaded": "rateCardUploaded",
  "lint_rule.set": "lintRuleSet",
  "lint_rule.delete": "lintRuleDeleted",
  "alerts.threshold.set": "thresholdSet",
  "alerts.threshold.cleared": "thresholdCleared",
  "alerts.playbook.saved": "playbookSaved",
} as const;

export function ActionName({ action }: { action: string }) {
  const { t } = useTranslation();
  const key = ACTION_KEYS[action as keyof typeof ACTION_KEYS];
  return key ? <>{t(`audit.actions.${key}`)}</> : <Mono>{action}</Mono>;
}

export function ActorName({ actor }: { actor: AuditEntry["actor"] }) {
  const { t } = useTranslation();
  if (actor.id === "system") return <span className="text-muted-foreground">{t("audit.system")}</span>;
  return <bdi>{actor.email || actor.id}</bdi>;
}

/** Before/after of an entry: `null` = none; `{value, expires_at}` for overrides; plain values for flags. */
export function AuditValue({ value }: { value: unknown }) {
  const { t } = useTranslation();
  const format = useUtcDateTime();
  if (value === null || value === undefined) return <span className="text-muted-foreground">{t("audit.none")}</span>;
  if (typeof value === "object" && "value" in value) {
    const v = value as { value: unknown; expires_at?: number | null };
    return (
      <span className="inline-flex flex-wrap items-center gap-1">
        <Mono>{JSON.stringify(v.value)}</Mono>
        {v.expires_at ? (
          <span className="text-xs text-muted-foreground">{t("plan.expires", { date: format(v.expires_at) })}</span>
        ) : null}
      </span>
    );
  }
  return <Mono>{JSON.stringify(value)}</Mono>;
}

export function AuditChange({ entry }: { entry: AuditEntry }) {
  return (
    <span className="inline-flex flex-wrap items-center gap-1.5">
      <AuditValue value={entry.before} />
      <ArrowRight aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground rtl:-scale-x-100" />
      <AuditValue value={entry.after} />
    </span>
  );
}
