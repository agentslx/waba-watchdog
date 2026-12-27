// Operator tools over the MSW fake: Plan overrides in the Workspace drawer,
// feature flags, audit log, system health.
import { ADMIN_MESSAGES, type AdminLocale } from "@waba/i18n";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { MockApi } from "../test/mock-api";
import { App } from "./app";
import { LOCALE_STORAGE_KEY } from "./i18n";
import { DEV_AUTH_STORAGE_KEY, devIdentity, devToken } from "./lib/auth/dev-token";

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

describe("Plan overrides in the Workspace drawer", () => {
  it("shows the Plan, applies a limit override with a reason and lists it in recent changes", async () => {
    const api = start("/workspaces?open=ws_001");
    api.seed("ann@acme.example");
    api.seedPlan("ws_001");
    render(<App />);
    const user = userEvent.setup();

    const drawer = await screen.findByRole("dialog", { name: en.workspaces.detail.title });
    expect(await within(drawer).findByRole("heading", { name: en.plan.title })).toBeInTheDocument();
    expect((await within(drawer).findAllByText(en.plan.names.pro)).length).toBeGreaterThan(0);
    expect(within(drawer).getByText(en.plan.noOverrides)).toBeInTheDocument();

    await user.selectOptions(within(drawer).getByLabelText(en.plan.targetLabel), "limit.wabas");
    await user.type(within(drawer).getByLabelText(en.plan.valueLabel), "25");
    await user.click(within(drawer).getByRole("button", { name: en.plan.submit }));
    // A reason is required.
    expect(await within(drawer).findByText(en.errors.reason_required)).toBeInTheDocument();
    expect(api.audit).toHaveLength(0);

    await user.type(within(drawer).getByLabelText(en.plan.reasonLabel), "Pilot rollout");
    await user.click(within(drawer).getByRole("button", { name: en.plan.submit }));

    expect(await within(drawer).findByText(en.plan.saved)).toBeInTheDocument();
    const overrides = within(drawer).getByRole("list", { name: en.plan.overridesTitle });
    expect(within(overrides).getByText("Pilot rollout")).toBeInTheDocument();
    expect(api.audit[0]).toMatchObject({ action: "billing.override.set", target: "limit.wabas", reason: "Pilot rollout" });
    const history = await within(drawer).findByRole("list", { name: en.plan.historyTitle });
    expect(within(history).getByText(en.audit.actions.overrideSet)).toBeInTheDocument();
  });

  it("removes an override only with a reason", async () => {
    const api = start("/workspaces?open=ws_001");
    api.seed("ann@acme.example");
    api.seedPlan("ws_001");
    api.plans.get("ws_001")!.overrides.push({
      target: "plan",
      value: "agency",
      reason: "Agency pilot",
      set_by: { id: "user_op", email: "op@watchdog.example" },
      set_at: 1798800000,
      expires_at: null,
    });
    render(<App />);
    const user = userEvent.setup();
    const drawer = await screen.findByRole("dialog", { name: en.workspaces.detail.title });
    const remove = await within(drawer).findByRole("button", { name: "Remove the override of plan" });

    await user.click(remove);
    expect(await within(drawer).findByText(en.plan.removeNeedsReason)).toBeInTheDocument();

    await user.type(within(drawer).getByLabelText(en.plan.reasonLabel), "Pilot over");
    await user.click(remove);
    expect(await within(drawer).findByText(en.plan.removed)).toBeInTheDocument();
    expect(within(drawer).getByText(en.plan.noOverrides)).toBeInTheDocument();
    expect(api.audit.at(-1)).toMatchObject({ action: "billing.override.cleared", reason: "Pilot over" });
  });

  it("explains a Workspace without a Plan yet", async () => {
    start("/workspaces?open=ws_001").seed("ann@acme.example");
    render(<App />);
    expect(await screen.findByText(en.plan.noPlan)).toBeInTheDocument();
  });
});

