// Alert thresholds (ticket 40) on the settings page against the MSW-mocked `alerts` API:
// one row per known threshold, set and clear a Workspace override, read-only for
// non-owners and for thresholds fixed to one value, errors, unknown keys skipped,
// "not available".
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { AlertThresholds } from "./alert-thresholds";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";
const SEVERITY = "reclassification_min_severity";
const FIRST_SEEN = "reclassification_notify_first_seen";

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
      <AlertThresholds />
    </AuthContext.Provider>,
  );
}

const overrides = () => api.thresholdOverrides.get(api.profile(EMAIL)!.workspace.id);

describe("AlertThresholds", () => {
  it("sets the minimum severity, then clears it back to the default", async () => {
    const m = APP_MESSAGES.en.alertThresholds;
    const item = m.items[SEVERITY];
    renderWith();
    const row = await screen.findByRole("form", { name: item.label });
    expect(within(row).getByText(m.source.default)).toBeInTheDocument();
    expect(within(row).getByText(`Default: ${item.options.info}`)).toBeInTheDocument();
    expect(within(row).queryByRole("button", { name: m.useDefault })).toBeNull();

    const user = userEvent.setup();
    await user.selectOptions(within(row).getByLabelText(item.label), "critical");
    await user.click(within(row).getByRole("button", { name: m.save }));
    expect(await within(row).findByText(m.saved)).toBeInTheDocument();
    expect(within(row).getByText(m.source.workspace)).toBeInTheDocument();
    expect(overrides()?.get(SEVERITY)).toBe("critical");

    await user.click(within(row).getByRole("button", { name: m.useDefault }));
    expect(await within(row).findByText(m.cleared)).toBeInTheDocument();
    expect(within(row).getByText(m.source.default)).toBeInTheDocument();
    expect(within(row).getByLabelText(item.label)).toHaveValue("info");
    expect(overrides()?.has(SEVERITY)).toBe(false);
  });

  it("turns on sending Reclassifications found on the first read", async () => {
    const m = APP_MESSAGES.en.alertThresholds;
    const item = m.items[FIRST_SEEN];
    renderWith();
    const row = await screen.findByRole("form", { name: item.label });
    const box = within(row).getByRole("checkbox", { name: item.label });
    expect(box).not.toBeChecked();
    expect(within(row).getByText(`Default: ${m.off}`)).toBeInTheDocument();
    const user = userEvent.setup();
    await user.click(box);
    await user.click(within(row).getByRole("button", { name: m.save }));
    expect(await within(row).findByText(m.saved)).toBeInTheDocument();
    expect(box).toBeChecked();
    expect(overrides()?.get(FIRST_SEEN)).toBe(true);
  });

  it("renders a threshold fixed to one value (the Frequency-Cap window) as read-only", async () => {
    const m = APP_MESSAGES.en.alertThresholds;
    api.addThreshold({
      key: "frequency_cap_window_minutes",
      rule: "frequency_cap",
      kind: "int",
      min: 15,
      max: 15,
      unit: "minutes",
      code_default: 15,
      default: 15,
      override: null,
      value: 15,
      source: "code",
    });
    renderWith();
    const item = m.items.frequency_cap_window_minutes;
    const row = await screen.findByRole("form", { name: item.label });
    const input = within(row).getByLabelText(item.label);
    // The API accepts only 15 (fixed 15-minute buckets): disabled, nothing
    // to save or clear.
    expect(input).toBeDisabled();
    expect(input).toHaveValue(15);
    expect(within(row).queryByRole("button", { name: m.save })).toBeNull();
    expect(within(row).queryByRole("button", { name: m.useDefault })).toBeNull();
  });

  it("is read-only for anyone but the Workspace owner", async () => {
    const m = APP_MESSAGES.en.alertThresholds;
    api.setThresholdsEditable(false);
    renderWith();
    expect(await screen.findByText(m.readOnly)).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: m.items[SEVERITY].label })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: m.items[FIRST_SEEN].label })).toBeDisabled();
    expect(screen.queryByRole("button", { name: m.save })).toBeNull();
  });

  it("shows a refused save with its error text", async () => {
    const m = APP_MESSAGES.en.alertThresholds;
    renderWith();
    const row = await screen.findByRole("form", { name: m.items[SEVERITY].label });
    server.use(
      http.put(/\/alerts\/settings\/thresholds\//, () =>
        HttpResponse.json({ code: "threshold_invalid_value" }, { status: 422 }),
      ),
    );
    const user = userEvent.setup();
    await user.selectOptions(within(row).getByLabelText(m.items[SEVERITY].label), "warning");
    await user.click(within(row).getByRole("button", { name: m.save }));
    const alert = await within(row).findByRole("alert");
    expect(alert).toHaveTextContent(m.saveFailed);
    expect(alert).toHaveTextContent(APP_MESSAGES.en.errors.threshold_invalid_value);
  });

  it("skips thresholds the catalog does not name yet", async () => {
    api.addThreshold({
      key: "later_ticket_threshold",
      rule: "budget",
      kind: "int",
      min: 1,
      max: 1000,
      unit: "count",
      code_default: 50,
      default: 50,
      override: null,
      value: 50,
      source: "code",
    });
    renderWith();
    await screen.findByRole("form", { name: APP_MESSAGES.en.alertThresholds.items[SEVERITY].label });
    expect(screen.getAllByRole("form")).toHaveLength(4);
    expect(screen.queryByText(/later_ticket_threshold/)).toBeNull();
    expect(screen.queryByText(/frequency_cap_failures/)).toBeNull();
  });

  it("shows the not available state when the feature is off", async () => {
    api.setFeature("alerts", false);
    renderWith();
    expect(await screen.findByText(APP_MESSAGES.en.alertThresholds.disabled)).toBeInTheDocument();
  });

  it("speaks the UI language (vi)", async () => {
    const m = APP_MESSAGES.vi.alertThresholds;
    renderWith("vi");
    expect(screen.getByRole("heading", { name: m.title })).toBeInTheDocument();
    const row = await screen.findByRole("form", { name: m.items[SEVERITY].label });
    expect(within(row).getByRole("option", { name: m.items[SEVERITY].options.critical })).toBeInTheDocument();
    expect(within(row).getByText(m.source.default)).toBeInTheDocument();
  });
});
