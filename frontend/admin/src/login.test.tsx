// Email-code login of the admin portal (same login as the app) over the
// MSW-mocked auth + admin API. The backend decides on the admin role.
import { MOCK_CODE, MOCK_TOTP_CODE } from "@saas-template/auth/testing";
import { ADMIN_MESSAGES, type AdminLocale } from "@saas-template/i18n";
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

  it("lets an operator with the admin role and two-step verification in", async () => {
    const api = start(locale);
    api.seed("ann@acme.example");
    api.auth.seedUser(OP, ["admin"], { totp: true });
    const user = await signInWithCode(OP);
    await user.type(await screen.findByLabelText(m.mfa.codeLabel), MOCK_TOTP_CODE);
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
    await user.click(screen.getByRole("link", { name: new RegExp(m.nav.profile) }));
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

  it("offers Continue with Google, coming back to this page", async () => {
    start(locale);
    window.history.replaceState(null, "", "/users?q=ann");
    render(<App authMode="email" />);
    const link = await screen.findByRole("link", { name: m.auth.continueWithGoogle });
    const href = new URL(link.getAttribute("href")!);
    expect(href.pathname).toBe("/auth/oidc/google/start");
    expect(href.searchParams.get("return_to")).toBe(`${window.location.origin}/users?q=ann`);
    expect(screen.getByText(m.auth.orDivider)).toBeInTheDocument();
  });

  it.each([
    ["oidc_cancelled", m.errors.oidc_cancelled],
    ["oidc_unverified_email", m.errors.oidc_unverified_email],
    ["oidc_failed", m.errors.oidc_failed],
    ["something_else", m.errors.oidc_failed],
  ])("explains a failed Google sign-in (%s)", async (code, message) => {
    start(locale);
    window.history.replaceState(null, "", `/users?auth_error=${code}`);
    render(<App authMode="email" />);
    expect(await screen.findByRole("alert")).toHaveTextContent(message);
    expect(window.location.search).toBe("");
  });
});
