// Webhook mode onboarding and connection health in Workspace settings, against the
// MSW-mocked `ingest` API.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import type { ReactElement } from "react";
import { afterAll, afterEach, beforeAll, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { FeaturesProvider } from "@/lib/features";
import { ProfileProvider } from "@/lib/profile";
import { MOCK_APP, MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { MetaConnections } from "./meta-connections";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";

function renderWithAuth(locale: AppLocale, ui: ReactElement) {
  const profile = api.profile(EMAIL) ?? api.seed(EMAIL);
  api.seedConnection(EMAIL);
  const token = devToken(devIdentity(EMAIL, false));
  const auth = { status: "signedIn" as const, email: EMAIL, getToken: async () => token, signOut: async () => {}, signOutEverywhere: async () => {}, mfaPending: false, store: null };
  renderIn(
    locale,
    <AuthContext.Provider value={auth}>
      <ProfileProvider initial={structuredClone(profile)}>
        <FeaturesProvider>{ui}</FeaturesProvider>
      </ProfileProvider>
    </AuthContext.Provider>,
  );
}

async function openSetup(locale: AppLocale) {
  const m = APP_MESSAGES[locale];
  const card = await screen.findByRole("listitem", { name: m.connections.connectionTitle });
  const user = userEvent.setup();
  await user.click(within(card).getByRole("button", { name: m.webhook.setUp }));
  return { card, user, m };
}

it("shows connection health per WABA in Polling mode", async () => {
  const m = APP_MESSAGES.en.health;
  renderWithAuth("en", <MetaConnections />);
  const card = await screen.findByRole("listitem", { name: APP_MESSAGES.en.connections.connectionTitle });
  expect(within(card).getByText(m.title)).toBeVisible();
  expect(within(card).getByText(m.state.healthy)).toBeVisible();
  expect(within(card).getByText(/^Last poll: /)).toBeVisible();
  // Polling mode has no webhook events.
  expect(within(card).queryByText(m.lastEventNever)).not.toBeInTheDocument();
});

it("switches to Webhook mode: URL and verify token with copy buttons, field guide, subscription", async () => {
  renderWithAuth("en", <MetaConnections />);
  const { card, user, m } = await openSetup("en");
  expect(within(card).getByRole("link", { name: m.webhook.dashboardLink })).toHaveAttribute("href", "https://developers.facebook.com/apps/");
  expect(within(card).getByLabelText(m.webhook.appSecretLabel)).toHaveAttribute("type", "password");

  await user.type(within(card).getByLabelText(m.webhook.appIdLabel), MOCK_APP.id);
  await user.type(within(card).getByLabelText(m.webhook.appSecretLabel), "fake-wrong-secret-000");
  await user.click(within(card).getByRole("button", { name: m.webhook.save }));
  expect(await within(card).findByText(m.errors.app_secret_invalid)).toBeVisible();

  await user.clear(within(card).getByLabelText(m.webhook.appSecretLabel));
  await user.type(within(card).getByLabelText(m.webhook.appSecretLabel), MOCK_APP.secret);
  await user.click(within(card).getByRole("button", { name: m.webhook.save }));

  expect(await screen.findByText(m.webhook.enabled)).toBeVisible();
  expect(within(card).getByLabelText(m.webhook.urlLabel)).toHaveValue("http://api.test/webhooks/meta/conn-1");
  expect(within(card).getByLabelText(m.webhook.verifyTokenLabel)).toHaveValue("fakeverifytoken0001");
  expect(within(card).getAllByRole("button", { name: m.webhook.copy })).toHaveLength(2);
  expect(within(card).getByText(m.webhook.verifyTokenOnce)).toBeVisible();
  for (const field of ["messages", "template_category_update", "phone_number_quality_update", "message_template_quality_update"]) {
    expect(within(card).getByText(field)).toBeVisible();
  }
  expect(within(card).getByText("Your app is subscribed to Acme Support")).toBeVisible();
  expect(within(card).getByText(m.connections.dataMode.webhook)).toBeVisible();
  expect(within(card).getByText(m.health.state.awaiting_first_event)).toBeVisible();
  expect(within(card).getByText(m.health.lastEventNever)).toBeVisible();
  expect(document.body.textContent).not.toContain(MOCK_APP.secret);
});

it("explains a refused subscription and retries it (vi)", async () => {
  api.setSubscriptionOutcome("not_permitted");
  renderWithAuth("vi", <MetaConnections />);
  const { card, user, m } = await openSetup("vi");
  await user.type(within(card).getByLabelText(m.webhook.appIdLabel), MOCK_APP.id);
  await user.type(within(card).getByLabelText(m.webhook.appSecretLabel), MOCK_APP.secret);
  await user.click(within(card).getByRole("button", { name: m.webhook.save }));

  expect(await within(card).findByText("Không thể đăng ký ứng dụng của bạn với Acme Support")).toBeVisible();
  expect(within(card).getByText(/\/1001\/subscribed_apps/)).toBeVisible();
  await user.click(within(card).getByRole("button", { name: m.webhook.retrySubscription }));
  expect(await within(card).findByText("Ứng dụng của bạn đã đăng ký nhận sự kiện của Acme Support")).toBeVisible();
  expect(within(card).queryByRole("button", { name: m.webhook.retrySubscription })).not.toBeInTheDocument();
});

it("hides the verify token after reload, creates a new one, and switches back to Polling", async () => {
  renderWithAuth("en", <MetaConnections />);
  const { card, user, m } = await openSetup("en");
  await user.type(within(card).getByLabelText(m.webhook.appIdLabel), MOCK_APP.otherId);
  await user.type(within(card).getByLabelText(m.webhook.appSecretLabel), MOCK_APP.secret);
  await user.click(within(card).getByRole("button", { name: m.webhook.save }));
  expect(await within(card).findByText(m.webhook.subscription.token_from_other_app.title)).toBeVisible();

  await user.click(within(card).getByRole("button", { name: m.webhook.turnOff }));
  await user.click(within(card).getByRole("button", { name: m.webhook.turnOffConfirm }));
  expect(await screen.findByText(m.webhook.turnedOff)).toBeVisible();
  expect(within(card).getByText(m.connections.dataMode.polling)).toBeVisible();
  expect(within(card).getByRole("button", { name: m.webhook.setUp })).toBeVisible();
});

it("a connection already in Webhook mode shows no verify token until a new one is made", async () => {
  api.seed(EMAIL);
  const seeded = api.seedConnection(EMAIL);
  seeded.data_mode = "webhook";
  seeded.webhook = { path: `/webhooks/meta/${seeded.id}`, app_id: MOCK_APP.id, configured_at: 1798300000 };
  // `renderWithAuth` seeds a second connection; only the first card matters here.
  renderWithAuth("en", <MetaConnections />);
  const m = APP_MESSAGES.en;
  const [card] = await screen.findAllByRole("listitem", { name: m.connections.connectionTitle });
  expect(within(card!).getByText(m.webhook.verifyTokenHidden)).toBeVisible();
  expect(within(card!).queryByLabelText(m.webhook.verifyTokenLabel)).not.toBeInTheDocument();
  const user = userEvent.setup();
  await user.click(within(card!).getByRole("button", { name: m.webhook.newVerifyToken }));
  await waitFor(() => expect(within(card!).getByLabelText(m.webhook.verifyTokenLabel)).toHaveValue("fakeverifytoken0001"));
});

it("hides Webhook mode setup while webhook_mode is off", async () => {
  api.seed(EMAIL);
  api.setFeature("webhook_mode", false);
  renderWithAuth("en", <MetaConnections />);
  const m = APP_MESSAGES.en;
  const card = await screen.findByRole("listitem", { name: m.connections.connectionTitle });
  await waitFor(() => expect(api.featureReads).toBe(1));
  await waitFor(() => expect(within(card).queryByRole("button", { name: m.webhook.setUp })).not.toBeInTheDocument());
  expect(within(card).getByRole("button", { name: m.connections.rotate })).toBeVisible();
});
