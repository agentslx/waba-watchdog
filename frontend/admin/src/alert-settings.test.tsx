// Alert settings over the MSW fake (`alerts` admin routes): threshold defaults and the Playbook editor.
import { ADMIN_MESSAGES, type AdminLocale } from "@waba/i18n";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { MockApi } from "../test/mock-api";
import { App } from "./app";
import { LOCALE_STORAGE_KEY } from "./i18n";
import { DEV_AUTH_STORAGE_KEY, devIdentity } from "./lib/auth/dev-token";

let api = new MockApi();
const server = setupServer();
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => server.resetHandlers());
afterAll(() => server.close());

function start(path: string, locale: AdminLocale = "en") {
  api = new MockApi();
  server.use(...api.handlers());
  window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  window.localStorage.setItem(DEV_AUTH_STORAGE_KEY, JSON.stringify(devIdentity("op@watchdog.example", true)));
  window.history.replaceState(null, "", path);
  return api;
}

const en = ADMIN_MESSAGES.en;
const vi = ADMIN_MESSAGES.vi;
const th = en.alertSettings.thresholds;
const pb = en.alertSettings.playbooks;
const severity = th.catalog.reclassification_min_severity;
const firstSeen = th.catalog.reclassification_notify_first_seen;

describe("Alert thresholds", () => {
  it("lists thresholds and sets an admin default with a reason", async () => {
    const api = start("/alert-settings");
    render(<App />);
    const user = userEvent.setup();

    const table = await screen.findByRole("table", { name: th.tableLabel });
    const row = within(table).getByText(severity.label).closest("tr")!;
    expect(within(row).getByText(severity.description)).toBeInTheDocument();
    expect(within(row).getByText(th.rules.reclassification)).toBeInTheDocument();
    expect(within(row).getByText(th.notSet)).toBeInTheDocument();
    expect(within(row).getByText(th.sourceCode)).toBeInTheDocument();

    await user.click(within(row).getByRole("button", { name: th.changeLabel.replace("{name}", severity.label) }));
    expect(window.location.search).toBe("?threshold=reclassification_min_severity");
    const drawer = await screen.findByRole("dialog", { name: th.drawerTitle });
    await user.selectOptions(within(drawer).getByLabelText(th.valueLabel), "warning");
    await user.click(within(drawer).getByRole("button", { name: th.save }));
    expect(within(drawer).getByText(th.reasonRequired)).toBeInTheDocument();
    expect(api.thresholdAdmin.size).toBe(0);

    await user.type(within(drawer).getByLabelText(th.reasonLabel), "Too noisy for small Workspaces");
    await user.click(within(drawer).getByRole("button", { name: th.save }));
    expect(await screen.findByText(th.saved.replace("{name}", severity.label))).toBeInTheDocument();
    expect(api.thresholdAdmin.get("reclassification_min_severity")).toMatchObject({ value: "warning", reason: "Too noisy for small Workspaces" });
    expect(api.audit.at(-1)).toMatchObject({ action: "alerts.threshold.set", target: "threshold.reclassification_min_severity" });
    const updated = within(screen.getByRole("table", { name: th.tableLabel })).getByText(severity.label).closest("tr")!;
    expect(within(updated).getAllByText(th.options.reclassification_min_severity.warning)).toHaveLength(2);
    expect(within(updated).getByText("op@watchdog.example")).toBeInTheDocument();
    expect(within(updated).getByText(th.sourceAdmin)).toBeInTheDocument();
  });

  it("clears an admin default (bool threshold)", async () => {
    const api = start("/alert-settings?threshold=reclassification_notify_first_seen");
    api.thresholdAdmin.set("reclassification_notify_first_seen", {
      value: true,
      updated_at: api.now,
      updated_by: { id: "user_op", email: "op@watchdog.example" },
      reason: "Pilot",
    });
    render(<App />);
    const user = userEvent.setup();

    const drawer = await screen.findByRole("dialog", { name: th.drawerTitle });
    expect(within(drawer).getByRole("checkbox", { name: th.boolLabel.replace("{name}", firstSeen.label) })).toBeChecked();
    await user.type(within(drawer).getByLabelText(th.reasonLabel), "Pilot over");
    await user.click(within(drawer).getByRole("button", { name: th.clear }));
    expect(await screen.findByText(th.cleared.replace("{name}", firstSeen.label))).toBeInTheDocument();
    expect(api.thresholdAdmin.has("reclassification_notify_first_seen")).toBe(false);
    expect(api.audit.at(-1)).toMatchObject({ action: "alerts.threshold.cleared", before: true, after: null, reason: "Pilot over" });
  });

  it("checks a number threshold's range, shows a backend error, and shows unknown keys raw", async () => {
    const api = start("/alert-settings?threshold=budget_warning_percent");
    api.thresholdCatalog.push({ key: "budget_warning_percent", rule: "budget", kind: "int", min: 1, max: 100, unit: "percent", code_default: 80 });
    api.thresholdCatalog.push({ key: "later_number_threshold", rule: "budget", kind: "int", min: 1, max: 10, unit: "count", code_default: 5 });
    render(<App />);
    const user = userEvent.setup();

    const table = await screen.findByRole("table", { name: th.tableLabel });
    expect(within(table).getByText("later_number_threshold")).toBeInTheDocument();
    const drawer = await screen.findByRole("dialog", { name: th.drawerTitle });
    expect(within(drawer).getByText(th.catalog.budget_warning_percent.label)).toBeInTheDocument();
    expect(within(drawer).getByText("80%")).toBeInTheDocument();
    expect(within(drawer).getByText(th.range.replace("{min}", "1%").replace("{max}", "100%"))).toBeInTheDocument();
    const input = within(drawer).getByLabelText(th.valueLabel);
    await user.clear(input);
    await user.type(input, "0");
    await user.type(within(drawer).getByLabelText(th.reasonLabel), "Lower threshold");
    await user.click(within(drawer).getByRole("button", { name: th.save }));
    expect(within(drawer).getByText(th.invalidNumber.replace("{min}", "1%").replace("{max}", "100%"))).toBeInTheDocument();

    // The backend refuses the value (e.g. a limit changed since the page loaded).
    api.thresholdCatalog.find((d) => d.key === "budget_warning_percent")!.max = 50;
    await user.clear(input);
    await user.type(input, "90");
    await user.click(within(drawer).getByRole("button", { name: th.save }));
    expect(await within(drawer).findByText(en.errors.threshold_invalid_value)).toBeInTheDocument();
    expect(api.thresholdAdmin.size).toBe(0);
  });
});

