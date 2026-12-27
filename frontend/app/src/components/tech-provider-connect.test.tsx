// Tech Provider Data Mode (Meta Embedded Signup) in the connect form and the settings
// card, against the MSW-mocked `ingest` API. The Facebook JS SDK flow is replaced.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import type { ReactElement } from "react";
import { afterAll, afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { runEmbeddedSignup, type SignupOutcome } from "@/lib/embedded-signup";
import { FeaturesProvider } from "@/lib/features";
import { ProfileProvider } from "@/lib/profile";
import { MOCK_SIGNUP, MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { ConnectWabaForm } from "./connect-waba";
import { MetaConnections } from "./meta-connections";

vi.mock("@/lib/config", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/config")>();
  return { ...actual, config: { ...actual.config, metaSignup: { appId: "5001", configId: "7001" } } };
});
vi.mock("@/lib/embedded-signup", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/embedded-signup")>()),
  runEmbeddedSignup: vi.fn(),
}));

const signup = vi.mocked(runEmbeddedSignup);
const FINISHED: SignupOutcome = {
  status: "finished",
  code: MOCK_SIGNUP.code,
  wabaId: MOCK_SIGNUP.wabaId,
  phoneNumberId: MOCK_SIGNUP.phoneNumberId,
};

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
beforeEach(() => signup.mockReset());
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";

function renderWithAuth(locale: AppLocale, ui: ReactElement) {
  const profile = api.profile(EMAIL) ?? api.seed(EMAIL);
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

it("hides one-click signup while the tech_provider flag is off", async () => {
  const m = APP_MESSAGES.en;
  renderWithAuth("en", <ConnectWabaForm />);
  expect(await screen.findByText(m.connections.setupQuestion)).toBeVisible();
  // Give the flags time to load, then check.
  await new Promise((r) => setTimeout(r, 50));
  expect(screen.queryByRole("button", { name: m.techProvider.start })).not.toBeInTheDocument();
});

it("connects the WABA shared in Meta's signup", async () => {
  api.setFeature("tech_provider", true);
  signup.mockResolvedValue(FINISHED);
  const onConnected = vi.fn();
  const m = APP_MESSAGES.en;
  renderWithAuth("en", <ConnectWabaForm onConnected={onConnected} />);

  await userEvent.setup().click(await screen.findByRole("button", { name: m.techProvider.start }));

  expect(await screen.findByText(m.connections.connectedTitle)).toBeVisible();
  expect(screen.getByText("Acme Support")).toBeVisible();
  // A Tech Provider token never comes back, so no "can also send" warning either.
  expect(screen.queryByText(m.connections.notReadOnlyTitle)).not.toBeInTheDocument();
  expect(onConnected).toHaveBeenCalledWith(expect.objectContaining({ data_mode: "tech_provider", token_last4: null }));
  const [connection] = [...api.connections.values()].flat();
  expect(connection?.data_mode).toBe("tech_provider");
});

it("says so when the user closes Meta's window, and shows API errors", async () => {
  api.setFeature("tech_provider", true);
  signup.mockResolvedValueOnce({ status: "cancelled" });
  const m = APP_MESSAGES["pt-BR"];
  renderWithAuth("pt-BR", <ConnectWabaForm />);
  const user = userEvent.setup();

  await user.click(await screen.findByRole("button", { name: m.techProvider.start }));
  expect(await screen.findByText(m.techProvider.cancelled)).toBeVisible();

  signup.mockResolvedValueOnce({ ...FINISHED, code: "expired-code" } as SignupOutcome);
  await user.click(screen.getByRole("button", { name: m.techProvider.start }));
  expect(await screen.findByRole("alert")).toHaveTextContent(m.errors.signup_code_invalid);
});

it("a Tech Provider connection has no token rotation and can retry the subscription", async () => {
  api.setFeature("tech_provider", true);
  api.setSubscriptionOutcome("not_permitted");
  signup.mockResolvedValue(FINISHED);
  const m = APP_MESSAGES.vi;
  renderWithAuth("vi", <MetaConnections />);
  const user = userEvent.setup();

  await user.click(await screen.findByRole("button", { name: m.connections.add }));
  await user.click(await screen.findByRole("button", { name: m.techProvider.start }));
  const card = await screen.findByRole("listitem", { name: m.connections.connectionTitle });

  expect(within(card).getByText(m.connections.dataMode.tech_provider)).toBeVisible();
  expect(within(card).queryByRole("button", { name: m.connections.rotate })).not.toBeInTheDocument();
  expect(within(card).queryByRole("button", { name: m.webhook.setUp })).not.toBeInTheDocument();
  expect(within(card).getByText(m.techProvider.notSubscribedBody)).toBeVisible();

  await user.click(within(card).getByRole("button", { name: m.techProvider.retry }));
  await waitFor(() => expect(within(card).queryByText(m.techProvider.notSubscribedBody)).not.toBeInTheDocument());
});
