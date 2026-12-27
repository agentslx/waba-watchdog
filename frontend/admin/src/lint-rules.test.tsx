// Lint rule editor over the MSW fake (`templates` admin routes).
import { ADMIN_MESSAGES, type AdminLocale } from "@waba/i18n";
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

describe("Lint rules", () => {
  it("lists the rules of a language and switches language in the URL", async () => {
    const api = start("/lint-rules");
    render(<App />);
    const user = userEvent.setup();

    const table = await screen.findByRole("table", { name: en.lintRules.tableLabel.replace("{language}", "English") });
    expect(within(table).getByText("promotion")).toBeInTheDocument();
    expect(within(table).getAllByText(en.lintRules.defaultRule).length).toBe(3);

    await user.selectOptions(screen.getByLabelText(en.lintRules.languageLabel), "vi");
    await waitFor(() => expect(window.location.search).toBe("?language=vi"));
    expect(await screen.findByRole("table", { name: en.lintRules.tableLabel.replace("{language}", "Tiếng Việt") })).toBeInTheDocument();
    expect(api.requests).toContain("/templates/admin/lint-rules?language=vi");
  });

  it("edits a rule's terms with a reason and records it in the audit log", async () => {
    const api = start("/lint-rules?language=en&open=promotion");
    render(<App />);
    const user = userEvent.setup();

    const drawer = await screen.findByRole("dialog", { name: en.lintRules.editTitle });
    const terms = within(drawer).getByLabelText(en.lintRules.termsLabel);
    expect(terms).toHaveValue("special offer\nflash sale");
    await user.type(terms, "\nclearance");
    await user.selectOptions(within(drawer).getByLabelText(en.lintRules.severityLabel), "medium");
    await user.type(within(drawer).getByLabelText(en.lintRules.reasonLabel), "Seasonal wording");
    await user.click(within(drawer).getByRole("button", { name: en.lintRules.save }));

    expect(await screen.findByText(en.lintRules.saved.replace("{id}", "promotion"))).toBeInTheDocument();
    const saved = api.lintRules.get("en")!.find((r) => r.id === "promotion")!;
    expect(saved).toMatchObject({ terms: ["special offer", "flash sale", "clearance"], severity: "medium", updated_by: "op@watchdog.example" });
    expect(api.audit.at(-1)).toMatchObject({ action: "lint_rule.set", target: "lint_rule.en.promotion", reason: "Seasonal wording" });
    expect(window.location.search).toBe("?language=en");
  });

  it("creates a rule after client checks, and shows a backend error code translated", async () => {
    const api = start("/lint-rules?language=pt-BR&open=new");
    render(<App />);
    const user = userEvent.setup();

    const drawer = await screen.findByRole("dialog", { name: en.lintRules.newTitle.replace("{language}", "Português (Brasil)") });
    await user.type(within(drawer).getByLabelText(en.lintRules.idLabel), "Bad Id");
    await user.click(within(drawer).getByRole("button", { name: en.lintRules.create }));
    expect(within(drawer).getByText(en.lintRules.idInvalid)).toBeInTheDocument();
    expect(within(drawer).getByText(en.lintRules.termsRequired)).toBeInTheDocument();
    expect(within(drawer).getByText(en.lintRules.rewriteRequired)).toBeInTheDocument();

    await user.clear(within(drawer).getByLabelText(en.lintRules.idLabel));
    await user.type(within(drawer).getByLabelText(en.lintRules.idLabel), "frete");
    await user.selectOptions(within(drawer).getByLabelText(en.lintRules.kindLabel), "pattern");
    await user.type(within(drawer).getByLabelText(en.lintRules.termsLabel), "\\d*");
    await user.type(within(drawer).getByLabelText(en.lintRules.rewriteLabel), "Informe apenas o status do pedido.");
    await user.click(within(drawer).getByRole("button", { name: en.lintRules.create }));
    expect(await within(drawer).findByText(en.errors.lint_rule_invalid_pattern)).toBeInTheDocument();

    await user.clear(within(drawer).getByLabelText(en.lintRules.termsLabel));
    await user.type(within(drawer).getByLabelText(en.lintRules.termsLabel), "frete\\s+grátis");
    await user.click(within(drawer).getByRole("button", { name: en.lintRules.create }));
    expect(await screen.findByText(en.lintRules.saved.replace("{id}", "frete"))).toBeInTheDocument();
    expect(api.lintRules.get("pt-BR")!.find((r) => r.id === "frete")).toMatchObject({ kind: "pattern", terms: ["frete\\s+grátis"] });
  });

  it("deletes a rule after confirmation (Vietnamese UI)", async () => {
    const api = start("/lint-rules?language=zh-CN&open=urgency", "vi");
    render(<App />);
    const user = userEvent.setup();

    const drawer = await screen.findByRole("dialog", { name: vi.lintRules.editTitle });
    await user.click(within(drawer).getByRole("button", { name: vi.lintRules.delete }));
    await user.click(within(drawer).getByRole("button", { name: vi.lintRules.deleteConfirmButton }));
    expect(await screen.findByText(vi.lintRules.deleted.replace("{id}", "urgency"))).toBeInTheDocument();
    expect(api.lintRules.get("zh-CN")!.map((r) => r.id)).toEqual(["promotion", "emoji"]);
    expect(api.audit.at(-1)).toMatchObject({ action: "lint_rule.delete", target: "lint_rule.zh-CN.urgency" });
  });
});
