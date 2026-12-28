// Alert Channels (ticket 25) against the MSW-mocked `alerts` API: the owner email first,
// adding Slack (masked webhook), email and Telegram (link flow) Channels, routing and
// language, edit, remove, "Send test" (delivered, failed, cooldown) and the flags.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { FeaturesProvider } from "@/lib/features";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { AlertChannels, ChannelsLink } from "./alert-channels";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";
const m = APP_MESSAGES.en.alertChannels;
const SLACK_URL = "https://hooks.slack.com/services/T000/B000/abcdWXYZ";

function renderWith(locale: AppLocale = "en", ui = <AlertChannels pollMs={20} />) {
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
      <FeaturesProvider>{ui}</FeaturesProvider>
    </AuthContext.Provider>,
  );
}

const list = () => screen.findByRole("list", { name: m.listLabel });

// Many typed steps per test: a longer budget than the default 5 s on a loaded machine.
describe("AlertChannels", { timeout: 30_000 }, () => {
  it("lists the owner email first, not removable", async () => {
    renderWith();
    const items = within(await list()).getAllByRole("listitem");
    expect(items).toHaveLength(1);
    expect(items[0]).toHaveTextContent(m.ownerName);
    expect(items[0]).toHaveTextContent(EMAIL);
    expect(items[0]).toHaveTextContent(m.routingAll);
    expect(within(items[0]!).queryByRole("button", { name: new RegExp(m.remove) })).not.toBeInTheDocument();
  });

  it("adds a Slack Channel with chosen Alert types and language, masked", async () => {
    renderWith();
    const user = userEvent.setup();
    await list();
    await user.click(screen.getByRole("button", { name: m.add }));
    const form = screen.getByRole("form", { name: m.addTitle });
    await user.type(within(form).getByLabelText(m.name), "#ops-alerts");
    await user.type(within(form).getByLabelText(m.webhookUrl), "https://example.com/hook");
    await user.click(within(form).getByLabelText(m.allTypes));
    await user.click(within(form).getByLabelText(APP_MESSAGES.en.alerts.types.reclassification_impending));
    await user.selectOptions(within(form).getByLabelText(m.language), "vi");
    await user.click(within(form).getByRole("button", { name: m.save }));
    expect(await within(form).findByText(APP_MESSAGES.en.errors.invalid_webhook_url)).toBeInTheDocument();

    await user.clear(within(form).getByLabelText(m.webhookUrl));
    await user.type(within(form).getByLabelText(m.webhookUrl), SLACK_URL);
    await user.click(within(form).getByRole("button", { name: m.save }));
    expect(await screen.findByText(m.saved)).toBeInTheDocument();
    const items = within(await list()).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[1]).toHaveTextContent("#ops-alerts");
    expect(items[1]).toHaveTextContent("hooks.slack.com/…WXYZ");
    expect(items[1]).not.toHaveTextContent(SLACK_URL);
    expect(items[1]).toHaveTextContent(APP_MESSAGES.en.alerts.types.reclassification_applied);
    expect(items[1]).toHaveTextContent("Tiếng Việt");
  });

  it("changes the owner email's routing and removes an added Channel", async () => {
    renderWith();
    const user = userEvent.setup();
    await list();
    await user.click(screen.getByRole("button", { name: m.add }));
    const form = screen.getByRole("form", { name: m.addTitle });
    await user.selectOptions(within(form).getByLabelText(m.kind), "email");
    await user.type(within(form).getByLabelText(m.name), "Finance");
    await user.type(within(form).getByLabelText(m.email), "finance@acme.example");
    await user.click(within(form).getByRole("button", { name: m.save }));
    await screen.findByText(m.saved);

    await user.click(screen.getByRole("button", { name: `${m.edit} ${m.ownerName}` }));
    const owner = screen.getByRole("form", { name: `${m.editTitle}: ${m.ownerName}` });
    expect(within(owner).queryByLabelText(m.name)).not.toBeInTheDocument();
    await user.click(within(owner).getByLabelText(m.allTypes));
    await user.click(within(owner).getByLabelText(APP_MESSAGES.en.alerts.types.reclassification_impending));
    await user.click(within(owner).getByLabelText(APP_MESSAGES.en.alerts.types.reclassification_applied));
    await user.click(within(owner).getByLabelText(APP_MESSAGES.en.alerts.types.quality_downgrade));
    await user.click(within(owner).getByRole("button", { name: m.save }));
    await waitFor(() => expect(within(screen.getByRole("list", { name: m.listLabel })).getAllByRole("listitem")[0]).toHaveTextContent("Paused"));

    await user.click(screen.getByRole("button", { name: `${m.remove} Finance` }));
    await user.click(screen.getByRole("button", { name: m.removeYes }));
    expect(await screen.findByText(m.removed)).toBeInTheDocument();
    expect(within(await list()).getAllByRole("listitem")).toHaveLength(1);
  });

  it("links a Telegram chat through the bot", async () => {
    api.telegramLinkAfter = 2;
    renderWith();
    const user = userEvent.setup();
    await list();
    await user.click(screen.getByRole("button", { name: m.add }));
    const form = screen.getByRole("form", { name: m.addTitle });
    await user.selectOptions(within(form).getByLabelText(m.kind), "telegram");
    await user.type(within(form).getByLabelText(m.name), "Ops chat");
    await user.click(within(form).getByRole("button", { name: m.save }));
    expect(await within(form).findByText(m.telegram.required)).toBeInTheDocument();
    await user.click(within(form).getByRole("button", { name: m.telegram.start }));
    expect(await within(form).findByRole("link", { name: m.telegram.openChat })).toHaveAttribute(
      "href",
      expect.stringContaining("https://t.me/WabaWatchdogBot?start="),
    );
    expect(await within(form).findByText("Linked to Ops team")).toBeInTheDocument();
    await user.click(within(form).getByRole("button", { name: m.save }));
    expect(await screen.findByText(m.saved)).toBeInTheDocument();
    const items = within(await list()).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[1]).toHaveTextContent("Ops chat");
    expect(items[1]).toHaveTextContent("Ops team");
  });

  it("says Telegram is not set up when the bot is missing (es-419)", async () => {
    api.setTelegramAvailable(false);
    const e = APP_MESSAGES["es-419"].alertChannels;
    renderWith("es-419");
    const user = userEvent.setup();
    await screen.findByRole("list", { name: e.listLabel });
    await user.click(screen.getByRole("button", { name: e.add }));
    await user.selectOptions(screen.getByLabelText(e.kind), "telegram");
    expect(screen.getByText(e.telegram.unavailable)).toBeInTheDocument();
  });

  it("sends a test: delivered, failed with the reason, cooldown", async () => {
    renderWith();
    const user = userEvent.setup();
    await list();
    const test = () => screen.getByRole("button", { name: `${m.test} ${m.ownerName}` });
    await user.click(test());
    expect(await screen.findByText(m.testDelivered)).toBeInTheDocument();

    api.setChannelTestOutcome({ status: "failed", retryable: false, reason: "HTTP 404: no_service" });
    await user.click(test());
    expect(await screen.findByText("Reason: HTTP 404: no_service")).toBeInTheDocument();

    api.testCooldown = 1;
    await user.click(test());
    expect(await screen.findByText(APP_MESSAGES.en.errors.channel_test_cooldown)).toBeInTheDocument();
  });

  it("is not available while the flag is off, and hides the link", async () => {
    api.setFeature("alert_channels", false);
    renderWith("en", <><ChannelsLink /><AlertChannels /></>);
    expect(await screen.findByText(m.disabledTitle)).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: m.open })).not.toBeInTheDocument();
  });
});
