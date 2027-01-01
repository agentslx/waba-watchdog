// Cost impact display (ticket 38): the recent volume line and the impact of
// a Reclassification, with the honest unknown state that says which fact was
// missing (volume vs Rate Card gap). Money comes pre-formatted from the
// backend; here only the copy and the picks are tested.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen } from "@testing-library/react";
import type { ReactElement } from "react";
import { expect, it } from "vitest";
import { renderIn } from "../../test/render";
import { CostImpactView, TemplateVolumeLine } from "./cost-impact";
import type { CostImpact, TemplateVolume } from "@/lib/templates-api";

const en = APP_MESSAGES.en.templateAnalytics;

function render(locale: AppLocale, ui: ReactElement) {
  renderIn(locale, ui);
}

const volume = (over: Partial<TemplateVolume> = {}): TemplateVolume => ({
  period_days: 30,
  volume: 1_000,
  source: "analytics",
  ...over,
});

const impact = (over: Partial<CostImpact> = {}): CostImpact => ({
  period_days: 3,
  volume: 12,
  volume_source: "analytics",
  currency: "USD",
  gap_min_micros: 21_600,
  gap_max_micros: 21_600,
  min_micros: 259_200,
  max_micros: 259_200,
  converted: false,
  rate_date: null,
  ...over,
});

it("shows the honest unknown volume", () => {
  render("en", <TemplateVolumeLine volume={null} />);
  expect(screen.getByText(en.volumeUnknown)).toBeVisible();
});

it("shows the volume with the days actually covered and its source", () => {
  render("en", <TemplateVolumeLine volume={volume({ period_days: 3, volume: 12 })} />);
  expect(
    screen.getByText("12 delivered messages in the last 3 days (Meta template analytics)."),
  ).toBeVisible();
});

it("shows an exact impact with the covered days", () => {
  render("en", <CostImpactView impact={impact()} />);
  expect(
    screen.getByText(
      /\$0\.2592 over the last 3 days \(12 delivered messages × \$0\.0216 per message\)\./,
    ),
  ).toBeVisible();
});

it("shows a range impact across markets", () => {
  render(
    "en",
    <CostImpactView
      impact={impact({
        gap_min_micros: 21_600,
        gap_max_micros: 31_000,
        min_micros: 259_200,
        max_micros: 372_000,
      })}
    />,
  );
  expect(
    screen.getByText(
      /\$0\.2592 to \$0\.372 over the last 3 days \(12 delivered messages; price gap \$0\.0216 to \$0\.031 per message, depending on the recipient Market\)\./,
    ),
  ).toBeVisible();
});

it("names the volume as the missing fact when nothing else is known", () => {
  render("en", <CostImpactView impact={null} />);
  expect(screen.getByText(en.costUnknownVolume)).toBeVisible();
});

it("keeps the Template detail's distinction: known volume means the gap was missing", () => {
  render("en", <CostImpactView impact={null} volume={volume()} />);
  expect(screen.getByText(en.costUnknownGap)).toBeVisible();
});

it("uses the Alert payload's recorded reason over a guess", () => {
  render("en", <CostImpactView impact={null} unknownReason="gap" />);
  expect(screen.getByText(en.costUnknownGap)).toBeVisible();
  render("en", <CostImpactView impact={null} unknownReason="volume" />);
  expect(screen.getByText(en.costUnknownVolume)).toBeVisible();
});

it("notes the FX conversion with its rate date", () => {
  render(
    "en",
    <CostImpactView impact={impact({ currency: "EUR", converted: true, rate_date: "2027-01-15" })} />,
  );
  expect(screen.getByText("Converted to EUR with the FX rate of 2027-01-15.")).toBeVisible();
});
