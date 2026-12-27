// Plan badge, trial banner and the Plan page against the MSW-mocked billing API.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import type { ReactElement } from "react";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { ProfileProvider } from "@/lib/profile";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { BillingProvider } from "@/lib/billing";
import { endedTrialBilling, MockApi, planBilling, trialBilling } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { AppShell } from "./app-shell";
import { PlanOverview } from "./plan-overview";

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

const shell = (locale: AppLocale) => {
  const m = APP_MESSAGES[locale];
  renderSignedIn(
    locale,
    <AppShell>
      <h1>{m.dashboard.title}</h1>
    </AppShell>,
  );
};

describe("trial banner", () => {
  it("shows the remaining days of the Pro trial, its end date and a link to compare Plans", async () => {
    shell("en");
    // ("14 days left in your Pro trial"; the logical-CSS lint rejects the literal word followed by a space.)
    const banner = await screen.findByRole("region", { name: /^14 days \w+ in your Pro trial$/ });
    // Trial started 2026-12-26, ends 14 days later.
    expect(banner).toHaveTextContent("The trial ends on Jan 9, 2027. Monitoring and Alerts continue afterwards on Free.");
    expect(within(banner).getByRole("link", { name: "Compare Plans" })).toHaveAttribute(
      "href",
      "/plan/pricing",
    );
  });

  it("uses the singular for the last full day and links the pricing of the locale", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, (id) => trialBilling(id, 1));
    shell("es-419");
    const banner = await screen.findByRole("region", { name: "Queda 1 día de tu prueba de Pro" });
    expect(within(banner).getByRole("link", { name: "Comparar planes" })).toHaveAttribute(
      "href",
      "/plan/pricing",
    );
  });

  it("uses the localized Plan name in zh-CN", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, (id) => trialBilling(id, 3));
    shell("zh-CN");
    expect(await screen.findByRole("region", { name: "专业版试用还剩 3 天" })).toBeInTheDocument();
  });

  it("has no banner once the trial ended", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, endedTrialBilling);
    shell("en");
    await waitFor(() => expect(screen.queryByRole("status")).not.toBeInTheDocument());
    expect(screen.queryByRole("region", { name: /trial/ })).not.toBeInTheDocument();
  });

  it("a billing failure never blocks the app: no banner, the page still renders", async () => {
    api.seed(EMAIL);
    api.failBilling(500);
    shell("en");
    expect(screen.getByRole("heading", { level: 1, name: "Dashboard" })).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("status")).not.toBeInTheDocument());
    expect(screen.queryByRole("region", { name: /trial/ })).not.toBeInTheDocument();
  });
});

describe("Plan page", () => {
  it("shows the trial, usage against the Pro limits and the included features", async () => {
    renderSignedIn("en", <PlanOverview />);
    expect(await screen.findByText(/You are on a Pro trial until Jan 9, 2027/)).toBeInTheDocument();
    expect(screen.getByRole("meter", { name: "WABAs" })).toHaveAccessibleDescription("0 of 3");
    expect(screen.getByRole("meter", { name: "Monitored Estimated Spend" })).toHaveAccessibleDescription(
      "$0.00 of $10,000.00",
    );
    expect(screen.getByRole("meter", { name: "Members" })).toHaveAccessibleDescription("1 of 3");
    expect(screen.getByText("365 days")).toBeInTheDocument();
    expect(screen.getByText("BSP Reconciliation")).toBeInTheDocument();
    expect(screen.queryByText("Your usage is above what your Plan includes")).not.toBeInTheDocument();
  });

  it("confirms a returned checkout once, then removes `checkout` from the address", async () => {
    window.history.replaceState(null, "", "/en/plan/?checkout=success&tab=x#top");
    renderSignedIn("en", <PlanOverview />);
    expect(await screen.findByText(APP_MESSAGES.en.plan.checkoutSuccessTitle)).toBeInTheDocument();
    expect(window.location.pathname + window.location.search + window.location.hash).toBe("/en/plan/?tab=x#top");
    window.history.replaceState(null, "", "/");
  });

  it("after the trial says the Workspace is on Free and monitoring continues", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, endedTrialBilling);
    renderSignedIn("en", <PlanOverview />);
    expect(
      await screen.findByText(
        "Your Pro trial ended on Jan 9, 2027. Your Workspace is now on Free; monitoring and Alerts continue.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("Not included in your Plan")).toBeInTheDocument();
    expect(screen.queryByText("BSP Reconciliation")).not.toBeInTheDocument();
  });

  it("over a limit: an upgrade prompt that says nothing is paused, per Entitlement", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, (id) => {
      const billing = endedTrialBilling(id);
      return {
        ...billing,
        usage: { ...billing.usage, wabas: 2, monitored_spend_usd: 412.5 },
        over_limit: { ...billing.over_limit, wabas: true, monitored_spend_usd: true },
        any_over_limit: true,
      };
    });
    renderSignedIn("en", <PlanOverview />);
    const prompt = await screen.findByRole("region", { name: "Your usage is above what your Plan includes" });
    expect(prompt).toHaveTextContent("monitoring and Alerts continue as usual");
    expect(within(prompt).getByText("WABAs: 2 of 1")).toBeInTheDocument();
    expect(within(prompt).getByText("Monitored Estimated Spend: $412.50 of $300.00")).toBeInTheDocument();
    expect(within(prompt).queryByText(/Members/)).not.toBeInTheDocument();
    expect(within(prompt).getByRole("link", { name: "Upgrade" })).toHaveAttribute(
      "href",
      "/plan/pricing",
    );
    expect(screen.getAllByText("Over the limit")).toHaveLength(2);
  });

  it("an unlimited Entitlement shows usage without a meter", async () => {
    api.seed(EMAIL);
    api.setBilling(EMAIL, (id) => {
      const billing = planBilling(id, "agency");
      return { ...billing, usage: { ...billing.usage, phone_numbers: 42 } };
    });
    renderSignedIn("en", <PlanOverview />);
    expect(await screen.findByText("42 used")).toBeInTheDocument();
    expect(screen.getByText("Unlimited")).toBeInTheDocument();
    expect(screen.queryByRole("meter", { name: "Phone Numbers" })).not.toBeInTheDocument();
    expect(screen.getByRole("meter", { name: "WABAs" })).toHaveAccessibleDescription("0 of 10");
  });

  it("shows a translated error with retry when billing cannot be loaded", async () => {
    api.seed(EMAIL);
    api.failBilling(500);
    renderSignedIn("pt-BR", <PlanOverview />);
    const m = APP_MESSAGES["pt-BR"];
    expect(await screen.findByRole("alert")).toHaveTextContent(m.plan.loadFailed);
    api.failBilling(null);
    await userEvent.setup().click(screen.getByRole("button", { name: m.errors.retry }));
    expect(await screen.findByText(m.plan.featuresTitle)).toBeInTheDocument();
  });
});
