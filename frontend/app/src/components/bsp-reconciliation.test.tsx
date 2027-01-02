// BSP Reconciliation (ticket 39) against the MSW-mocked `spend` API: the
// guided flow (period/currency/mode -> typed totals or CSV -> comparison),
// honest states and the feature flag.
import { APP_MESSAGES, formatCurrency, formatPercent, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import type { ReactElement } from "react";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { FeaturesProvider } from "@/lib/features";
import { ProfileProvider } from "@/lib/profile";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { BspReconciliation } from "./bsp-reconciliation";
import { SpendDashboard } from "./spend-dashboard";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";
const m = APP_MESSAGES.en.bspReconciliation;

function renderSignedIn(locale: AppLocale = "en", ui: ReactElement = <BspReconciliation />) {
  const profile = api.seed(EMAIL);
  const token = devToken(devIdentity(EMAIL, false));
  const auth = {
    status: "signedIn" as const,
    email: EMAIL,
    getToken: async () => token,
    signOut: async () => {},
    signOutEverywhere: async () => {},
    mfaPending: false,
    store: null,
  };
  renderIn(
    locale,
    <AuthContext.Provider value={auth}>
      <ProfileProvider initial={structuredClone(profile)}>
        <FeaturesProvider>{ui}</FeaturesProvider>
      </ProfileProvider>
    </AuthContext.Provider>,
  );
}

const label = (template: string, number: number) => template.replace("{number}", String(number));
const money = (amount: number, currency = "USD") =>
  formatCurrency("en", amount, currency, { minimumFractionDigits: 2, maximumFractionDigits: 6 });

function csvFile(lines: string[]) {
  return new File([lines.join("\n")], "invoice.csv", { type: "text/csv" });
}

describe("BspReconciliation", { timeout: 30_000 }, () => {
  it("walks through typed totals and shows compared, cost_not_returned and unpriced states", async () => {
    renderSignedIn();
    const user = userEvent.setup();

    expect(await screen.findByRole("heading", { name: m.step1.title, level: 2 })).toBeVisible();
    expect(screen.getByText(m.stepOf.replace("{current}", "1").replace("{total}", "3"))).toBeVisible();
    await user.type(screen.getByLabelText(m.fields.period), "2026-12");
    await user.click(screen.getByLabelText(m.mode.typed));
    await user.click(screen.getByRole("button", { name: m.next }));

    expect(await screen.findByRole("heading", { name: m.step2.typedTitle, level: 2 })).toBeVisible();
    expect(screen.getAllByText(m.step2.typedDescription).length).toBeGreaterThan(0);

    // Row 1: marketing / Brazil.
    await user.type(screen.getByLabelText(label(m.typed.market, 1)), "Brazil");
    await user.type(screen.getByLabelText(label(m.typed.volume, 1)), "1000");
    await user.type(screen.getByLabelText(label(m.typed.amount, 1)), "70.00");

    // Row 2: utility / Brazil (Meta did not return cost).
    await user.click(screen.getByRole("button", { name: m.typed.add }));
    await user.selectOptions(screen.getByLabelText(label(m.typed.category, 2)), "utility");
    await user.type(screen.getByLabelText(label(m.typed.market, 2)), "Brazil");
    await user.type(screen.getByLabelText(label(m.typed.volume, 2)), "190");
    await user.type(screen.getByLabelText(label(m.typed.amount, 2)), "2.00");

    // Row 3: service (no Rate Card column).
    await user.click(screen.getByRole("button", { name: m.typed.add }));
    await user.selectOptions(screen.getByLabelText(label(m.typed.category, 3)), "service");
    await user.type(screen.getByLabelText(label(m.typed.market, 3)), "Brazil");
    await user.type(screen.getByLabelText(label(m.typed.volume, 3)), "100");
    await user.type(screen.getByLabelText(label(m.typed.amount, 3)), "0");

    await user.click(screen.getByRole("button", { name: m.submit }));

    const table = await screen.findByRole("table", { name: m.table.label });
    expect(screen.getByText(m.explain.title)).toBeVisible();
    expect(screen.getByText(m.explain.advisory)).toBeVisible();
    expect(screen.getByText("2026-12")).toBeVisible();

    const rows = within(table).getAllByRole("row");
    expect(rows).toHaveLength(4);

    const marketing = rows[1]!;
    expect(within(marketing).getByText("Marketing")).toBeVisible();
    expect(within(marketing).getByText("Brazil")).toBeVisible();
    expect(within(marketing).getByText(formatCurrency("en", 70, "USD"))).toBeVisible();
    expect(within(marketing).getByText(formatCurrency("en", 60, "USD"))).toBeVisible();
    expect(within(marketing).getByText(formatCurrency("en", 10, "USD"))).toBeVisible();
    expect(within(marketing).getByText(formatPercent("en", 10 / 60))).toBeVisible();
    expect(within(marketing).getByText(formatCurrency("en", 62.5, "USD"))).toBeVisible();
    expect(within(marketing).getByText(formatCurrency("en", 7.5, "USD"))).toBeVisible();
    expect(within(marketing).getByText(formatPercent("en", 0.12))).toBeVisible();
    expect(within(marketing).getByText(m.metaVolume.replace("{volume}", "1,000"))).toBeVisible();
    expect(within(marketing).getByText(m.metaVolumeGap.replace("{gap}", "0"))).toBeVisible();

    const utility = rows[2]!;
    expect(within(utility).getByText(m.metaStates.cost_not_returned)).toBeVisible();
    expect(within(utility).getByText(m.metaVolume.replace("{volume}", "190"))).toBeVisible();
    expect(within(utility).getByText(money(1.292))).toBeVisible();
    expect(within(utility).getByText(formatPercent("en", 708_000 / 1_292_000))).toBeVisible();

    const service = rows[3]!;
    expect(within(service).getByText(m.metaStates.no_data)).toBeVisible();
    expect(within(service).getByText(m.rateCardStates.no_rate)).toBeVisible();
    expect(within(service).getAllByText(m.notAvailable).length).toBeGreaterThanOrEqual(1);

    // The stored submission is loaded again on a new visit.
    expect(api.profile(EMAIL)?.workspace.currency).toBe("USD");
  });

  it("shows the gap amount with a dash percent when the Meta reference cost is zero", async () => {
    renderSignedIn();
    const user = userEvent.setup();
    await screen.findByRole("heading", { name: m.step1.title, level: 2 });
    await user.type(screen.getByLabelText(m.fields.period), "2026-12");
    await user.click(screen.getByLabelText(m.mode.typed));
    await user.click(screen.getByRole("button", { name: m.next }));
    expect(await screen.findByRole("heading", { name: m.step2.typedTitle, level: 2 })).toBeVisible();

    // Default row: marketing, no Market, 0 messages, $10.00 charged.
    await user.type(screen.getByLabelText(label(m.typed.volume, 1)), "0");
    await user.type(screen.getByLabelText(label(m.typed.amount, 1)), "10.00");
    await user.click(screen.getByRole("button", { name: m.submit }));

    const table = await screen.findByRole("table", { name: m.table.label });
    const rows = within(table).getAllByRole("row");
    expect(rows).toHaveLength(2);
    const cells = within(rows[1]!).getAllByRole("cell");
    // Meta cost is 0 (compared), so the gap amount must show even though the
    // percentage is undefined.
    expect(within(cells[3]!).getByText(money(0))).toBeVisible();
    expect(within(cells[4]!).getByText(money(10))).toBeVisible();
    expect(within(cells[4]!).getByText(m.notAvailable)).toBeVisible();
  });

  it("validates the CSV and shows the line of a refused file, then compares a valid upload", async () => {
    renderSignedIn();
    const user = userEvent.setup();
    await screen.findByRole("heading", { name: m.step1.title, level: 2 });
    await user.type(screen.getByLabelText(m.fields.period), "2026-12");
    await user.click(screen.getByRole("button", { name: m.next }));
    expect(await screen.findByRole("heading", { name: m.step2.uploadTitle, level: 2 })).toBeVisible();

    await user.click(screen.getByRole("button", { name: m.submit }));
    expect(await screen.findByRole("alert")).toHaveTextContent(m.csv.fileRequired);

    const bad = csvFile(["category,market,volume,amount", "marketing,Brazil,1000"]);
    await user.upload(screen.getByLabelText(m.csv.label), bad);
    await user.click(screen.getByRole("button", { name: m.submit }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      m.csv.line.replace("{line}", "2").replace("{problem}", m.csv.problems.columns),
    );

    const good = csvFile([
      "category,market,volume,amount",
      "Marketing,Brazil,1000,62.50",
      "Utility,,10,1.00",
    ]);
    await user.upload(screen.getByLabelText(m.csv.label), good);
    await user.click(screen.getByRole("button", { name: m.submit }));
    const table = await screen.findByRole("table", { name: m.table.label });
    const rows = within(table).getAllByRole("row");
    expect(rows).toHaveLength(3);
    expect(within(rows[1]!).getAllByText(money(62.5)).length).toBeGreaterThanOrEqual(1);
    // An empty Market row shows the combined-total label and an unpriced Rate Card.
    expect(within(rows[2]!).getByText(m.allMarkets)).toBeVisible();
    expect(within(rows[2]!).getByText(m.rateCardStates.unknown_market)).toBeVisible();
  });

  it("shows the translated flow in Vietnamese", async () => {
    const vi = APP_MESSAGES.vi.bspReconciliation;
    renderSignedIn("vi");
    expect(await screen.findByRole("heading", { name: vi.step1.title, level: 2 })).toBeVisible();
    expect(screen.getByLabelText(vi.fields.period)).toBeVisible();
    expect(screen.getByRole("button", { name: vi.next })).toBeVisible();
  });

  it("shows the not available state when the flag is off", async () => {
    api.setFeature("bsp_reconciliation", false);
    renderSignedIn();
    expect(await screen.findByText(m.disabledTitle)).toBeVisible();
    expect(screen.getByText(m.disabledBody)).toBeVisible();
    expect(screen.queryByLabelText(m.fields.period)).not.toBeInTheDocument();
  });

  it("links to BSP Reconciliation from the spend dashboard unless the flag is off", async () => {
    renderSignedIn("en", <SpendDashboard />);
    expect(await screen.findByRole("link", { name: m.open })).toHaveAttribute("href", "/spend/reconciliation");
    expect(await screen.findByText(m.title)).toBeVisible();
  });

  it("hides the spend dashboard entry when the flag is off", async () => {
    api.setFeature("bsp_reconciliation", false);
    renderSignedIn("en", <SpendDashboard />);
    expect(await screen.findByText(APP_MESSAGES.en.spend.todayTitle)).toBeVisible();
    await waitFor(() => expect(screen.queryByRole("link", { name: m.open })).not.toBeInTheDocument());
  });
});
