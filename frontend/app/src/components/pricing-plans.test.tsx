// Pricing page and Paddle checkout against the MSW-mocked billing API. Paddle.js is
// replaced: `openCheckout` records the session and lets the test report an outcome.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { AccountProvider } from "@/lib/account";
import type { CheckoutSession } from "@/lib/api";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { BillingProvider } from "@/lib/billing";
import { type CheckoutOutcome, CheckoutUnavailable, checkoutOptions } from "@/lib/paddle";
import { MockApi, PERIOD_END, PORTAL_URL, subscribedBilling } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { PastDueBanner } from "./plan-status";
import { PlanOverview } from "./plan-overview";
import { PricingPlans } from "./pricing-plans";

const paddle = vi.hoisted(() => ({
  sessions: [] as CheckoutSession[],
  report: null as ((o: CheckoutOutcome) => void) | null,
  fail: null as Error | null,
}));

vi.mock("@/lib/paddle", async (importActual) => {
  const actual = await importActual<typeof import("@/lib/paddle")>();
  return {
    ...actual,
    openCheckout: async (session: CheckoutSession, onOutcome: (o: CheckoutOutcome) => void) => {
      if (paddle.fail) throw paddle.fail;
      paddle.sessions.push(session);
      paddle.report = onOutcome;
    },
  };
});

const redirects = vi.hoisted(() => [] as string[]);
vi.mock("@/lib/redirect", () => ({ redirectTo: (url: string) => redirects.push(url) }));

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
beforeEach(() => {
  paddle.sessions.length = 0;
  paddle.report = null;
  paddle.fail = null;
  redirects.length = 0;
});
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";

function renderSignedIn(locale: AppLocale, ui: React.ReactElement) {
  const account = api.account(EMAIL) ?? api.seed(EMAIL);
  const token = devToken(devIdentity(EMAIL, false));
  const auth = { status: "signedIn" as const, email: EMAIL, getToken: async () => token, signOut: async () => {}, signOutEverywhere: async () => {} };
  renderIn(
    locale,
    <AuthContext.Provider value={auth}>
      <AccountProvider initial={structuredClone(account)}>
        <BillingProvider>{ui}</BillingProvider>
      </AccountProvider>
    </AuthContext.Provider>,
  );
}

const card = (name: string) => screen.getByRole("listitem", { name });

