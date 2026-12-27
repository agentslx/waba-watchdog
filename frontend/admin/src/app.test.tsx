import { ADMIN_MESSAGES, type AdminLocale } from "@saas-template/i18n";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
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

function start({ locale = "en", as }: { locale?: AdminLocale; as?: { email: string; admin: boolean } } = {}) {
  api = new MockApi();
  server.use(...api.handlers());
  window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  if (as) window.localStorage.setItem(DEV_AUTH_STORAGE_KEY, JSON.stringify(devIdentity(as.email, as.admin)));
  return api;
}

const OP = { email: "op@watchdog.example", admin: true };
const en = ADMIN_MESSAGES.en;

describe("access", () => {
  it("asks a signed-out visitor to sign in", async () => {
    start();
    render(<App />);
    expect(await screen.findByRole("heading", { name: en.auth.signInTitle })).toBeInTheDocument();
    expect(screen.getByText(en.auth.devBannerTitle)).toBeInTheDocument();
  });

  it("refuses a signed-in user without the admin role", async () => {
    start();
    render(<App />);
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText(en.auth.emailLabel), "ann@acme.example");
    await user.click(screen.getByRole("button", { name: en.auth.submit }));
    expect(await screen.findByRole("heading", { name: en.auth.forbiddenTitle })).toBeInTheDocument();
    expect(screen.getByText(/ann@acme\.example/)).toBeInTheDocument();
    expect(screen.queryByRole("table")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: en.auth.signInAsOther }));
    expect(await screen.findByRole("heading", { name: en.auth.signInTitle })).toBeInTheDocument();
  });

  it("lets an admin in after dev sign-in with the admin role", async () => {
    start().seed("ann@acme.example");
    render(<App />);
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText(en.auth.emailLabel), OP.email);
    await user.click(screen.getByLabelText(en.auth.adminLabel));
    await user.click(screen.getByRole("button", { name: en.auth.submit }));
    expect(await screen.findByRole("heading", { level: 1, name: en.workspaces.title })).toBeInTheDocument();
    expect(await screen.findByText("ann@acme.example")).toBeInTheDocument();
  });
});

