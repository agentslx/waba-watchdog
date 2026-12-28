// Connecting a WABA (onboarding wizard step) and managing Meta App Connections
// (Workspace settings) against the MSW-mocked API.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import type { ReactElement } from "react";
import { afterAll, afterEach, beforeAll, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { FeaturesProvider, UnlessFeatureOff } from "@/lib/features";
import { ProfileProvider } from "@/lib/profile";
import { META_TOKENS, MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { router } from "../../test/router";
import { ConnectWabaForm } from "./connect-waba";
import { MetaConnections } from "./meta-connections";
import { OnboardingPanel } from "./onboarding-panel";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";

function renderWithAuth(locale: AppLocale, ui: ReactElement, onboarded = true) {
  const profile = api.profile(EMAIL) ?? api.seed(EMAIL, { onboarded });
  const token = devToken(devIdentity(EMAIL, false));
  const auth = { status: "signedIn" as const, email: EMAIL, getToken: async () => token, signOut: async () => {}, signOutEverywhere: async () => {}, mfaPending: false, store: null };
  renderIn(
    locale,
    <AuthContext.Provider value={auth}>
      <ProfileProvider initial={structuredClone(profile)}>{ui}</ProfileProvider>
    </AuthContext.Provider>,
  );
}

it("asks BSP or not, then shows the token guidance with the read-only permission", async () => {
  const m = APP_MESSAGES.en.connections;
  renderWithAuth("en", <ConnectWabaForm />);
  expect(screen.queryByLabelText(m.tokenLabel)).not.toBeInTheDocument();

  const user = userEvent.setup();
  await user.click(screen.getByLabelText(m.setup.bsp));
  expect(screen.getByText(m.adviceTitle)).toBeVisible();
  expect(screen.queryByText(m.adviceWebhookLater)).not.toBeInTheDocument();
  expect(screen.getByRole("heading", { name: m.guideTitle })).toBeVisible();
  expect(screen.getByText(/only the whatsapp_business_management permission/)).toBeVisible();
  expect(screen.getByRole("link", { name: m.guideLink })).toHaveAttribute("href", "https://business.facebook.com/settings/system-users");

  await user.click(screen.getByLabelText(m.setup.direct));
  expect(screen.getByText(m.adviceWebhookLater)).toBeVisible();
});

it("connects with a token and lists the discovered WABA, Phone Numbers and Templates (vi)", async () => {
  const m = APP_MESSAGES.vi.connections;
  renderWithAuth("vi", <ConnectWabaForm />);
  const user = userEvent.setup();
  await user.click(screen.getByLabelText(m.setup.bsp));
  const field = screen.getByLabelText(m.tokenLabel);
  expect(field).toHaveAttribute("type", "password");
  await user.type(field, META_TOKENS.readOnly);
  await user.click(screen.getByRole("button", { name: m.connect }));

  expect(await screen.findByText(m.connectedTitle)).toBeVisible();
  expect(screen.getByText("Acme Support")).toBeVisible();
  expect(screen.getByText("+1 555-0100")).toBeVisible();
  expect(screen.getByText("3 mẫu tin nhắn")).toBeVisible();
  expect(screen.getByText(m.quality.GREEN)).toBeVisible();
  expect(screen.queryByText(m.notReadOnlyTitle)).not.toBeInTheDocument();
  expect(api.connections.get(api.profile(EMAIL)!.workspace.id)).toHaveLength(1);
});

it("shows Meta's refusal next to the token, and asks for a WABA ID when Meta lists none", async () => {
  const m = APP_MESSAGES.en;
  renderWithAuth("en", <ConnectWabaForm />);
  const user = userEvent.setup();
  await user.click(screen.getByLabelText(m.connections.setup.unsure));
  const field = screen.getByLabelText(m.connections.tokenLabel);
  await user.type(field, "EAAWrongToken");
  await user.click(screen.getByRole("button", { name: m.connections.connect }));
  expect(await screen.findByText(m.errors.token_invalid)).toBeVisible();
  expect(field).toHaveAttribute("aria-invalid", "true");

  await user.clear(field);
  await user.type(field, META_TOKENS.noTargets);
  await user.click(screen.getByRole("button", { name: m.connections.connect }));
  const wabaId = await screen.findByLabelText(m.connections.wabaIdLabel);
  expect(screen.getByText(m.errors.waba_id_required)).toBeVisible();
  await user.type(wabaId, "1002");
  await user.click(screen.getByRole("button", { name: m.connections.connect }));
  expect(await screen.findByText("Acme Brasil")).toBeVisible();
});

it("rejects a WABA another Workspace monitors and warns about a token that can send", async () => {
  const m = APP_MESSAGES.en;
  renderWithAuth("en", <ConnectWabaForm />);
  const user = userEvent.setup();
  await user.click(screen.getByLabelText(m.connections.setup.bsp));
  const field = screen.getByLabelText(m.connections.tokenLabel);
  await user.type(field, META_TOKENS.taken);
  await user.click(screen.getByRole("button", { name: m.connections.connect }));
  expect(await screen.findByRole("alert")).toHaveTextContent(m.errors.waba_already_connected);

  await user.clear(field);
  await user.type(field, META_TOKENS.messaging);
  await user.click(screen.getByRole("button", { name: m.connections.connect }));
  expect(await screen.findByText(m.connections.notReadOnlyTitle)).toBeVisible();
});

it("onboarding: connect, then the Workspace Currency starts at the WABA's Meta currency", async () => {
  const m = APP_MESSAGES.en;
  const token = devToken(devIdentity(EMAIL, false));
  api.seed(EMAIL, { onboarded: false });
  const auth = { status: "signedIn" as const, email: EMAIL, getToken: async () => token, signOut: async () => {}, signOutEverywhere: async () => {}, mfaPending: false, store: null };
  renderIn("en", <AuthContext.Provider value={auth}><OnboardingPanel /></AuthContext.Provider>);

  expect(await screen.findByText("Step 1 of 2")).toBeVisible();
  expect(screen.getByRole("heading", { name: m.onboarding.connectTitle })).toBeVisible();
  const user = userEvent.setup();
  await user.click(screen.getByLabelText(m.connections.setup.bsp));
  await user.type(screen.getByLabelText(m.connections.tokenLabel), META_TOKENS.readOnly);
  await user.click(screen.getByRole("button", { name: m.connections.connect }));
  await user.click(await screen.findByRole("button", { name: m.onboarding.continue }));

  expect(screen.getByText("Step 2 of 2")).toBeVisible();
  expect(screen.getByLabelText(m.workspaceSettings.currencyLabel)).toHaveValue("EUR");
  expect(screen.getByText(m.workspaceSettings.currencyFromWaba)).toBeVisible();
  await user.click(screen.getByRole("button", { name: m.workspaceSettings.submitOnboarding }));
  await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/", { locale: "en" }));
  expect(api.profile(EMAIL)!.workspace).toMatchObject({ currency: "EUR", onboarding_completed: true });
});

it("onboarding can be finished without connecting", async () => {
  const m = APP_MESSAGES.en;
  const token = devToken(devIdentity(EMAIL, false));
  api.seed(EMAIL, { onboarded: false });
  const auth = { status: "signedIn" as const, email: EMAIL, getToken: async () => token, signOut: async () => {}, signOutEverywhere: async () => {}, mfaPending: false, store: null };
  renderIn("en", <AuthContext.Provider value={auth}><OnboardingPanel /></AuthContext.Provider>);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: m.onboarding.skip }));
  expect(screen.getByLabelText(m.workspaceSettings.currencyLabel)).toHaveValue("USD");
});

