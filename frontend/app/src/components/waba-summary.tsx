"use client";

import { Badge, type Tone } from "@waba/ui";
import { useTranslations } from "next-intl";
import type { ConnectedWaba, DataMode } from "@/lib/api";
import { WabaHealthPanel } from "./connection-health";

const QUALITY_TONE: Record<string, Tone> = { GREEN: "success", YELLOW: "warning", RED: "danger" };
const QUALITY_KEYS = ["GREEN", "YELLOW", "RED", "UNKNOWN"] as const;
type QualityKey = (typeof QUALITY_KEYS)[number];

const qualityKey = (rating: string | null): QualityKey =>
  QUALITY_KEYS.find((k) => k === rating) ?? "UNKNOWN";

/** One discovered WABA: name, id, Meta currency, Phone Numbers with Quality Rating, Template count, connection health. */
export function WabaSummary({ waba, dataMode = "polling" }: { waba: ConnectedWaba; dataMode?: DataMode }) {
  const t = useTranslations("connections");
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
            const key = qualityKey(p.quality_rating);
            return (
              <li key={p.id} className="flex flex-wrap items-center gap-2 text-sm">
                <bdi className="font-mono">{p.display_phone_number ?? p.id}</bdi>
                {p.verified_name ? (
                  <span className="text-muted-foreground">
                    <bdi>{p.verified_name}</bdi>
                  </span>
                ) : null}
                <Badge tone={QUALITY_TONE[key] ?? "neutral"}>{t(`quality.${key}`)}</Badge>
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
