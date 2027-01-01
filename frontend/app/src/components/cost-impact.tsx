"use client";

// Per-template analytics display (ticket 38): recent Template volume and the
// cost impact of a Reclassification (volume × Rate Card price gap). Everything
// shown comes from the backend decoded response; money is formatted through
// @waba/i18n and never re-computed here.
import { formatCurrency, formatNumber } from "@waba/i18n";
import { useLocale, useTranslations } from "next-intl";
import type { CostImpact, TemplateVolume } from "@/lib/templates-api";

const microsToAmount = (micros: number): number => micros / 1_000_000;

function money(locale: string, micros: number, currency: string): string {
  return formatCurrency(locale, microsToAmount(micros), currency, {
    minimumFractionDigits: 2,
    maximumFractionDigits: 4,
  });
}

/** One line with the recent delivered volume, or the honest unknown state. */
export function TemplateVolumeLine({ volume }: { volume: TemplateVolume | null | undefined }) {
  const t = useTranslations("templateAnalytics");
  const locale = useLocale();
  if (!volume) return <p className="text-sm text-muted-foreground">{t("volumeUnknown")}</p>;
  const source =
    volume.source === "analytics" ? t("volumeSourceAnalytics") : t("volumeSourceWebhook");
  return (
    <p className="text-sm text-foreground">
      {t("volumeValue", {
        volume: formatNumber(locale, volume.volume),
        days: volume.period_days,
        source,
      })}
    </p>
  );
}

/**
 * Cost impact of a Reclassification. When the impact is unknown, the copy says
 * which fact was missing: `unknownReason` (the Alert payload's recorded
 * reason) wins; the Template detail instead passes `volume`, which is null
 * exactly when the volume was the missing fact. Never guessed.
 */
export function CostImpactView({
  impact,
  volume,
  unknownReason,
}: {
  impact: CostImpact | null | undefined;
  volume?: TemplateVolume | null;
  unknownReason?: "volume" | "gap" | null;
}) {
  const t = useTranslations("templateAnalytics");
  const locale = useLocale();
  if (!impact) {
    const gapWasMissing = unknownReason ? unknownReason === "gap" : Boolean(volume);
    return (
      <p className="text-sm text-muted-foreground">
        {gapWasMissing ? t("costUnknownGap") : t("costUnknownVolume")}
      </p>
    );
  }
  const volumeText = formatNumber(locale, impact.volume);
  const days = impact.period_days;
  const exact = impact.min_micros === impact.max_micros;
  return (
    <div className="space-y-1">
      <p className="text-sm text-foreground">
        {exact
          ? t("costExact", {
              amount: money(locale, impact.min_micros, impact.currency),
              days,
              volume: volumeText,
              gap: money(locale, impact.gap_min_micros, impact.currency),
            })
          : t("costRange", {
              min: money(locale, impact.min_micros, impact.currency),
              max: money(locale, impact.max_micros, impact.currency),
              days,
              volume: volumeText,
              gap_min: money(locale, impact.gap_min_micros, impact.currency),
              gap_max: money(locale, impact.gap_max_micros, impact.currency),
            })}
      </p>
      {impact.converted && impact.rate_date ? (
        <p className="text-xs text-muted-foreground">
          {t("costConverted", { currency: impact.currency, date: impact.rate_date })}
        </p>
      ) : null}
    </div>
  );
}