describe("pricing page", () => {
  it("shows the catalog prices with Pro highlighted, monthly and annual", async () => {
    renderSignedIn("en", <PricingPlans />);
    const pro = await screen.findByRole("listitem", { name: "Pro" });
    expect(within(pro).getByText("Most popular")).toBeInTheDocument();
    expect(within(pro).getByTestId("price-pro")).toHaveTextContent("$49");
    expect(within(card("Starter")).getByTestId("price-starter")).toHaveTextContent("$19");
    expect(within(card("Free")).getByTestId("billing-free")).toHaveTextContent("Free forever");

    await userEvent.setup().click(screen.getByRole("radio", { name: /Annual/ }));
    expect(within(pro).getByTestId("price-pro")).toHaveTextContent("$40.83");
    expect(within(pro).getByTestId("billing-pro")).toHaveTextContent("$490 billed yearly");
  });

  it("prices Agency by the number of client WABAs and refuses fewer than 10", async () => {
    const user = userEvent.setup();
    renderSignedIn("en", <PricingPlans />);
    const agency = await screen.findByRole("listitem", { name: "Agency" });
    const input = within(agency).getByLabelText("Client WABAs");
    // 149 + 40 × 9 + 10 × 6
    await user.clear(input);
    await user.type(input, "60");
    expect(within(agency).getByTestId("price-agency")).toHaveTextContent("$569");
    expect(within(agency).getByText("60 WABAs")).toBeInTheDocument();

    await user.clear(input);
    await user.type(input, "9");
    expect(within(agency).getByRole("alert")).toHaveTextContent("Enter a whole number from 10 to 1,000.");
    expect(within(agency).getByRole("button", { name: "Choose Agency" })).toBeDisabled();
  });

  it("opens the Paddle checkout priced by the backend and confirms the payment", async () => {
    const user = userEvent.setup();
    renderSignedIn("pt-BR", <PricingPlans />);
    const m = APP_MESSAGES["pt-BR"].pricing;
    await user.click(await screen.findByRole("radio", { name: new RegExp(m.annual) }));
    await user.click(within(card("Pro")).getByRole("button", { name: "Escolher Pro" }));

    await waitFor(() => expect(paddle.sessions).toHaveLength(1));
    expect(api.checkouts).toEqual([{ plan: "pro", cycle: "annual", locale: "pt-BR" }]);
    const session = paddle.sessions[0]!;
    expect(session.items).toEqual([{ price_id: "pri_pro_annual", quantity: 1 }]);
    expect(session.custom_data).toEqual({ workspace_id: "ws_1" });

    paddle.report!("completed");
    expect(await screen.findByRole("status")).toHaveTextContent(m.completedTitle);
  });

  it("says nothing was charged when the checkout is closed, and shows a setup error", async () => {
    const user = userEvent.setup();
    renderSignedIn("en", <PricingPlans />);
    await user.click(await within(await screen.findByRole("listitem", { name: "Starter" })).findByRole("button", { name: "Choose Starter" }));
    await waitFor(() => expect(paddle.report).not.toBeNull());
    paddle.report!("closed");
    expect(await screen.findByText("Checkout closed. You have not been charged.")).toBeInTheDocument();

    paddle.fail = new CheckoutUnavailable("no token");
    await user.click(within(card("Starter")).getByRole("button", { name: "Choose Starter" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(APP_MESSAGES.en.errors.checkout_unavailable);
  });

  it("with a Subscription marks the current Plan and switches after a confirmation", async () => {
    const user = userEvent.setup();
    api.seed(EMAIL);
    api.setBilling(EMAIL, subscribedBilling("pro", "monthly"));
    renderSignedIn("en", <PricingPlans />);
    const pro = await screen.findByRole("listitem", { name: "Pro" });
    expect(await within(pro).findByRole("button", { name: "Current Plan" })).toBeDisabled();

    await user.click(within(card("Agency")).getByRole("button", { name: "Switch to Agency" }));
    const confirm = screen.getByRole("region", { name: "Switch to Agency, billed Monthly?" });
    await user.click(within(confirm).getByRole("button", { name: "Confirm switch" }));

    expect(await screen.findByRole("status")).toHaveTextContent("Your Workspace is now on Agency.");
    expect(api.planChanges).toEqual([{ plan: "agency", cycle: "monthly", wabas: 10 }]);
    expect(paddle.sessions).toHaveLength(0);
  });

  it("sends a subscriber who wants Free to the billing portal", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, subscribedBilling("starter"));
    renderSignedIn("en", <PricingPlans />);
    const free = await screen.findByRole("listitem", { name: "Free" });
    await userEvent.setup().click(await within(free).findByRole("button", { name: "Manage billing" }));
    await waitFor(() => expect(redirects).toEqual([PORTAL_URL]));
  });
});

describe("Subscription on the Plan page", () => {
  it("shows the cycle, renewal date and a billing portal link", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, subscribedBilling("agency", "annual", { wabas: 12 }));
    renderSignedIn("en", <PlanOverview />);
    expect(await screen.findByText("Billed yearly")).toBeInTheDocument();
    expect(screen.getByText("12 WABAs")).toBeInTheDocument();
    expect(screen.getByText("Renews on Feb 2, 2027.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Change Plan" })).toHaveAttribute("href", "/plan/pricing");
    await userEvent.setup().click(screen.getByRole("button", { name: "Manage billing" }));
    await waitFor(() => expect(redirects).toEqual([PORTAL_URL]));
  });

  it("shows a cancel at period end with its end date", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, subscribedBilling("pro", "monthly", { cancel_at_period_end: true }));
    renderSignedIn("vi", <PlanOverview />);
    expect(await screen.findByText(/^Đã hủy\. Gói hiện tại vẫn dùng được đến .*2027, sau đó/)).toBeInTheDocument();
  });

  it("past due keeps the Plan and asks for a new payment method", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, subscribedBilling("pro", "monthly", { status: "past_due", current_period_ends_at: PERIOD_END }));
    renderSignedIn("en", <PastDueBanner />);
    const banner = await screen.findByRole("region", { name: "Your payment failed" });
    expect(banner).toHaveTextContent("Your Pro Plan stays active while Paddle retries the payment.");
    expect(within(banner).getByRole("button", { name: "Update payment method" })).toBeInTheDocument();
  });

  it("a Workspace without a Subscription has no portal button", async () => {
    renderSignedIn("en", <PlanOverview />);
    await screen.findByText(/You are on a Pro trial/);
    expect(screen.queryByRole("button", { name: "Manage billing" })).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Compare Plans" })).toHaveAttribute("href", "/plan/pricing");
  });
});

describe("Paddle.js options", () => {
  it("maps the backend session to Paddle.Checkout.open arguments", () => {
    const options = checkoutOptions({
      items: [
        { price_id: "pri_agency_monthly", quantity: 1 },
        { price_id: "pri_extra_monthly", quantity: 2 },
      ],
      custom_data: { workspace_id: "ws_1" },
      customer: { id: "ctm_1" },
      discount_code: null,
      locale: null,
      success_url: "https://app.example/vi/plan/?checkout=success",
    });
    expect(options).toEqual({
      items: [
        { priceId: "pri_agency_monthly", quantity: 1 },
        { priceId: "pri_extra_monthly", quantity: 2 },
      ],
      customer: { id: "ctm_1" },
      customData: { workspace_id: "ws_1" },
      settings: { displayMode: "overlay", successUrl: "https://app.example/vi/plan/?checkout=success", allowLogout: false },
    });
  });
});
