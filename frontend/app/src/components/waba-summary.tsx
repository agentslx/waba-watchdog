"use client";

import { formatDate, formatDateTime } from "@waba/i18n";
import { Badge, type Tone } from "@waba/ui";
import { useLocale, useTranslations } from "next-intl";
import type { ConnectedWaba, DataMode } from "@/lib/api";
import { useFeature } from "@/lib/features";
import { WabaHealthPanel } from "./connection-health";
import { useWorkspaceZone } from "./template-monitor";

export const QUALITY_TONE: Record<string, Tone> = { GREEN: "success", YELLOW: "warning", RED: "danger" };
const QUALITY_KEYS = ["GREEN", "YELLOW", "RED", "UNKNOWN"] as const;
type QualityKey = (typeof QUALITY_KEYS)[number];

export const qualityKey = (rating: string | null): QualityKey =>
  QUALITY_KEYS.find((k) => k === rating) ?? "UNKNOWN";

/** A Quality Rating as a colored badge with its name (GREEN, YELLOW, RED, UNKNOWN). */
export function QualityBadge({ rating }: { rating: string | null }) {
  const t = useTranslations("connections");
  const key = qualityKey(rating);
  return <Badge tone={QUALITY_TONE[key] ?? "neutral"}>{t(`quality.${key}`)}</Badge>;
}

/**
 * One discovered WABA: name, id, Meta currency, Phone Numbers with Quality Rating (when it
 * was last checked and since when it holds; ticket 27), Template count, connection health.
 * Each Phone Number has the anchor `#phone-<id>` (quality Alert Playbook deep link).
 */
export function WabaSummary({ waba, dataMode = "polling" }: { waba: ConnectedWaba; dataMode?: DataMode }) {
  const t = useTranslations("connections");
  const locale = useLocale();
  const zone = useWorkspaceZone();
  const qualityOn = useFeature("quality_monitoring") !== false;
  return (
    <li className="rounded-md border border-border p-4">
      <p className="font-medium text-foreground">
        <bdi>{waba.name ?? waba.id}</bdi>
      </p>
      <p className="mt-0.5 flex flex-wrap gap-x-3 text-xs text-muted-foreground">
        <bdi>{t("wabaId", { id: waba.id })}</bdi>
        {waba.currency ? <span>{t("currency", { currency: waba.currency })}</span> : null}
      </p>
      <p className="mt-3 text-sm text-foreground">{t("phoneNumbers", { count: waba.phone_numbers.length })}</p>
      {waba.phone_numbers.length ? (
        <ul className="mt-1 space-y-1">
          {waba.phone_numbers.map((p) => {
            return (
              <li key={p.id} id={`phone-${p.id}`} className="flex flex-wrap items-center gap-2 text-sm">
                <bdi className="font-mono">{p.display_phone_number ?? p.id}</bdi>
                {p.verified_name ? (
                  <span className="text-muted-foreground">
                    <bdi>{p.verified_name}</bdi>
                  </span>
                ) : null}
                <QualityBadge rating={p.quality_rating} />
                {qualityOn && (p.quality_changed_at || p.quality_checked_at) ? (
                  <span className="w-full text-xs text-muted-foreground">
                    {p.quality_changed_at
                      ? t("qualitySince", { date: formatDate(locale, p.quality_changed_at * 1000, zone) })
                      : null}
                    {p.quality_changed_at && p.quality_checked_at ? " · " : null}
                    {p.quality_checked_at
                      ? t("qualityChecked", { date: formatDateTime(locale, p.quality_checked_at * 1000, zone) })
                      : null}
                  </span>
                ) : null}
              </li>
            );
          })}
        </ul>
      ) : null}
      <p className="mt-3 text-sm text-foreground">{t("templates", { count: waba.template_count })}</p>
      {waba.health ? <WabaHealthPanel health={waba.health} dataMode={dataMode} /> : null}
    </li>
  );
}
