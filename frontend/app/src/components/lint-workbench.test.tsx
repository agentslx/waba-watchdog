// Lint page body against the MSW-mocked `templates` API.
import { APP_MESSAGES, type AppLocale } from "@waba/i18n";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { FeaturesProvider } from "@/lib/features";
import { segments, variablesOf } from "@/lib/lint-api";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { LintWorkbench } from "./lint-workbench";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";

function renderLint(locale: AppLocale = "en") {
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
      <FeaturesProvider>
        <LintWorkbench />
      </FeaturesProvider>
    </AuthContext.Provider>,
  );
}

// `{{` is a key descriptor in user-event: `{{` types one `{`.
const aiLeft = (n: number) =>
  APP_MESSAGES.en.lint.ai.usage.remaining.replace("{remaining}", String(n)).replace("{limit}", "20");

const typed = (s: string) => s.replace(/[{[]/g, (c) => c + c);

describe("LintWorkbench", () => {
  it("lints a pasted draft with samples and highlights each finding with why and a rewrite", async () => {
    const m = APP_MESSAGES.en.lint;
    renderLint();
    const user = userEvent.setup();
    expect(await screen.findByText("Lints this month: 0. Unlimited on your Plan.")).toBeInTheDocument();

    await user.type(screen.getByLabelText(m.bodyLabel), typed("Hi {{1}}, our special offer: {{2}}"));
    await user.type(screen.getByLabelText("Sample for variable 1"), "Ana");
    await user.type(screen.getByLabelText("Sample for variable 2"), "hurry");
    await user.click(screen.getByRole("button", { name: m.submit }));

    expect(await screen.findByText(m.verdict.likely_marketing.title)).toBeInTheDocument();
    expect(api.lints[0]).toMatchObject({
      language: "en",
      draft: { body: "Hi {{1}}, our special offer: {{2}}", buttons: [] },
      samples: { "1": "Ana", "2": "hurry" },
    });
    // Highlighted in place, in the body and in the sample.
    const marks = screen.getAllByText("special offer", { selector: "mark" });
    expect(marks.length).toBeGreaterThan(0);
    expect(screen.getAllByText("hurry", { selector: "mark" }).length).toBeGreaterThan(0);
    // Each finding explains why and suggests a rewrite.
    const list = screen.getByRole("heading", { name: "2 findings" }).parentElement!;
    expect(within(list).getByText(m.signals.promotion.why)).toBeInTheDocument();
    expect(within(list).getByText("Rewrite for promotion")).toBeInTheDocument();
    expect(within(list).getByText("Sample for variable 2")).toBeInTheDocument();
    expect(screen.getByText("Lints this month: 1. Unlimited on your Plan.")).toBeInTheDocument();
  });

  it("asks for a body before running", async () => {
    const m = APP_MESSAGES.en.lint;
    renderLint();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: m.submit }));
    expect(await screen.findByText(m.bodyRequired)).toBeInTheDocument();
    expect(api.lints).toHaveLength(0);
  });

  it("shows a clean result in Vietnamese", async () => {
    const m = APP_MESSAGES.vi.lint;
    renderLint("vi");
    const user = userEvent.setup();
    expect(screen.getByLabelText(m.languageLabel)).toHaveValue("vi");
    await user.type(screen.getByLabelText(m.bodyLabel), "Đơn hàng của bạn đã được gửi đi.");
    await user.click(screen.getByRole("button", { name: m.submit }));
    expect(await screen.findByText(m.verdict.looks_utility.title)).toBeInTheDocument();
  });

  it("blocks a used-up monthly Lint Entitlement with an upgrade link", async () => {
    const m = APP_MESSAGES.en;
    renderLint();
    api.setLintLimit(EMAIL, 0);
    const user = userEvent.setup();
    await user.type(screen.getByLabelText(m.lint.bodyLabel), "Your order shipped.");
    await user.click(screen.getByRole("button", { name: m.lint.submit }));
    const alert = await screen.findByRole("alert");
    expect(within(alert).getByText(m.lint.refused.lint_limit_reached.title)).toBeInTheDocument();
    expect(within(alert).getByText(m.errors.lint_limit_reached)).toBeInTheDocument();
    expect(within(alert).getByRole("link", { name: m.lint.refused.upgrade })).toHaveAttribute("href", "/plan/pricing");
    expect(await screen.findByText(m.lint.usage.remaining.replace("{remaining}", "0").replace("{limit}", "0"))).toBeInTheDocument();
  });

  it("adds an AI review: rule findings first, then the polled AI findings marked AI", async () => {
    const m = APP_MESSAGES.en.lint;
    renderLint();
    const user = userEvent.setup();
    expect(await screen.findByText(aiLeft(20))).toBeInTheDocument();
    expect(screen.getByLabelText(m.ai.toggleLabel)).toBeChecked();
    await user.type(screen.getByLabelText(m.bodyLabel), "Your order shipped. See our new collection, special offer inside.");
    await user.click(screen.getByRole("button", { name: m.submit }));

    expect((await screen.findAllByText(m.ai.running)).length).toBeGreaterThan(0);
    expect(api.lints[0]).toMatchObject({ ai: true });
    expect(await screen.findByText(m.ai.doneTitle, {}, { timeout: 8000 })).toBeInTheDocument();
    expect(screen.getByText("The AI review added 1 finding.")).toBeInTheDocument();
    expect(screen.getByTestId("finding-ai")).toHaveTextContent(m.ai.badge);
    expect(screen.getByText("AI rewrite for ai")).toBeInTheDocument();
    expect(screen.getAllByText("new collection", { selector: "mark" }).length).toBeGreaterThan(0);
    expect(screen.getByText(aiLeft(19))).toBeInTheDocument();
  });

  it("a failed AI review says so and keeps the rule findings", async () => {
    const m = APP_MESSAGES.en.lint;
    renderLint();
    api.setAiOutcome("timed_out");
    const user = userEvent.setup();
    await screen.findByText(aiLeft(20));
    await user.type(screen.getByLabelText(m.bodyLabel), "Hurry, your order shipped.");
    await user.click(screen.getByRole("button", { name: m.submit }));
    expect(await screen.findByText(m.ai.failed.title, {}, { timeout: 8000 })).toBeInTheDocument();
    expect(screen.getByText(`${m.ai.failed.timed_out} ${m.ai.failed.notCounted}`)).toBeInTheDocument();
    expect(screen.getByText(m.verdict.likely_marketing.title)).toBeInTheDocument();
    expect(screen.getByText(aiLeft(20))).toBeInTheDocument();
  });

  it("hides the AI review when the ai_lint feature is off; the rules still run", async () => {
    const m = APP_MESSAGES.en.lint;
    api.setFeature("ai_lint", false);
    renderLint();
    const user = userEvent.setup();
    expect(await screen.findByText("Lints this month: 0. Unlimited on your Plan.")).toBeInTheDocument();
    await waitFor(() => expect(api.featureReads).toBe(1));
    expect(screen.queryByLabelText(m.ai.toggleLabel)).not.toBeInTheDocument();
    await user.type(screen.getByLabelText(m.bodyLabel), "Your order shipped.");
    await user.click(screen.getByRole("button", { name: m.submit }));
    expect(await screen.findByText(m.verdict.looks_utility.title)).toBeInTheDocument();
    expect(api.lints[0]?.ai).toBeUndefined();
    expect(screen.queryByText(m.ai.running)).not.toBeInTheDocument();
  });

  it("says Lint is not available when the lint_rules feature is off", async () => {
    const m = APP_MESSAGES.vi.lint;
    api.setFeature("lint_rules", false);
    renderLint("vi");
    expect(await screen.findByText(m.disabled.title)).toBeInTheDocument();
    expect(screen.getByText(m.disabled.body)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: m.submit })).not.toBeInTheDocument();
  });

  it("a Lint refused as feature_disabled switches the page to not available", async () => {
    const m = APP_MESSAGES.en.lint;
    renderLint();
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText(m.bodyLabel), "Your order shipped.");
    api.setFeature("lint_rules", false);
    await user.click(screen.getByRole("button", { name: m.submit }));
    expect(await screen.findByText(m.disabled.title)).toBeInTheDocument();
    expect(api.lints).toHaveLength(0);
  });

  it("without a model or AI Lints in the Plan only the rules run, with the reason shown", async () => {
    const m = APP_MESSAGES.en.lint;
    api.seed(EMAIL);
    api.setAiAvailable(false);
    renderLint();
    expect(await screen.findByText(m.ai.unavailable)).toBeInTheDocument();
    expect(screen.getByLabelText(m.ai.toggleLabel)).toBeDisabled();
    const user = userEvent.setup();
    await user.type(screen.getByLabelText(m.bodyLabel), "Your order shipped.");
    await user.click(screen.getByRole("button", { name: m.submit }));
    expect(await screen.findByText(m.verdict.looks_utility.title)).toBeInTheDocument();
    expect(api.lints[0]?.ai).toBeUndefined();
  });

  it("shows when AI review is not in the Plan, with an upgrade link", async () => {
    const m = APP_MESSAGES.en.lint;
    api.seed(EMAIL);
    api.setAiLimit(EMAIL, null);
    renderLint();
    expect(await screen.findByText(m.ai.usage.notIncluded)).toBeInTheDocument();
    expect(screen.getByLabelText(m.ai.toggleLabel)).toBeDisabled();
    expect(screen.getByRole("link", { name: m.refused.upgrade })).toHaveAttribute("href", "/plan/pricing");
  });

  it("refuses when the Plan has no Lint", async () => {
    const m = APP_MESSAGES.en;
    renderLint();
    api.setLintLimit(EMAIL, null);
    const user = userEvent.setup();
    await user.type(screen.getByLabelText(m.lint.bodyLabel), "Your order shipped.");
    await user.click(screen.getByRole("button", { name: m.lint.submit }));
    expect(await screen.findByText(m.lint.refused.lint_not_in_plan.title)).toBeInTheDocument();
  });
});

describe("lint helpers", () => {
  it("finds variables in order of first use", () => {
    expect(variablesOf("{{1}} and {{ 2 }} and {{1}}", "{{order_id}}")).toEqual(["1", "2", "order_id"]);
  });

  it("splits text at code point offsets, keeping overlaps", () => {
    expect(segments("a🎉bcd", [{ start: 1, end: 3 }, { start: 2, end: 4 }])).toEqual([
      { text: "a", findings: [] },
      { text: "🎉", findings: [0] },
      { text: "b", findings: [0, 1] },
      { text: "c", findings: [1] },
      { text: "d", findings: [] },
    ]);
  });
});
