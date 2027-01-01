// Spend dashboard (ticket 29) against the MSW-mocked `spend` API: today per currency,
// the estimate note, the last 7 days, the breakdown dimensions and the empty state.
import { APP_MESSAGES, formatCurrency, formatNumber, type AppLocale } from "@waba/i18n";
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
    expect(within(today).getByText(formatCurrency("en", 62.5, "USD"))).toBeInTheDocument();
    expect(within(today).getByText(formatCurrency("en", 13.4, "EUR"))).toBeInTheDocument();
    expect(within(today).getByText(formatNumber("en", 1000))).toBeInTheDocument();
    expect(within(today).getByText(formatNumber("en", 12))).toBeInTheDocument();
    expect(within(today).getByText(formatNumber("en", 3))).toBeInTheDocument();
    expect(screen.getByText(m.estimateNote)).toBeInTheDocument();
    expect(screen.getByText(m.unpricedNote)).toBeInTheDocument();

    const days = screen.getByRole("region", { name: m.daysTitle });
    expect(within(days).getByText(formatCurrency("en", 125, "USD"))).toBeInTheDocument();
  });

  it("shows the WABA breakdown by default and switches to Market", async () => {
    const m = APP_MESSAGES.en.spend;
    renderSignedIn("en", <SpendDashboard />);

    const breakdown = await screen.findByRole("region", { name: m.breakdownTitle });
    const select = screen.getByLabelText(m.breakdownBy);
    expect(select).toHaveValue("waba");
    expect(within(breakdown).getByText("1001")).toBeInTheDocument();
    expect(within(breakdown).getByText("1002")).toBeInTheDocument();

    await userEvent.setup().selectOptions(select, "market");
    expect(await within(breakdown).findByText("Brazil")).toBeInTheDocument();
    expect(within(breakdown).getByText("India")).toBeInTheDocument();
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
