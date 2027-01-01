// Template monitoring (ticket 22) against the MSW-mocked `templates` API: the flagged
// view, the full list, the Template detail with history + snapshots, the "not
// available" state, and picking a Template as the Lint draft.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import type { ReactElement } from "react";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { FeaturesProvider } from "@/lib/features";
import { draftOf, lintLanguageOf } from "@/lib/templates-api";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { LintWorkbench } from "./lint-workbench";
import { TemplateDetail } from "./template-detail";
import { TemplateMonitor } from "./template-monitor";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
  window.history.replaceState(null, "", "/");
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";

function renderWith(ui: ReactElement, locale: AppLocale = "en", connected = true) {
  if (!api.profile(EMAIL)) api.seed(EMAIL);
  if (connected) api.seedConnection(EMAIL);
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

describe("TemplateMonitor", () => {
  it("lists flagged Templates first, then every Template", async () => {
    const m = APP_MESSAGES.en.templates.monitor;
    renderWith(<TemplateMonitor />);
    const flagged = (await screen.findByRole("heading", { name: m.flaggedTitle })).closest("div")!.parentElement!;
    const items = within(flagged).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent("order_update");
    expect(items[0]).toHaveTextContent(m.flag.impending);
    expect(items[0]).toHaveTextContent("Meta plans to move it from Utility to Marketing.");
    expect(items[1]).toHaveTextContent("shipping_notice");
    expect(items[1]).toHaveTextContent(m.flag.applied);
    expect(items[1]).toHaveTextContent("You can appeal until");
    expect(within(items[0]!).getByRole("link")).toHaveAttribute("href", expect.stringContaining("/templates/view?id=3001"));

    expect(screen.getByText("3 Templates")).toBeInTheDocument();
    const rows = screen.getAllByRole("row");
    expect(rows).toHaveLength(4);
    expect(rows[1]).toHaveTextContent("order_update");
    expect(rows[3]).toHaveTextContent("spring_sale");
    expect(rows[3]).toHaveTextContent(m.status.approved);
  });

  it("shows the empty state before a WABA is connected (vi)", async () => {
    renderWith(<TemplateMonitor />, "vi", false);
    expect(await screen.findByText(APP_MESSAGES.vi.templates.emptyTitle)).toBeInTheDocument();
  });

  it("says when monitoring is off for the Workspace", async () => {
    api.setFeature("template_monitoring", false);
    renderWith(<TemplateMonitor />);
    expect(await screen.findByText(APP_MESSAGES.en.templates.monitor.disabledTitle)).toBeInTheDocument();
  });
});

describe("TemplateDetail", () => {
  it("shows the Template, its upcoming Category and the history with snapshots (pt-BR)", async () => {
    const m = APP_MESSAGES["pt-BR"].templateDetail;
    window.history.replaceState(null, "", "/pt-BR/templates/view/?id=3001");
    renderWith(<TemplateDetail />, "pt-BR");
    expect(await screen.findByRole("heading", { name: /order_update/ })).toBeInTheDocument();
    expect(screen.getByText(m.changes.impending)).toBeInTheDocument();
    expect(screen.getByText(m.changes.first_seen)).toBeInTheDocument();
    expect(screen.getAllByText(m.snapshotTitle)).toHaveLength(2);
    expect(screen.getByText("Track order")).toBeInTheDocument();
    const ta = APP_MESSAGES["pt-BR"].templateAnalytics;
    expect(screen.getByText(ta.volumeTitle)).toBeInTheDocument();
    expect(screen.getByText(new RegExp(ta.volumeSourceAnalytics))).toBeInTheDocument();
    expect(screen.getByText(ta.costTitle)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: m.lintLink })).toHaveAttribute(
      "href",
      expect.stringContaining("/templates/lint?template=3001"),
    );
  });

  it("shows not found for an unknown id", async () => {
    window.history.replaceState(null, "", "/en/templates/view/?id=999");
    renderWith(<TemplateDetail />);
    expect(await screen.findByText(APP_MESSAGES.en.templateDetail.notFoundTitle)).toBeInTheDocument();
  });

  it("shows not found without an id", async () => {
    renderWith(<TemplateDetail />);
    expect(await screen.findByText(APP_MESSAGES.en.templateDetail.notFoundTitle)).toBeInTheDocument();
  });
});

describe("Lint: pick a Template", () => {
  it("fills the draft from the picked Template", async () => {
    const m = APP_MESSAGES.en.lint;
    renderWith(<LintWorkbench />);
    const user = userEvent.setup();
    const picker = await screen.findByLabelText(m.pick.label);
    await user.selectOptions(picker, "3004");
    await waitFor(() =>
      expect(screen.getByLabelText(m.bodyLabel, { exact: true })).toHaveValue("Seu pedido {{1}} saiu para entrega."),
    );
    expect(screen.getByLabelText(m.languageLabel)).toHaveValue("pt-BR");
  });

  it("picks the Template named in the URL", async () => {
    window.history.replaceState(null, "", "/en/templates/lint/?template=3001");
    renderWith(<LintWorkbench />);
    await waitFor(() =>
      expect(screen.getByLabelText(APP_MESSAGES.en.lint.footerLabel)).toHaveValue("Acme Support"),
    );
  });

  it("keeps the paste hint without synced Templates", async () => {
    renderWith(<LintWorkbench />, "en", false);
    expect(await screen.findByText(APP_MESSAGES.en.lint.pickLater)).toBeInTheDocument();
  });
});

describe("templates-api helpers", () => {
  it("reads text parts and the Lint language", () => {
    expect(
      draftOf([
        { type: "HEADER", format: "IMAGE" },
        { type: "BODY", text: "b" },
        { type: "BUTTONS", buttons: [{ text: "x" }, { text: "y" }] },
      ]),
    ).toEqual({ header: "", body: "b", footer: "", buttons: ["x", "y"] });
    expect(lintLanguageOf("es_MX")).toBe("es-419");
    expect(lintLanguageOf("zh_CN")).toBe("zh-CN");
    expect(lintLanguageOf("de")).toBeNull();
  });
});