describe("Playbooks", () => {
  it("edits one locale, previews it with sample values and saves a version", async () => {
    const api = start("/alert-settings");
    render(<App />);
    const user = userEvent.setup();

    const table = await screen.findByRole("table", { name: pb.tableLabel });
    expect(within(table).getAllByText(pb.builtIn)).toHaveLength(4);
    await user.click(within(table).getByRole("button", { name: pb.openLabel.replace("{name}", pb.variants.applied_marketing) }));
    expect(window.location.search).toBe("?open=applied_marketing");
    const drawer = await screen.findByRole("dialog", { name: pb.drawerTitle.replace("{name}", pb.variants.applied_marketing) });

    const what = await within(drawer).findByLabelText(pb.whatLabel);
    expect(what).toHaveValue("");
    expect(what).toHaveAttribute("placeholder", expect.stringContaining("Meta moved the Template {template}"));
    expect(within(drawer).getByText("{deadline}")).toBeInTheDocument();
    expect(within(drawer).getByText(pb.historyEmpty)).toBeInTheDocument();

    await user.selectOptions(within(drawer).getByLabelText(pb.localeLabel), "vi");
    const viWhat = within(drawer).getByLabelText(pb.whatLabel);
    expect(viWhat).toHaveAttribute("placeholder", expect.stringContaining("Meta đã chuyển mẫu tin nhắn"));
    await user.type(viWhat, "Mẫu {{template} đã sang Marketing.");
    const appeal = within(drawer).getByLabelText(pb.stepLabel.replace("{name}", pb.steps.appeal));
    await user.type(appeal, "Kháng nghị trước {{deadline}.");

    await user.click(within(drawer).getByRole("button", { name: pb.preview }));
    const preview = await within(drawer).findByRole("region", { name: pb.previewTitle.replace("{language}", "Tiếng Việt") });
    expect(within(preview).getByText("Mẫu order_update đã sang Marketing.")).toBeInTheDocument();
    expect(within(preview).getByText("Kháng nghị trước 2027-03-01.")).toBeInTheDocument();
    expect(within(preview).getByText("Mở Bộ hồ sơ kháng nghị")).toBeInTheDocument();
    expect(within(preview).getByText("Chuyện gì đã xảy ra")).toBeInTheDocument();

    await user.click(within(drawer).getByRole("button", { name: pb.save }));
    expect(within(drawer).getByText(pb.reasonRequired)).toBeInTheDocument();
    await user.type(within(drawer).getByLabelText(pb.reasonLabel), "Shorter Vietnamese text");
    await user.click(within(drawer).getByRole("button", { name: pb.save }));
    expect(await within(drawer).findByText(pb.saved.replace("{version}", "1"))).toBeInTheDocument();

    const saved = api.playbookVersions.get("applied_marketing")!;
    expect(saved).toHaveLength(1);
    expect(saved[0]!.content).toEqual({ vi: { what: "Mẫu {template} đã sang Marketing.", steps: { appeal: "Kháng nghị trước {deadline}." } } });
    expect(api.audit.at(-1)).toMatchObject({ action: "alerts.playbook.saved", target: "playbook.applied_marketing", reason: "Shorter Vietnamese text" });
    const history = within(drawer).getByRole("region", { name: pb.historyTitle });
    expect(within(history).getByText("Shorter Vietnamese text")).toBeInTheDocument();
    await waitFor(() => expect(within(screen.getByRole("table", { name: pb.tableLabel })).getByText(pb.version.replace("{version}", "1"))).toBeInTheDocument());
  });

  it("shows an unknown placeholder error and a conflict with reload", async () => {
    const api = start("/alert-settings?open=impending_other");
    render(<App />);
    const user = userEvent.setup();

    const drawer = await screen.findByRole("dialog", { name: pb.drawerTitle.replace("{name}", pb.variants.impending_other) });
    await user.type(await within(drawer).findByLabelText(pb.whyLabel), "Price of {{price}.");
    await user.click(within(drawer).getByRole("button", { name: pb.preview }));
    expect(await within(drawer).findByText(en.errors.playbook_unknown_placeholder)).toBeInTheDocument();

    await user.clear(within(drawer).getByLabelText(pb.whyLabel));
    await user.type(within(drawer).getByLabelText(pb.whyLabel), "The Category sets the price.");
    // Someone else saves meanwhile.
    api.playbookVersions.set("impending_other", [
      { version: 1, at: api.now, by: { id: "user_2", email: "ops2@watchdog.example" }, reason: "Other edit", customized_locales: ["en"], content: { en: { what: "Other" } } },
    ]);
    await user.type(within(drawer).getByLabelText(pb.reasonLabel), "Clearer why");
    await user.click(within(drawer).getByRole("button", { name: pb.save }));
    expect(await within(drawer).findByText(en.errors.playbook_conflict)).toBeInTheDocument();
    await user.click(within(drawer).getByRole("button", { name: pb.reload }));
    expect(await within(drawer).findByText("Other edit")).toBeInTheDocument();
    expect(within(drawer).getByLabelText(pb.whatLabel)).toHaveValue("Other");
  });

  it("renders in Vietnamese, and shows unknown variants raw", async () => {
    const api = start("/alert-settings", "vi");
    server.use(
      http.get("*/alerts/admin/playbooks", () =>
        HttpResponse.json({
          locales: ["en", "vi"],
          items: [
            { variant: "impending_marketing", alert_type: "reclassification_impending", steps: ["lint_wording"], version: null, customized_locales: [], updated_at: null, updated_by: null },
            { variant: "applied_other", alert_type: "reclassification_applied", steps: ["review_template"], version: null, customized_locales: [], updated_at: null, updated_by: null },
            { variant: "applied_marketing", alert_type: "reclassification_applied", steps: ["appeal"], version: 2, customized_locales: ["vi", "xx-future"], updated_at: api.now, updated_by: { id: "u", email: "op@watchdog.example" } },
            { variant: "future_variant", alert_type: "future_alert", steps: ["future_step"], version: null, customized_locales: [], updated_at: null, updated_by: null },
          ],
        }),
      ),
    );
    render(<App />);
    const table = await screen.findByRole("table", { name: vi.alertSettings.playbooks.tableLabel });
    expect(within(table).getByText(vi.alertSettings.playbooks.variants.impending_marketing)).toBeInTheDocument();
    expect(within(table).getAllByText(vi.alertSettings.playbooks.alertTypes.reclassification_applied).length).toBe(2);
    expect(within(table).getByText("future_variant", { selector: "button bdi" })).toBeInTheDocument();
    expect(within(table).getByText("future_alert", { selector: "td > bdi" })).toBeInTheDocument();
    expect(within(table).getByText("Tiếng Việt")).toBeInTheDocument();
    expect(within(table).getByText("xx-future")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(vi.alertSettings.title);
    const thresholds = await screen.findByRole("table", { name: vi.alertSettings.thresholds.tableLabel });
    expect(within(thresholds).getByText(vi.alertSettings.thresholds.catalog.reclassification_min_severity.label)).toBeInTheDocument();
    expect(within(thresholds).getAllByText(vi.alertSettings.thresholds.options.reclassification_min_severity.info)).toHaveLength(2);
    expect(api.requests).toContain("/alerts/admin/thresholds");
  });
});