describe("Workspaces", () => {
  it("lists Workspaces with owner, onboarding state and created time", async () => {
    const api = start({ as: OP });
    api.seed("ann@acme.example", { onboarded: false, plan: "pro", trialEndsAt: 1799000000 });
    api.seed("ben@agency.example", { plan: "agency" });
    render(<App />);
    const table = await screen.findByRole("table", { name: en.workspaces.tableLabel });
    await within(table).findByText("ann@acme.example");
    const rows = within(table).getAllByRole("row").slice(1);
    // Newest first.
    expect(within(rows[0]!).getByText("ben@agency.example")).toBeInTheDocument();
    expect(within(rows[0]!).getByText(en.workspaces.onboarding.completed)).toBeInTheDocument();
    expect(within(rows[1]!).getByText(en.workspaces.onboarding.pending)).toBeInTheDocument();
    expect(within(rows[1]!).getByText("ws_001")).toBeInTheDocument();
    // Plan per row; a running trial is marked.
    expect(within(rows[0]!).getByText(en.plan.names.agency)).toBeInTheDocument();
    expect(within(rows[0]!).queryByText(en.plan.trial)).not.toBeInTheDocument();
    expect(within(rows[1]!).getByText(en.plan.names.pro)).toBeInTheDocument();
    expect(within(rows[1]!).getByText(en.plan.trial)).toBeInTheDocument();
    expect(screen.getByText("2 Workspaces shown")).toBeInTheDocument();
  });

  it("searches by owner email and shows a helpful empty result", async () => {
    const api = start({ as: OP });
    api.seed("ann@acme.example");
    api.seed("ben@agency.example");
    render(<App />);
    const user = userEvent.setup();
    await screen.findByText("ann@acme.example");
    await user.type(screen.getByRole("searchbox", { name: en.workspaces.searchLabel }), "BEN");
    await waitFor(() => expect(screen.queryByText("ann@acme.example")).not.toBeInTheDocument());
    expect(screen.getByText("ben@agency.example")).toBeInTheDocument();
    expect(api.requests).toContain("/admin/workspaces?q=BEN&limit=25");
    expect(window.location.search).toBe("?q=BEN");

    await user.clear(screen.getByRole("searchbox", { name: en.workspaces.searchLabel }));
    await user.type(screen.getByRole("searchbox", { name: en.workspaces.searchLabel }), "zed");
    expect(await screen.findByText("No Workspace matches “zed”")).toBeInTheDocument();
  });

  it("pages forward and back", async () => {
    start({ as: OP }).seedMany(30);
    render(<App />);
    const user = userEvent.setup();
    const table = await screen.findByRole("table", { name: en.workspaces.tableLabel });
    await within(table).findByText("ws_030");
    expect(within(table).getAllByRole("row")).toHaveLength(26);
    expect(screen.getByRole("button", { name: en.pagination.previous })).toBeDisabled();

    await user.click(screen.getByRole("button", { name: en.pagination.next }));
    await within(table).findByText("ws_005");
    expect(within(table).getAllByRole("row")).toHaveLength(6);
    expect(screen.getByText("Page 2")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en.pagination.next })).toBeDisabled();

    await user.click(screen.getByRole("button", { name: en.pagination.previous }));
    await within(table).findByText("ws_030");
  });

  it("opens a detail drawer with the Members and closes it", async () => {
    start({ as: OP }).seed("ann@acme.example");
    render(<App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Show details of ws_001" }));
    const drawer = await screen.findByRole("dialog", { name: en.workspaces.detail.title });
    expect(await within(drawer).findByRole("heading", { name: en.workspaces.detail.members })).toBeInTheDocument();
    const member = within(drawer).getByRole("listitem");
    expect(within(member).getByText("ann@acme.example")).toBeInTheDocument();
    expect(within(member).getByText(en.roles.owner)).toBeInTheDocument();
    expect(window.location.search).toBe("?open=ws_001");

    await user.click(within(drawer).getByRole("button", { name: en.common.close }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(window.location.search).toBe("");
  });
});

describe("Users", () => {
  it("lists users by email, searches them, and shows their Workspaces", async () => {
    const api = start({ as: OP });
    api.seed("ben@agency.example", { language: "vi" });
    api.seed("ann@acme.example");
    render(<App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("link", { name: en.nav.users }));
    const table = await screen.findByRole("table", { name: en.users.tableLabel });
    await within(table).findByText("ann@acme.example");
    const rows = within(table).getAllByRole("row").slice(1);
    expect(within(rows[0]!).getByText("ann@acme.example")).toBeInTheDocument();
    expect(within(rows[0]!).getByText(en.users.languageNotSet)).toBeInTheDocument();
    expect(within(rows[1]!).getByText("Tiếng Việt")).toBeInTheDocument();

    await user.type(screen.getByRole("searchbox", { name: en.users.searchLabel }), "ben");
    await waitFor(() => expect(within(table).queryByText("ann@acme.example")).not.toBeInTheDocument());

    await user.click(screen.getByRole("button", { name: "Show details of ben@agency.example" }));
    const drawer = await screen.findByRole("dialog", { name: en.users.detail.title });
    expect(await within(drawer).findByText("ws_001")).toBeInTheDocument();
  });
});

describe("Vietnamese", () => {
  it("renders the shell and table in vi and switches language", async () => {
    const vi = ADMIN_MESSAGES.vi;
    start({ locale: "vi", as: OP }).seed("ann@acme.example", { onboarded: false });
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: vi.workspaces.title })).toBeInTheDocument();
    expect(await screen.findByText(vi.workspaces.onboarding.pending)).toBeInTheDocument();
    expect(document.documentElement.lang).toBe("vi");

    const user = userEvent.setup();
    await user.click(screen.getByRole("link", { name: new RegExp(vi.nav.profile) }));
    await user.selectOptions(screen.getByRole("combobox", { name: vi.languageSwitcher.label }), "en");
    expect(await screen.findByRole("heading", { level: 1, name: en.profile.title })).toBeInTheDocument();
    expect(document.documentElement.lang).toBe("en");
    expect(window.localStorage.getItem(LOCALE_STORAGE_KEY)).toBe("en");
  });
});