it("onboarding: with waba_connections off there is no connect step, only the settings (vi)", async () => {
  const m = APP_MESSAGES.vi;
  api.setFeature("waba_connections", false);
  const token = devToken(devIdentity(EMAIL, false));
  api.seed(EMAIL, { onboarded: false });
  const auth = { status: "signedIn" as const, email: EMAIL, getToken: async () => token, signOut: async () => {}, signOutEverywhere: async () => {}, mfaPending: false, store: null };
  renderIn("vi", <AuthContext.Provider value={auth}><OnboardingPanel /></AuthContext.Provider>);

  expect(await screen.findByRole("heading", { name: m.onboarding.settingsTitle })).toBeVisible();
  expect(screen.getByText(m.onboarding.descriptionSettingsOnly)).toBeVisible();
  expect(screen.queryByText(m.onboarding.description)).not.toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: m.onboarding.connectTitle })).not.toBeInTheDocument();
  expect(screen.queryByLabelText(m.connections.setup.bsp)).not.toBeInTheDocument();
  const stepOf = (current: number, total: number) =>
    m.onboarding.stepOf.replace("{current}", String(current)).replace("{total}", String(total));
  expect(screen.queryByText(stepOf(1, 2))).not.toBeInTheDocument();
  expect(screen.queryByText(stepOf(1, 1))).not.toBeInTheDocument();
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: m.workspaceSettings.submitOnboarding }));
  await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/", { locale: "vi" }));
  expect(api.profile(EMAIL)!.workspace.onboarding_completed).toBe(true);
});