describe("feature flags", () => {
  const rowOf = (table: HTMLElement, name: string) =>
    within(table)
      .getAllByRole("row")
      .find((r) => within(r).queryByText(name, { exact: true }))!;

  it("lists every catalog flag with description, default and effective state", async () => {
    start("/flags");
    render(<App />);
    const table = await screen.findByRole("table", { name: en.flags.tableLabel });
    expect(within(table).getAllByRole("row")).toHaveLength(1 + 5);
    const lint = rowOf(table, "lint_rules");
    expect(within(lint).getByText(en.flags.catalog.lint_rules)).toBeInTheDocument();
    expect(within(lint).getAllByText(en.flags.on)).toHaveLength(2); // default + in effect
    const ai = rowOf(table, "ai_lint");
    expect(within(ai).getByText(en.flags.costlyBadge)).toBeInTheDocument();
    expect(within(ai).getAllByText(en.flags.off)).toHaveLength(2);
    expect(within(rowOf(table, "maintenance_banner")).getByText(en.flags.globalOnly)).toBeInTheDocument();
  });

  it("sets a global override, adds and removes a Workspace override, reason required", async () => {
    const api = start("/flags");
    render(<App />);
    const user = userEvent.setup();
    const table = await screen.findByRole("table", { name: en.flags.tableLabel });

    await user.click(within(table).getByRole("button", { name: "Change lint_rules" }));
    expect(screen.getByLabelText(en.flags.flagLabel)).toHaveValue("lint_rules");
    await user.selectOptions(screen.getByLabelText(en.flags.valueLabel), "off");
    await user.click(screen.getByRole("button", { name: en.flags.submit }));
    expect(await screen.findByText(en.flags.reasonRequired)).toBeInTheDocument();
    expect(api.audit).toHaveLength(0);

    await user.type(screen.getByLabelText(en.flags.reasonLabel), "Incident 42");
    await user.click(screen.getByRole("button", { name: en.flags.submit }));
    await waitFor(() => expect(api.flags.get("lint_rules")?.get("global")).toBe(false));
    expect(await screen.findByText("Flag lint_rules saved.")).toBeInTheDocument();

    await user.selectOptions(screen.getByLabelText(en.flags.scopeLabel), "workspace");
    await user.type(screen.getByLabelText(en.flags.workspaceLabel), "ws_009");
    await user.selectOptions(screen.getByLabelText(en.flags.valueLabel), "on");
    await user.type(screen.getByLabelText(en.flags.reasonLabel), "Pilot");
    await user.click(screen.getByRole("button", { name: en.flags.submit }));
    await waitFor(() => expect(within(rowOf(table, "lint_rules")).getByText("ws_009")).toBeInTheDocument());

    await user.selectOptions(screen.getByLabelText(en.flags.valueLabel), "clear");
    await user.type(screen.getByLabelText(en.flags.reasonLabel), "Pilot over");
    await user.click(screen.getByRole("button", { name: en.flags.submit }));
    await waitFor(() => expect(api.flags.get("lint_rules")?.has("ws_009")).toBe(false));
    expect(api.audit.map((e) => e.action)).toEqual(["flag.set", "flag.set", "flag.cleared"]);
    expect(api.audit[0]?.reason).toBe("Incident 42");
  });

  it("offers no Workspace override for a global-only flag", async () => {
    start("/flags");
    render(<App />);
    const user = userEvent.setup();
    const table = await screen.findByRole("table", { name: en.flags.tableLabel });
    await user.click(within(table).getByRole("button", { name: "Change maintenance_banner" }));
    expect(screen.getByLabelText(en.flags.scopeLabel)).toBeDisabled();
    expect(screen.getByText(en.flags.scopeGlobalOnlyHint)).toBeInTheDocument();
  });

  it("shows the catalog in Vietnamese", async () => {
    start("/flags", "vi");
    render(<App />);
    const table = await screen.findByRole("table", { name: vi.flags.tableLabel });
    expect(within(table).getByText(vi.flags.catalog.ai_lint)).toBeInTheDocument();
    expect(within(table).getByRole("columnheader", { name: vi.flags.columns.effective })).toBeInTheDocument();
  });
});

describe("audit log", () => {
  it("lists changes newest first and filters by Workspace", async () => {
    const api = start("/audit");
    api.seed("ann@acme.example");
    api.seedPlan("ws_001");
    // Two changes through the fake API itself.
    await fetch("http://localhost:8084/admin/flags/lint_rules", {
      method: "PUT",
      headers: { authorization: `Bearer ${devToken(devIdentity("op@watchdog.example", true))}`, "content-type": "application/json" },
      body: JSON.stringify({ enabled: true, reason: "Beta" }),
    });
    await fetch("http://localhost:8083/billing/admin/workspaces/ws_001/overrides", {
      method: "POST",
      headers: { authorization: `Bearer ${devToken(devIdentity("op@watchdog.example", true))}`, "content-type": "application/json" },
      body: JSON.stringify({ target: "feature.sso", value: true, reason: "Security review" }),
    });
    render(<App />);
    const user = userEvent.setup();
    const table = await screen.findByRole("table", { name: en.audit.tableLabel });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(2);
    expect(within(rows[0]!).getByText(en.audit.actions.overrideSet)).toBeInTheDocument();
    expect(within(rows[0]!).getByText("Security review")).toBeInTheDocument();
    expect(within(rows[1]!).getByText(en.audit.allWorkspaces)).toBeInTheDocument();

    await user.type(screen.getByRole("searchbox", { name: en.audit.filterLabel }), "ws_001");
    await waitFor(() => expect(within(table).getAllByRole("row")).toHaveLength(2));
    expect(window.location.search).toBe("?workspace=ws_001");
  });
});

describe("system health", () => {
  it("shows counters per day and the AWS free tier placeholder, in Vietnamese too", async () => {
    const api = start("/health", "vi");
    api.health = [{ day: "2027-01-05", counters: { job_error: 2, "ingest.poll_error": 1 } }];
    render(<App />);
    const table = await screen.findByRole("table", { name: vi.health.tableLabel });
    const row = within(table).getByText(vi.health.counters.job_error).closest("tr")!;
    expect(within(row).getAllByText("2").length).toBeGreaterThan(0);
    expect(within(table).getByText("ingest.poll_error")).toBeInTheDocument();
    expect(screen.getByText(vi.health.freeTierNotConnected)).toBeInTheDocument();
  });

  it("marks counters nothing feeds yet as not measured instead of 0", async () => {
    const api = start("/health");
    api.health = [{ day: "2027-01-05", counters: {} }];
    render(<App />);
    const table = await screen.findByRole("table", { name: en.health.tableLabel });
    const row = within(table).getByText(en.health.counters.dead_letter).closest("tr")!;
    expect(within(row).getByText(en.health.notMeasured)).toBeInTheDocument();
    expect(within(row).queryByText("0")).not.toBeInTheDocument();
    expect(screen.getByText(en.health.allClear)).toBeInTheDocument();
  });
});
