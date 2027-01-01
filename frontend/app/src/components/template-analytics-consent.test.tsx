// Per-template analytics consent (ticket 38): the permanent opt-in is shown
// only after an explicit checkbox confirmation; confirming records the
// consent (who/when) through the `templates` API.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import type { ReactElement } from "react";
import { afterAll, afterEach, beforeAll, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { FeaturesProvider } from "@/lib/features";
import { ProfileProvider } from "@/lib/profile";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { TemplateAnalyticsConsent } from "./template-analytics-consent";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";

function renderWith(ui: ReactElement, locale: AppLocale = "en", role: "owner" | "member" = "owner") {
  if (!api.profile(EMAIL)) api.seed(EMAIL);
  api.seedConnection(EMAIL);
  api.profile(EMAIL)!.member.role = role;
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
      <ProfileProvider initial={api.profile(EMAIL)!}>
        <FeaturesProvider>{ui}</FeaturesProvider>
      </ProfileProvider>
    </AuthContext.Provider>,
  );
}

it("shows the permanent opt-in only after asking, then records the consent", async () => {
  const t = APP_MESSAGES.en.templateAnalytics;
  renderWith(<TemplateAnalyticsConsent />);
  const user = userEvent.setup();
  expect(await screen.findByText("Acme Support")).toBeVisible();
  expect(screen.queryByText(t.consentPermanent)).not.toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: t.enable }));
  expect(screen.getByText(t.consentPermanent)).toBeVisible();
  expect(screen.getByText(t.consentBody)).toBeVisible();
  const confirm = screen.getByRole("button", { name: t.confirm });
  expect(confirm).toBeDisabled();

  await user.click(screen.getByLabelText(t.consentCheckbox));
  expect(confirm).toBeEnabled();
  await user.click(confirm);

  expect(await screen.findByText(new RegExp(EMAIL))).toBeVisible();
  const ws = api.profile(EMAIL)!.workspace.id;
  await waitFor(() =>
    expect(api.analyticsConsents.get(ws)).toEqual([
      expect.objectContaining({
        waba_id: "1001",
        connection_id: expect.any(String),
        consented_by_email: EMAIL,
      }),
    ]),
  );
  expect(screen.queryByRole("button", { name: t.enable })).not.toBeInTheDocument();
});

it("hides the Enable control from members (the API answers 403 to them)", async () => {
  const t = APP_MESSAGES.en.templateAnalytics;
  renderWith(<TemplateAnalyticsConsent />, "en", "member");
  expect(await screen.findByText("Acme Support")).toBeVisible();
  expect(screen.queryByRole("button", { name: t.enable })).not.toBeInTheDocument();
});

it("explains the permanent opt-in in the UI locale (pt-BR)", async () => {
  const t = APP_MESSAGES["pt-BR"].templateAnalytics;
  renderWith(<TemplateAnalyticsConsent />, "pt-BR");
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: t.enable }));
  expect(screen.getByText(t.consentPermanent)).toBeVisible();
  expect(screen.getByText(t.consentCheckbox)).toBeVisible();
});
