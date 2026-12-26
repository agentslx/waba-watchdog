// ROI calculator island: monthly Utility volume x the selected Market's
// Marketing - Utility price gap = money at risk if a Template is reclassified.
import { useId, useState } from "react";
import { multiple, usd } from "../lib/format.ts";
import type { LandingLocale, LandingMessages } from "../lib/i18n.ts";
import { type CategoryRates, moneyAtRisk, parseVolume, planPaybackMultiple } from "../lib/roi.ts";
import { createTranslator } from "../lib/translator.ts";

export interface RoiMarket extends CategoryRates {
  id: string;
  /** Localized at build time. */
  name: string;
}

export interface RoiCalculatorProps {
  locale: LandingLocale;
  messages: Pick<LandingMessages, "roi">;
  markets: readonly RoiMarket[];
  defaultMarket: string;
  defaultVolume: number;
  /** Monthly list price of the recommended Plan, for the payback line. */
  planMonthlyUsd: number;
}

export default function RoiCalculator({
  locale,
  messages,
  markets,
  defaultMarket,
  defaultVolume,
  planMonthlyUsd,
}: RoiCalculatorProps) {
  const t = createTranslator(messages, locale);
  const ids = { market: useId(), volume: useId(), help: useId(), error: useId() };
  const [marketId, setMarketId] = useState(defaultMarket);
  const [volumeText, setVolumeText] = useState(String(defaultVolume));

  const market = markets.find((m) => m.id === marketId) ?? markets[0]!;
  const volume = parseVolume(volumeText);
  const risk = moneyAtRisk(volume ?? 0, market);
  const payback = planPaybackMultiple(risk.monthlyUsd, planMonthlyUsd);

  return (
    <div className="grid gap-6 rounded-lg border border-border bg-surface p-6 shadow-card lg:grid-cols-2 lg:p-8">
      <div className="space-y-5">
        <div>
          <label htmlFor={ids.market} className="block title-4 text-foreground">
            {t("roi.market")}
          </label>
          <select
            id={ids.market}
            value={marketId}
            onChange={(e) => setMarketId(e.target.value)}
            className="mt-2 block min-h-11 w-full cursor-pointer rounded-md border border-border-strong bg-surface px-3 body-3 text-foreground"
          >
            {markets.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name}
              </option>
            ))}
          </select>
        </div>
        <div>
          <label htmlFor={ids.volume} className="block title-4 text-foreground">
            {t("roi.volume")}
          </label>
          <input
            id={ids.volume}
            type="text"
            inputMode="numeric"
            autoComplete="off"
            value={volumeText}
            onChange={(e) => setVolumeText(e.target.value)}
            aria-invalid={volume === null}
            aria-describedby={volume === null ? `${ids.help} ${ids.error}` : ids.help}
            className="mt-2 block min-h-11 w-full rounded-md border border-border-strong bg-surface px-3 body-3 tabular-nums text-foreground aria-[invalid=true]:border-danger"
          />
          <p id={ids.help} className="mt-2 caption-5 text-muted-foreground">
            {t("roi.volumeHelp")}
          </p>
          {volume === null && (
            <p id={ids.error} role="alert" className="mt-1 caption-5 text-danger">
              {t("roi.volumeError")}
            </p>
          )}
        </div>
      </div>

      <div className="flex flex-col justify-center rounded-md bg-danger-subtle p-6" aria-live="polite">
        <p className="title-4 text-danger">{t("roi.resultLabel")}</p>
        <p className="mt-2 heading-2 tabular-nums text-danger" data-testid="roi-monthly">
          {usd(locale, risk.monthlyUsd)}
        </p>
        <p className="mt-2 body-6 text-foreground" data-testid="roi-yearly">
          {t("roi.perYear", { amount: usd(locale, risk.yearlyUsd) })}
        </p>
        <p className="mt-1 body-6 text-foreground">
          {t("roi.perMessage", {
            amount: usd(locale, risk.gapPerMessageUsd, 4),
            multiple: multiple(locale, risk.priceMultiple),
          })}
        </p>
        {payback !== null && payback >= 1 && (
          <p className="mt-4 title-4 text-foreground">{t("roi.payback", { multiple: multiple(locale, payback) })}</p>
        )}
      </div>
    </div>
  );
}
