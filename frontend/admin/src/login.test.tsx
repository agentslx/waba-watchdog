// Email-code login of the admin portal (same login as the app) over the
// MSW-mocked auth + admin API. The backend decides on the admin role.
import { MOCK_CODE } from "@waba/auth/testing";
import { ADMIN_MESSAGES, type AdminLocale } from "@waba/i18n";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { MockApi } from "../test/mock-api";
import { App } from "./app";
import { LOCALE_STORAGE_KEY } from "./i18n";

const server = setupServer();
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => server.resetHandlers());
afterAll(() => server.close());

const OP = "op@watchdog.example";

function start(locale: AdminLocale) {
  const api = new MockApi();
  server.use(...api.handlers());
  window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  return api;
}

describe.each(["en", "vi"] as const)("email code login (%s)", (locale) => {
  const m = ADMIN_MESSAGES[locale];

  async function signInWithCode(email: string, code = MOCK_CODE) {
    render(<App authMode="email" />);
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText(m.auth.emailLabel), email);
    await user.click(screen.getByRole("button", { name: m.auth.sendCode }));
    await user.type(await screen.findByLabelText(m.auth.codeLabel), code);
    return user;
  }

  it("lets an operator with the admin role in", async () => {
    const api = start(locale);
    api.seed("ann@acme.example");
    api.auth.seedUser(OP, ["admin"]);
    await signInWithCode(OP);
    expect(await screen.findByRole("heading", { level: 1, name: m.workspaces.title })).toBeInTheDocument();
    expect(await screen.findByText("ann@acme.example")).toBeInTheDocument();
    expect(api.auth.sent).toEqual([{ email: OP, locale }]);
  });

  it("refuses a verified user without the admin role", async () => {
    start(locale);
    await signInWithCode("ann@acme.example");
    expect(await screen.findByRole("heading", { name: m.auth.forbiddenTitle })).toBeInTheDocument();
  });

  it("explains a wrong code", async () => {
    start(locale);
    await signInWithCode(OP, "000000");
    expect(await screen.findByText(m.errors.invalid_code)).toBeInTheDocument();
  });

  it("restores the session on load and signs out", async () => {
    const api = start(locale);
    api.auth.startSession(OP, ["admin"]);
    render(<App authMode="email" />);
    expect(await screen.findByRole("heading", { level: 1, name: m.workspaces.title })).toBeInTheDocument();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: m.auth.signOut }));
    expect(await screen.findByRole("heading", { name: m.auth.signInTitle })).toBeInTheDocument();
    expect(api.auth.calls.logout).toBe(1);
    expect(api.auth.signedInEmail).toBeNull();
  });

  it("refreshes an expired access token once and keeps working", async () => {
    const api = start(locale);
    api.seed("ann@acme.example");
    api.auth.startSession(OP, ["admin"]);
    render(<App authMode="email" />);
    await screen.findByText("ann@acme.example");
    api.auth.expireAccessTokens();
    const user = userEvent.setup();
    await user.click(screen.getByRole("link", { name: m.nav.users }));
    expect(await screen.findByRole("heading", { level: 1, name: m.users.title })).toBeInTheDocument();
    expect(await screen.findByText("ann@acme.example")).toBeInTheDocument();
    expect(api.auth.calls.refresh).toBe(2);
  });
});
