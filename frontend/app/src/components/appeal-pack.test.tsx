// Appeal Pack (ticket 37) against the MSW-mocked `templates` API: the printable pack
// (countdown, snapshots, history, evidence, filing guide), CSV export, the AI appeal text
// (on, off by flag, failed), the Plan and flag refusals, and links from the Template views.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { FeaturesProvider } from "@/lib/features";
import { appealPackCsv, type AppealPack } from "@/lib/appeal-api";
import { MOCK_APPEAL_TEXT, MOCK_TEMPLATES, MockApi, mockAppealPack } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { AppealPackView } from "./appeal-pack";
import { TemplateDetail } from "./template-detail";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
  window.history.replaceState(null, "", "/");
});
afterAll(() => server.close());

const EMAIL = "appeal@acme.example";
const m = APP_MESSAGES.en.appealPack;

function renderAt(query: string, ui = <AppealPackView />, locale: AppLocale = "en") {
  window.history.replaceState(null, "", `/${locale}/templates/appeal/?${query}`);
  if (!api.profile(EMAIL)) api.seed(EMAIL);
  api.seedConnection(EMAIL);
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

describe("AppealPackView", () => {
  it("shows the pack with countdown, snapshots, evidence and the filing guide", async () => {
    renderAt("id=3004");
    expect(await screen.findByText(/^53 days /)).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: m.snapshots.title })).toBeInTheDocument();
    expect(screen.getByText(m.snapshots.before)).toBeInTheDocument();
    expect(screen.getByText(m.snapshots.unchanged)).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: m.history.title })).toBeInTheDocument();
    expect(screen.getByText(APP_MESSAGES.en.lint.verdict.looks_utility.title)).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: m.guide.title })).toBeInTheDocument();
    expect(screen.getByText(m.advisory)).toBeInTheDocument();
    expect((screen.getByLabelText(m.text.label) as HTMLTextAreaElement).value).toContain("shipping_notice");
    expect(screen.getByRole("button", { name: m.actions.print })).toBeInTheDocument();
  });

  it("drafts the appeal text with AI and polls until done", async () => {
    renderAt("id=3004&revision=2");
    await userEvent.click(await screen.findByRole("button", { name: m.text.aiButton }));
    await waitFor(() => expect((screen.getByLabelText(m.text.label) as HTMLTextAreaElement).value).toBe(MOCK_APPEAL_TEXT), {
      timeout: 8000,
    });
    expect(screen.getByText(m.text.aiDone)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: m.text.useTemplate }));
    expect((screen.getByLabelText(m.text.label) as HTMLTextAreaElement).value).toContain("[Your name]");
  }, 12_000);

  it("keeps the fill-in text when the AI draft fails", async () => {
    api.setAiOutcome("provider_error");
    renderAt("id=3004");
    await userEvent.click(await screen.findByRole("button", { name: m.text.aiButton }));
    expect(await screen.findByText(m.text.aiFailed, {}, { timeout: 8000 })).toBeInTheDocument();
    expect((screen.getByLabelText(m.text.label) as HTMLTextAreaElement).value).toContain("[Your name]");
  }, 12_000);

  it("hides AI drafting while its flag is off", async () => {
    api.setFeature("appeal_pack_ai_text", false);
    renderAt("id=3004");
    await screen.findByText(/^53 days /);
    expect(screen.queryByRole("button", { name: m.text.aiButton })).not.toBeInTheDocument();
  });

  it("says why AI drafting is out of reach", async () => {
    api.seed(EMAIL);
    api.setAiLimit(EMAIL, null);
    renderAt("id=3004");
    expect(await screen.findByText(m.text.aiState.not_in_plan)).toBeInTheDocument();
  });

  it("offers an upgrade when the Plan has no Appeal Pack", async () => {
    api.setAppealPackInPlan(false);
    renderAt("id=3004");
    expect(await screen.findByText(m.notInPlanTitle)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: m.upgrade })).toHaveAttribute("href", "/plan/pricing");
  });

  it("shows not available while the flag is off", async () => {
    api.setFeature("appeal_pack", false);
    renderAt("id=3004");
    expect(await screen.findByText(m.disabledTitle)).toBeInTheDocument();
  });

  it("explains a Template without a Reclassification", async () => {
    renderAt("id=3002");
    expect(await screen.findByText(m.notFoundTitle)).toBeInTheDocument();
  });

  it("is shown in every locale", async () => {
    renderAt("id=3004", <AppealPackView />, "vi");
    expect(await screen.findByRole("heading", { name: APP_MESSAGES.vi.appealPack.guide.title })).toBeInTheDocument();
  });
});

describe("Appeal Pack links and exports", () => {
  it("links a reclassified Template to its Appeal Pack", async () => {
    renderAt("id=3004", <TemplateDetail />);
    const link = await screen.findByRole("link", { name: m.open });
    expect(link.getAttribute("href")).toContain("/templates/appeal?id=3004");
  });

  it("exports the pack as CSV with quoted cells and no formulas", () => {
    const pack = { ...mockAppealPack(MOCK_TEMPLATES[1]!, null, 1_798_600_000)!, ai: { state: "disabled" }, draft: null } as AppealPack;
    const csv = appealPackCsv(pack, '=HYPERLINK("x"), [Your name]');
    const lines = csv.trim().split("\r\n");
    expect(lines[0]).toBe("section,date,revision,item,value");
    expect(csv).toContain("template,,,name,shipping_notice");
    expect(csv).toContain("reclassification,");
    expect(csv).toContain("content_before,");
    expect(csv).toContain(`appeal_text,,,text,"'=HYPERLINK(""x""), [Your name]"`);
  });
});
