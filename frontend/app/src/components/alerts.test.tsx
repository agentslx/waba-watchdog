// Alerts (ticket 23) against the MSW-mocked `alerts` API: the list with state and type
// filters, the detail with its Playbook, deep links and delivery state, acknowledge and
// resolve, and the "not available" state.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import type { ReactElement } from "react";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { FeaturesProvider } from "@/lib/features";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { AlertDetail } from "./alert-detail";
import { AlertList } from "./alert-list";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
  window.history.replaceState(null, "", "/");
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";
const IMPENDING = "1798400000aaaa000000000001";
const APPLIED = "1798500000bbbb000000000002";

function renderWith(ui: ReactElement, locale: AppLocale = "en", connected = true) {
  if (!api.profile(EMAIL)) api.seed(EMAIL);
  if (connected) api.seedConnection(EMAIL);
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
      <FeaturesProvider>{ui}</FeaturesProvider>
    </AuthContext.Provider>,
  );
}

describe("AlertList", () => {
  it("lists Alerts newest first with their state, and filters by state and type", async () => {
    const m = APP_MESSAGES.en.alerts;
    renderWith(<AlertList />);
    const list = await screen.findByRole("list", { name: m.listLabel });
    let items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent("Template reclassified: shipping_notice");
    expect(items[0]).toHaveTextContent(m.states.acknowledged);
    expect(items[0]).toHaveTextContent("Reported again 1 time");
    expect(items[1]).toHaveTextContent("Reclassification coming: order_update");
    expect(items[1]).toHaveTextContent(m.states.open);
    expect(within(items[1]!).getByRole("link")).toHaveAttribute("href", expect.stringContaining(`/alerts/view/?id=${IMPENDING}`));

    const user = userEvent.setup();
    await user.selectOptions(screen.getByLabelText(m.filters.state), "open");
    await waitFor(() => expect(within(screen.getByRole("list", { name: m.listLabel })).getAllByRole("listitem")).toHaveLength(1));
    items = within(screen.getByRole("list", { name: m.listLabel })).getAllByRole("listitem");
    expect(items[0]).toHaveTextContent("order_update");

    await user.selectOptions(screen.getByLabelText(m.filters.type), "reclassification_applied");
    expect(await screen.findByText(m.emptyFiltered)).toBeInTheDocument();
  });

  it("shows the empty state before anything fired (vi)", async () => {
    renderWith(<AlertList />, "vi", false);
    expect(await screen.findByText(APP_MESSAGES.vi.alerts.emptyTitle)).toBeInTheDocument();
  });

  it("says Alerts are not available while the flag is off", async () => {
    api.setFeature("alerts", false);
    renderWith(<AlertList />);
    expect(await screen.findByText(APP_MESSAGES.en.alerts.disabledTitle)).toBeInTheDocument();
  });
});

describe("AlertDetail", () => {
  it("shows the Playbook with deep links, the facts and the delivery", async () => {
    const d = APP_MESSAGES.en.alertDetail;
    window.history.replaceState(null, "", `/en/alerts/view/?id=${IMPENDING}`);
    renderWith(<AlertDetail />);
    expect(await screen.findByRole("heading", { name: /Reclassification coming: order_update/ })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: d.whatTitle })).toBeInTheDocument();
    expect(screen.getByText(/will move from Utility to Marketing/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Run a Lint" })).toHaveAttribute("href", expect.stringContaining("/templates/lint/?template=3001"));
    expect(screen.getByRole("link", { name: "View Template history" })).toHaveAttribute(
      "href",
      expect.stringContaining("/templates/view/?id=3001"),
    );
    expect(screen.getByText(d.channels.email)).toBeInTheDocument();
    expect(screen.getByText(new RegExp(d.delivery.delivered))).toBeInTheDocument();
    expect(screen.getByText(d.advisory)).toBeInTheDocument();
  });

  it("acknowledges, then resolves, and records who did it", async () => {
    const d = APP_MESSAGES.en.alertDetail;
    window.history.replaceState(null, "", `/en/alerts/view/?id=${IMPENDING}`);
    renderWith(<AlertDetail />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: d.acknowledge }));
    expect(await screen.findByText(new RegExp(`Acknowledged by ${EMAIL}`))).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: d.acknowledge })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: d.resolve }));
    expect(await screen.findByText(new RegExp(`Resolved by ${EMAIL}`))).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: d.resolve })).not.toBeInTheDocument();
  });

  it("shows a failed delivery and the appeal deadline (pt-BR)", async () => {
    const d = APP_MESSAGES["pt-BR"].alertDetail;
    window.history.replaceState(null, "", `/pt-BR/alerts/view/?id=${APPLIED}`);
    renderWith(<AlertDetail />, "pt-BR");
    expect(await screen.findByText(d.failedHint)).toBeInTheDocument();
    expect(screen.getByText(d.deliveryFailedTitle)).toBeInTheDocument();
    expect(screen.getByText("#ops-alerts")).toBeInTheDocument();
    expect(screen.getByText(/HTTP 404: no_service/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: d.manageChannels })).toHaveAttribute("href", expect.stringContaining("/alerts/channels"));
    expect(screen.getByText(d.facts.appealUntil)).toBeInTheDocument();
    expect(screen.getByText(/teammate@acme.example/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open the Appeal Pack" })).toHaveAttribute(
      "href",
      expect.stringContaining("/templates/appeal/?id=3004&revision=2"),
    );
  });

  it("says when the Alert does not exist", async () => {
    window.history.replaceState(null, "", "/en/alerts/view/?id=000000000000ffff");
    renderWith(<AlertDetail />);
    expect(await screen.findByText(APP_MESSAGES.en.alertDetail.notFoundTitle)).toBeInTheDocument();
  });
});
