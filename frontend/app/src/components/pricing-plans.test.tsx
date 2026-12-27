// Pricing page and Paddle checkout against the MSW-mocked billing API. Paddle.js is
// replaced: `openCheckout` records the session and lets the test report an outcome.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { ProfileProvider } from "@/lib/profile";
import type { CheckoutSession } from "@/lib/api";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { BillingProvider } from "@/lib/billing";
import { type CheckoutOutcome, CheckoutUnavailable, checkoutOptions } from "@/lib/paddle";
import { FOUNDING_DISCOUNT_ID, MockApi, PERIOD_END, PORTAL_URL, subscribedBilling } from "../../test/mock-api";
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
  const profile = api.profile(EMAIL) ?? api.seed(EMAIL);
  const token = devToken(devIdentity(EMAIL, false));
  const auth = { status: "signedIn" as const, email: EMAIL, getToken: async () => token, signOut: async () => {}, signOutEverywhere: async () => {}, mfaPending: false, store: null };
  renderIn(
    locale,
    <AuthContext.Provider value={auth}>
      <ProfileProvider initial={structuredClone(profile)}>
        <BillingProvider>{ui}</BillingProvider>
      </ProfileProvider>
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
    expect(session.custom_data).toEqual({ workspace_id: "ws_1", workspace_token: "v1.fake-ws_1" });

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

describe("Discount Codes and the founding-member price", () => {
  const openCode = async (user: ReturnType<typeof userEvent.setup>, label = "Have a Discount Code?") => {
    await user.click(await screen.findByRole("button", { name: label }));
  };

  it("sends a Discount Code with the checkout and passes it to Paddle", async () => {
    const user = userEvent.setup();
    renderSignedIn("en", <PricingPlans />);
    await openCode(user);
    await user.type(screen.getByLabelText("Discount Code"), " welcome20 ");
    await user.click(within(card("Pro")).getByRole("button", { name: "Choose Pro" }));

    await waitFor(() => expect(paddle.sessions).toHaveLength(1));
    expect(api.checkouts).toEqual([{ plan: "pro", cycle: "monthly", locale: "en", discount_code: "WELCOME20" }]);
    expect(checkoutOptions(paddle.sessions[0]!)).toMatchObject({ discountCode: "WELCOME20" });
    expect(checkoutOptions(paddle.sessions[0]!)).not.toHaveProperty("discountId");
  });

  it.each([
    ["OLDCODE", "monthly", APP_MESSAGES.en.errors.discount_code_expired],
    ["USEDUP", "monthly", APP_MESSAGES.en.errors.discount_code_used_up],
    ["ANNUALONLY", "monthly", APP_MESSAGES.en.errors.discount_code_not_applicable],
    ["NOSUCHCODE", "monthly", APP_MESSAGES.en.errors.discount_code_invalid],
    ["BAD-CODE!", "monthly", APP_MESSAGES.en.pricing.discountFormat],
  ])("shows why %s can't be used next to the field", async (code, _cycle, message) => {
    const user = userEvent.setup();
    renderSignedIn("en", <PricingPlans />);
    await openCode(user);
    const input = screen.getByLabelText("Discount Code");
    await user.type(input, code);
    await user.click(within(card("Starter")).getByRole("button", { name: "Choose Starter" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(message);
    expect(input).toHaveAttribute("aria-invalid", "true");
    expect(paddle.sessions).toHaveLength(0);
    await user.type(input, "X");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("translates Discount Code errors", async () => {
    const user = userEvent.setup();
    renderSignedIn("vi", <PricingPlans />);
    const m = APP_MESSAGES.vi;
    await openCode(user, m.pricing.discountToggle);
    await user.type(screen.getByLabelText(m.pricing.discountLabel), "OLDCODE");
    await user.click(within(card("Starter")).getByRole("button", { name: "Chọn gói Starter" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(m.errors.discount_code_expired);
  });

  it("shows the founding-member price on annual Plans and applies it at checkout", async () => {
    const user = userEvent.setup();
    api.setFoundingOffer({ available: true });
    renderSignedIn("en", <PricingPlans />);
    const pro = await screen.findByRole("listitem", { name: "Pro" });
    expect(within(pro).queryByText("Founding member price")).not.toBeInTheDocument();

    await user.click(screen.getByRole("radio", { name: /Annual/ }));
    expect(await within(pro).findByText("Founding member price")).toBeInTheDocument();
    // 490 × 60% = 294 a year, 24.50 a month.
    expect(within(pro).getByTestId("price-pro")).toHaveTextContent("$24.50");
    expect(within(pro).getByTestId("list-price-pro")).toHaveTextContent("$40.83");
    expect(within(pro).getByTestId("billing-pro")).toHaveTextContent("$294 billed yearly instead of $490");
    expect(within(pro).getByTestId("founding-pro")).toHaveTextContent("40% off for life");
    expect(within(card("Free")).queryByText("Founding member price")).not.toBeInTheDocument();

    await user.click(within(pro).getByRole("button", { name: "Choose Pro" }));
    await waitFor(() => expect(paddle.sessions).toHaveLength(1));
    expect(checkoutOptions(paddle.sessions[0]!)).toMatchObject({ discountId: FOUNDING_DISCOUNT_ID });
    expect(checkoutOptions(paddle.sessions[0]!)).not.toHaveProperty("discountCode");
  });

  it("a Discount Code replaces the founding-member price", async () => {
    const user = userEvent.setup();
    api.setFoundingOffer({ available: true });
    renderSignedIn("en", <PricingPlans />);
    await user.click(await screen.findByRole("radio", { name: /Annual/ }));
    await openCode(user);
    expect(screen.getByText("A Discount Code replaces the founding-member price.")).toBeInTheDocument();
    await user.type(screen.getByLabelText("Discount Code"), "ANNUALONLY");
    expect(within(card("Pro")).queryByText("Founding member price")).not.toBeInTheDocument();
    expect(within(card("Pro")).getByTestId("price-pro")).toHaveTextContent("$40.83");

    await user.click(within(card("Pro")).getByRole("button", { name: "Choose Pro" }));
    await waitFor(() => expect(paddle.sessions).toHaveLength(1));
    expect(checkoutOptions(paddle.sessions[0]!)).toMatchObject({ discountCode: "ANNUALONLY" });
    expect(checkoutOptions(paddle.sessions[0]!)).not.toHaveProperty("discountId");
  });

  it("no founding-member price when the offer is full, nor for a live Subscription", async () => {
    const user = userEvent.setup();
    renderSignedIn("en", <PricingPlans />);
    await user.click(await screen.findByRole("radio", { name: /Annual/ }));
    expect(within(card("Pro")).getByTestId("price-pro")).toHaveTextContent("$40.83");
    expect(screen.queryByText("Founding member price")).not.toBeInTheDocument();
  });

  it("a subscriber gets no Discount Code field", async () => {
    api.seed(EMAIL);
    api.setFoundingOffer({ available: true });
    api.setBilling(EMAIL, subscribedBilling("pro", "annual"));
    renderSignedIn("en", <PricingPlans />);
    expect(await within(await screen.findByRole("listitem", { name: "Pro" })).findByRole("button", { name: "Current Plan" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Have a Discount Code?" })).not.toBeInTheDocument();
    expect(screen.queryByText("Founding member price")).not.toBeInTheDocument();
  });

  it("the Plan page tells a founding member about the lifetime price", async () => {
    api.seed(EMAIL);
    api.setFoundingOffer({ available: true, member: true });
    api.setBilling(EMAIL, subscribedBilling("pro", "annual"));
    renderSignedIn("en", <PlanOverview />);
    expect(await screen.findByText("Founding member: 40% off your annual Plan for life.")).toBeInTheDocument();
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
      custom_data: { workspace_id: "ws_1", workspace_token: "v1.fake-ws_1" },
      customer: { id: "ctm_1" },
      discount_code: null,
      discount_id: null,
      locale: null,
      success_url: "https://app.example/vi/plan/?checkout=success",
    });
    expect(options).toEqual({
      items: [
        { priceId: "pri_agency_monthly", quantity: 1 },
        { priceId: "pri_extra_monthly", quantity: 2 },
      ],
      customer: { id: "ctm_1" },
      customData: { workspace_id: "ws_1", workspace_token: "v1.fake-ws_1" },
      settings: { displayMode: "overlay", successUrl: "https://app.example/vi/plan/?checkout=success", allowLogout: false },
    });
  });
});

describe("Regional Bands", () => {
  it("band A shows list prices and no regional note", async () => {
    renderSignedIn("en", <PricingPlans />);
    const pro = await screen.findByRole("listitem", { name: "Pro" });
    expect(within(pro).getByTestId("price-pro")).toHaveTextContent("$49");
    expect(screen.queryByTestId("regional-band")).not.toBeInTheDocument();
    expect(screen.queryByTestId("annual-only-starter")).not.toBeInTheDocument();
  });

  it("band C shows 50% off, Starter annual-only, and checks out the band's prices", async () => {
    const user = userEvent.setup();
    api.setPriceBand("C");
    renderSignedIn("en", <PricingPlans />);
    const note = await screen.findByTestId("regional-band");
    expect(note).toHaveTextContent("Regional prices for your Workspace");
    expect(note).toHaveTextContent("50% off");
    const pro = card("Pro");
    await waitFor(() => expect(within(pro).getByTestId("price-pro")).toHaveTextContent("$25"));
    // 750 + 1 x 50 per year for 11 WABAs; monthly: 75 base, 5 per extra WABA.
    expect(within(card("Agency")).getByTestId("price-agency")).toHaveTextContent("$75");
    expect(within(card("Agency")).getByText(/Each extra WABA costs \$5 per month, or \$3/)).toBeInTheDocument();

    // Monthly toggle: Starter still shows and sells its annual price ($100 / 12).
    const starter = card("Starter");
    expect(within(starter).getByTestId("annual-only-starter")).toHaveTextContent("Annual billing only in your region");
    expect(within(starter).getByTestId("billing-starter")).toHaveTextContent("$100 billed yearly");
    await user.click(within(starter).getByRole("button", { name: "Choose Starter" }));
    await waitFor(() => expect(paddle.sessions).toHaveLength(1));
    expect(api.checkouts).toEqual([{ plan: "starter", cycle: "annual", locale: "en" }]);
    expect(paddle.sessions[0]!.items).toEqual([{ price_id: "pri_starter_annual_c", quantity: 1 }]);

    await user.click(within(pro).getByRole("button", { name: "Choose Pro" }));
    await waitFor(() => expect(paddle.sessions).toHaveLength(2));
    expect(paddle.sessions[1]!.items).toEqual([{ price_id: "pri_pro_monthly_c", quantity: 1 }]);
  });

  it("band B is translated and switches a Subscription at the band's prices", async () => {
    const user = userEvent.setup();
    api.seed(EMAIL);
    api.setBilling(EMAIL, subscribedBilling("pro", "annual"));
    api.setPriceBand("B");
    renderSignedIn("vi", <PricingPlans />);
    const m = APP_MESSAGES.vi.pricing;
    const note = await screen.findByTestId("regional-band");
    expect(note).toHaveTextContent(m.regionalTitle);
    expect(note).toHaveTextContent("30%");
    // Annual Pro in band B: $340 a year.
    await waitFor(() => expect(within(card("Pro")).getByTestId("billing-pro")).toHaveTextContent("340"));
    await user.click(within(card("Starter")).getByRole("button", { name: /Starter/ }));
    await user.click(screen.getByRole("button", { name: m.confirm }));
    await waitFor(() => expect(api.planChanges).toEqual([{ plan: "starter", cycle: "annual" }]));
  });
});
