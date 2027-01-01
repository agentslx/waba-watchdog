// Spend dashboard (ticket 29/31) against the MSW-mocked `spend` API: today per
// currency, the estimate note, the last 7 days, the Meta vs estimate check, the
// breakdown dimensions and the empty state.
import { APP_MESSAGES, formatCurrency, formatNumber, formatPercent, type AppLocale } from "@waba/i18n";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import type { ReactElement } from "react";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { ProfileProvider } from "@/lib/profile";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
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

function renderSignedIn(locale: AppLocale, ui: ReactElement) {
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
      <ProfileProvider initial={structuredClone(profile)}>{ui}</ProfileProvider>
    </AuthContext.Provider>,
  );
}

describe("SpendDashboard", () => {
  it("shows today per currency, the estimate note, yesterday and the unpriced note", async () => {
    const m = APP_MESSAGES.en.spend;
    renderSignedIn("en", <SpendDashboard />);

    const today = await screen.findByRole("region", { name: m.todayTitle });
    // The USD row is converted into the Workspace Currency; the caption explains it.
    const convertedRow = within(today).getByText(formatCurrency("en", 62.5, "USD"));
    expect(convertedRow).toBeVisible();
    expect(within(today).getByText(formatCurrency("en", 13.4, "EUR"))).toBeInTheDocument();
    expect(within(today).getByText(formatNumber("en", 1000))).toBeInTheDocument();
    expect(within(today).getByText(formatNumber("en", 12))).toBeInTheDocument();
    expect(within(today).getByText(formatNumber("en", 3))).toBeInTheDocument();
    expect(screen.getByText(m.estimateNote)).toBeInTheDocument();
    expect(screen.getByText(m.convertedNote)).toBeVisible();
    expect(screen.getByText(m.unpricedNote)).toBeInTheDocument();

    const days = screen.getByRole("region", { name: m.daysTitle });
    expect(within(days).getByText(formatCurrency("en", 125, "USD"))).toBeInTheDocument();
    expect(within(days).getAllByText(formatCurrency("en", 13.4, "EUR")).length).toBeGreaterThan(0);
  });

  it("shows the WABA breakdown by default and switches to Market", async () => {
    const m = APP_MESSAGES.en.spend;
    renderSignedIn("en", <SpendDashboard />);

    const breakdown = await screen.findByRole("region", { name: m.breakdownTitle });
    const select = screen.getByLabelText(m.breakdownBy);
    expect(select).toHaveValue("waba");
    expect(await within(breakdown).findByText("1001")).toBeInTheDocument();
    expect(within(breakdown).getByText("1002")).toBeInTheDocument();

    const user = userEvent.setup();
    await user.selectOptions(select, "market");
    expect(await within(breakdown).findByText("Brazil")).toBeInTheDocument();
    expect(within(breakdown).getByText("India")).toBeInTheDocument();

    await user.selectOptions(select, "category");
    expect(await within(breakdown).findByText(m.categories.authentication_international)).toBeInTheDocument();
    expect(within(breakdown).queryByText("authentication_international")).not.toBeInTheDocument();
  });

  it("shows an error callout when loading fails and recovers on retry", async () => {
    const m = APP_MESSAGES.en.spend;
    api.failSpend(500, "generic");
    renderSignedIn("en", <SpendDashboard />);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(APP_MESSAGES.en.errors.generic);

    api.failSpend(null);
    await userEvent.setup().click(screen.getByRole("button", { name: m.retry }));

    const today = await screen.findByRole("region", { name: m.todayTitle });
    expect(within(today).getByText(formatCurrency("en", 62.5, "USD"))).toBeInTheDocument();
    expect(
      await within(await screen.findByRole("region", { name: m.breakdownTitle })).findByText("1001"),
    ).toBeInTheDocument();
  });

  it("keeps today and days loaded when the breakdown fails, then retries the breakdown", async () => {
    const m = APP_MESSAGES.en.spend;
    renderSignedIn("en", <SpendDashboard />);

    const today = await screen.findByRole("region", { name: m.todayTitle });
    const breakdown = screen.getByRole("region", { name: m.breakdownTitle });
    expect(await within(breakdown).findByText("1001")).toBeInTheDocument();

    api.failSpend(500, "generic");
    await userEvent.setup().selectOptions(screen.getByLabelText(m.breakdownBy), "market");

    const alert = await within(breakdown).findByRole("alert");
    expect(alert).toHaveTextContent(APP_MESSAGES.en.errors.generic);
    expect(within(today).getByText(formatCurrency("en", 62.5, "USD"))).toBeInTheDocument();
    expect(screen.getByRole("region", { name: m.daysTitle })).toBeInTheDocument();

    api.failSpend(null);
    await userEvent.setup().click(within(breakdown).getByRole("button", { name: m.retry }));
    expect(await within(breakdown).findByText("Brazil")).toBeInTheDocument();
  });

  it("shows the daily Meta vs estimate comparison, accuracy and honest states", async () => {
    const m = APP_MESSAGES.en.spend;
    renderSignedIn("en", <SpendDashboard />);

    const reconcile = await screen.findByRole("region", { name: m.reconcileTitle });
    expect(within(reconcile).getByText(m.reconcileNote)).toBeInTheDocument();
    expect(within(reconcile).getByText(formatCurrency("en", 60, "USD"))).toBeInTheDocument();
    expect(within(reconcile).getByText(formatPercent("en", 62.5 / 60))).toBeInTheDocument();
    expect(within(reconcile).getByText(formatNumber("en", 1000))).toBeInTheDocument();
    expect(within(reconcile).getByText(m.reconcileStates.cost_not_returned)).toBeInTheDocument();
    expect(within(reconcile).getByText(m.reconcileStates.no_meta_data)).toBeInTheDocument();
    expect(within(reconcile).getAllByText(m.notAvailable).length).toBeGreaterThan(0);
  });

  it("shows the empty state when nothing is billed yet", async () => {
    const m = APP_MESSAGES.en.spend;
    api.setSpendEmpty();
    renderSignedIn("en", <SpendDashboard />);

    expect(await screen.findByText(m.emptyTitle)).toBeInTheDocument();
    expect(screen.getByText(m.emptyBody)).toBeInTheDocument();
    expect(screen.queryByText(formatCurrency("en", 62.5, "USD"))).not.toBeInTheDocument();
    expect(screen.queryByText(formatCurrency("en", 0, "USD"))).not.toBeInTheDocument();
  });
});
