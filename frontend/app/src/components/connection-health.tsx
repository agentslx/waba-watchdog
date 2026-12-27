"use client";

import { Badge, type Tone } from "@waba/ui";
import { formatDateTime } from "@waba/i18n";
import { CircleAlert, CircleCheck, Clock, TriangleAlert } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type DataMode, HEALTH_ISSUE_CODES, type HealthState, type WabaHealth } from "@/lib/api";
import { useWorkspaceTimeZone } from "./plan-status";

const STATE_TONE: Record<HealthState, Tone> = {
  healthy: "success",
  awaiting_first_event: "info",
  stale: "warning",
  failing: "danger",
};

const STATE_ICON = {
  healthy: CircleCheck,
  awaiting_first_event: Clock,
  stale: TriangleAlert,
  failing: CircleAlert,
} as const;

const KNOWN_STATES = Object.keys(STATE_TONE) as HealthState[];
const knownState = (s: string): HealthState => KNOWN_STATES.find((k) => k === s) ?? "stale";
const knownIssue = (code: string) => HEALTH_ISSUE_CODES.find((c) => c === code);

/** Connection health of one WABA: state, last event (push Data Modes), last poll, last error. */
export function WabaHealthPanel({ health, dataMode }: { health: WabaHealth; dataMode: DataMode }) {
  const t = useTranslations("health");
  const locale = useLocale();
  const timeZone = useWorkspaceTimeZone();
  const at = (unixSeconds: number) => formatDateTime(locale, unixSeconds * 1000, timeZone);
  const state = knownState(health.state);
  const Icon = STATE_ICON[state];
  const issue = health.last_error ? knownIssue(health.last_error.code) : undefined;
  const push = dataMode !== "polling";

  return (
    <div className="mt-3 space-y-1 border-t border-border pt-3 text-sm">
      <p className="flex flex-wrap items-center gap-2">
        <span className="font-medium text-foreground">{t("title")}</span>
        <Badge tone={STATE_TONE[state]}>
          <Icon aria-hidden="true" className="me-1 inline size-3.5" />
          {t(`state.${state}`)}
        </Badge>
      </p>
      <ul className="space-y-0.5 text-muted-foreground">
        {push ? (
          <li>
            {health.last_event_at
              ? t("lastEvent", { at: at(health.last_event_at) })
              : t("lastEventNever")}
          </li>
        ) : null}
        <li>{health.last_poll_at ? t("lastPoll", { at: at(health.last_poll_at) }) : t("lastPollNever")}</li>
        {health.last_error ? (
          <li className={state === "failing" ? "text-danger" : undefined}>
            {t("lastError", {
              at: at(health.last_error.at),
              message: issue ? t(`issues.${issue}`) : t("issues.unknown"),
            })}
          </li>
        ) : null}
      </ul>
    </div>
  );
}
