// Daily Budgets (ticket 32) on the settings page against the MSW-mocked
// `spend` API: Workspace and WABA Budget rows, set/clear, validation,
// read-only for non-owners, retry on load failure and Vietnamese.
import { APP_MESSAGES, formatCurrency, type AppLocale } from "@waba/i18n";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { BudgetSettings } from "./budget-settings";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";

function renderWith(locale: AppLocale = "en") {
  if (!api.profile(EMAIL)) api.seed(EMAIL);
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
      <BudgetSettings />
    </AuthContext.Provider>,
  );
}

describe("BudgetSettings", () => {
  it("sets the Workspace Budget and a WABA Budget, then removes the Workspace one", async () => {
    api.seed(EMAIL);
    api.seedConnection(EMAIL);
    const m = APP_MESSAGES.en.budgetSettings;
    renderWith();
    const workspace = await screen.findByRole("form", { name: m.workspaceLabel });
    const waba = screen.getByRole("form", { name: m.wabaLabel.replace("{waba}", "Acme Support") });
    expect(within(workspace).getByText(m.placeholder)).toBeInTheDocument();
    expect(within(waba).getByText(m.placeholder)).toBeInTheDocument();

    const user = userEvent.setup();
    await user.type(within(workspace).getByLabelText(m.workspaceLabel), "100");
    await user.click(within(workspace).getByRole("button", { name: m.save }));
    expect(await within(workspace).findByText(m.saved)).toBeInTheDocument();
    expect(within(workspace).getByText(formatCurrency("en", 100, "USD"))).toBeInTheDocument();
    expect(within(workspace).getByRole("button", { name: m.clear })).toBeInTheDocument();

    await user.type(within(waba).getByLabelText(m.wabaLabel.replace("{waba}", "Acme Support")), "250.5");
    await user.click(within(waba).getByRole("button", { name: m.save }));
    expect(await within(waba).findByText(m.saved)).toBeInTheDocument();
    expect(within(waba).getByText(formatCurrency("en", 250.5, "USD"))).toBeInTheDocument();

    await user.click(within(workspace).getByRole("button", { name: m.clear }));
    expect(await within(workspace).findByText(m.cleared)).toBeInTheDocument();
    expect(within(workspace).queryByRole("button", { name: m.clear })).not.toBeInTheDocument();
    expect(within(workspace).getByText(m.placeholder)).toBeInTheDocument();
  });

  it("refuses an invalid amount with the error text", async () => {
    api.seed(EMAIL);
    const m = APP_MESSAGES.en.budgetSettings;
    renderWith();
    const workspace = await screen.findByRole("form", { name: m.workspaceLabel });
    const user = userEvent.setup();
    await user.type(within(workspace).getByLabelText(m.workspaceLabel), "0");
    await user.click(within(workspace).getByRole("button", { name: m.save }));
    const alerts = await within(workspace).findAllByRole("alert");
    const text = alerts.map((a) => a.textContent ?? "").join(" ");
    expect(text).toContain(m.saveFailed);
    expect(text).toContain(APP_MESSAGES.en.errors.invalid_budget_amount);
  });

  it("is read-only for a Member who is not the owner", async () => {
    api.seed(EMAIL);
    (api.profile(EMAIL)!.member as unknown as { role: string }).role = "member";
    const m = APP_MESSAGES.en.budgetSettings;
    renderWith();
    expect(await screen.findByText(m.readOnly)).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: m.workspaceLabel })).toBeDisabled();
    expect(screen.queryByRole("button", { name: m.save })).not.toBeInTheDocument();
  });

  it("shows a load error and recovers on retry", async () => {
    api.seed(EMAIL);
    api.failSpend(500, "generic");
    const m = APP_MESSAGES.en.budgetSettings;
    renderWith();
    expect(await screen.findByText(m.loadFailed)).toBeInTheDocument();
    api.failSpend(null);
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: m.retry }));
    expect(await screen.findByRole("form", { name: m.workspaceLabel })).toBeInTheDocument();
  });

  it("speaks Vietnamese", async () => {
    api.seed(EMAIL);
    api.seedConnection(EMAIL);
    const m = APP_MESSAGES.vi.budgetSettings;
    renderWith("vi");
    expect(screen.getByRole("heading", { name: m.title })).toBeInTheDocument();
    expect(await screen.findByRole("form", { name: m.workspaceLabel })).toBeInTheDocument();
    expect(
      screen.getByRole("form", { name: m.wabaLabel.replace("{waba}", "Acme Support") }),
    ).toBeInTheDocument();
  });
});