it("settings: the connections section shows by default and hides with waba_connections off", async () => {
  const m = APP_MESSAGES.en.connections;
  const settingsSection = (
    <FeaturesProvider>
      <UnlessFeatureOff name="waba_connections">
        <MetaConnections />
      </UnlessFeatureOff>
    </FeaturesProvider>
  );
  renderWithAuth("en", settingsSection);
  expect(await screen.findByRole("region", { name: m.sectionTitle })).toBeVisible();
  expect(await screen.findByText(m.empty)).toBeVisible();
});

it("settings: no connections section while waba_connections is off", async () => {
  const m = APP_MESSAGES.en.connections;
  api.setFeature("waba_connections", false);
  renderWithAuth(
    "en",
    <FeaturesProvider>
      <UnlessFeatureOff name="waba_connections">
        <MetaConnections />
      </UnlessFeatureOff>
    </FeaturesProvider>,
  );
  await waitFor(() => expect(api.featureReads).toBe(1));
  await waitFor(() => expect(screen.queryByRole("region", { name: m.sectionTitle })).not.toBeInTheDocument());
});

it("settings: rotates a token (last 4 only) and removes the connection", async () => {
  const m = APP_MESSAGES.en.connections;
  api.seed(EMAIL);
  api.seedConnection(EMAIL);
  renderWithAuth("en", <MetaConnections />);
  const card = await screen.findByRole("listitem", { name: m.connectionTitle });
  expect(within(card).getByText("Token ending in 0001")).toBeVisible();
  expect(within(card).getByText(m.dataMode.polling)).toBeVisible();

  const user = userEvent.setup();
  await user.click(within(card).getByRole("button", { name: m.rotate }));
  await user.type(within(card).getByLabelText(m.newTokenLabel), "EAAWrongToken");
  await user.click(within(card).getByRole("button", { name: m.saveToken }));
  expect(await within(card).findByText(APP_MESSAGES.en.errors.token_invalid)).toBeVisible();
  await user.clear(within(card).getByLabelText(m.newTokenLabel));
  await user.type(within(card).getByLabelText(m.newTokenLabel), META_TOKENS.readOnly2);
  await user.click(within(card).getByRole("button", { name: m.saveToken }));
  expect(await screen.findByText(m.rotated)).toBeVisible();
  expect(within(card).getByText("Token ending in 0002")).toBeVisible();
  expect(document.body.textContent).not.toContain(META_TOKENS.readOnly2);

  await user.click(within(card).getByRole("button", { name: m.remove }));
  expect(within(card).getByText(m.removeConfirmTitle)).toBeVisible();
  await user.click(within(card).getByRole("button", { name: m.removeConfirm }));
  expect(await screen.findByText(m.removed)).toBeVisible();
  expect(screen.getByText(m.empty)).toBeVisible();
  expect(api.connections.get(api.profile(EMAIL)!.workspace.id)).toEqual([]);
});

it("settings: each Phone Number shows its Quality Rating, since when and when it was last checked", async () => {
  const m = APP_MESSAGES.en.connections;
  api.seed(EMAIL);
  api.seedConnection(EMAIL);
  renderWithAuth(
    "en",
    <FeaturesProvider>
      <MetaConnections />
    </FeaturesProvider>,
  );
  const row = (await screen.findByText("+1 555-0101")).closest("li")!;
  expect(row).toHaveAttribute("id", "phone-2002");
  expect(row).toHaveTextContent(m.quality.YELLOW);
  expect(row).toHaveTextContent(/Rating since .*2026/);
  expect(row).toHaveTextContent(/Checked .*2026/);
});

it("settings: the quality check times hide while quality_monitoring is off (vi)", async () => {
  const m = APP_MESSAGES.vi.connections;
  api.seed(EMAIL);
  api.seedConnection(EMAIL);
  api.setFeature("quality_monitoring", false);
  renderWithAuth(
    "vi",
    <FeaturesProvider>
      <MetaConnections />
    </FeaturesProvider>,
  );
  await waitFor(() => expect(api.featureReads).toBe(1));
  const row = (await screen.findByText("+1 555-0101")).closest("li")!;
  await waitFor(() => expect(row).not.toHaveTextContent(/Kiểm tra lúc/));
  expect(row).toHaveTextContent(m.quality.YELLOW);
});
