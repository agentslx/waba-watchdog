// Two-step verification (TOTP) in the admin portal over the MSW-mocked auth +
// admin API: sign-in step 2, forced enrollment, Google + TOTP, Profile page.
import { MOCK_CODE, MOCK_TOTP_CODE, MOCK_TOTP_KEY, mockRecoveryCodes } from "@saas-template/auth/testing";
import { ADMIN_MESSAGES, type AdminLocale } from "@saas-template/i18n";
import { render, screen, within } from "@testing-library/react";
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
  window.history.replaceState(null, "", "/workspaces");
  return api;
}

describe.each(["en", "vi"] as const)("two-step verification (%s)", (locale) => {
  const m = ADMIN_MESSAGES[locale];

  async function signInWithCode(email: string) {
    render(<App authMode="email" />);
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText(m.auth.emailLabel), email);
    await user.click(screen.getByRole("button", { name: m.auth.sendCode }));
    await user.type(await screen.findByLabelText(m.auth.codeLabel), MOCK_CODE);
    return user;
  }

  it("asks for the authenticator code after the email code", async () => {
    const api = start(locale);
    api.auth.seedUser(OP, ["admin"], { totp: true });
    const user = await signInWithCode(OP);
    expect(await screen.findByRole("heading", { name: m.mfa.challengeTitle })).toBeInTheDocument();
    await user.type(screen.getByLabelText(m.mfa.codeLabel), "000000");
    expect(await screen.findByText(m.mfa.invalidCode)).toBeInTheDocument();
    await user.type(screen.getByLabelText(m.mfa.codeLabel), MOCK_TOTP_CODE);
    expect(await screen.findByRole("heading", { level: 1, name: m.workspaces.title })).toBeInTheDocument();
  });

  it("accepts a recovery code instead, and can start over", async () => {
    const api = start(locale);
    api.auth.seedUser(OP, ["admin"], { totp: true });
    const user = await signInWithCode(OP);
    await user.click(await screen.findByRole("button", { name: m.mfa.startOver }));
    expect(await screen.findByRole("heading", { name: m.auth.signInTitle })).toBeInTheDocument();

    await user.type(await screen.findByLabelText(m.auth.emailLabel), OP);
    await user.click(screen.getByRole("button", { name: m.auth.sendCode }));
    await user.type(await screen.findByLabelText(m.auth.codeLabel), MOCK_CODE);
    await user.click(await screen.findByRole("button", { name: m.mfa.useRecoveryCode }));
    await user.type(screen.getByLabelText(m.mfa.recoveryLabel), mockRecoveryCodes(1)[0]!);
    await user.click(screen.getByRole("button", { name: m.mfa.verify }));
    expect(await screen.findByRole("heading", { level: 1, name: m.workspaces.title })).toBeInTheDocument();
  });

  it("makes an admin without TOTP enroll before anything else", async () => {
    const api = start(locale);
    api.seed("ann@acme.example");
    api.auth.seedUser(OP, ["admin"]);
    const user = await signInWithCode(OP);
    expect(await screen.findByRole("heading", { name: m.mfa.enrollTitle })).toBeInTheDocument();
    expect(screen.queryByRole("navigation", { name: m.nav.label })).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: m.mfa.enrollStart }));
    expect(await screen.findByRole("img", { name: m.mfa.qrLabel })).toBeInTheDocument();
    expect(screen.getByText(MOCK_TOTP_KEY.replace(/(.{4})/g, "$1 ").trim())).toBeInTheDocument();

    await user.type(screen.getByLabelText(m.mfa.confirmStep), "000000");
    await user.click(screen.getByRole("button", { name: m.mfa.confirm }));
    expect(await screen.findByText(m.mfa.invalidCode)).toBeInTheDocument();

    await user.type(screen.getByLabelText(m.mfa.confirmStep), MOCK_TOTP_CODE);
    await user.click(screen.getByRole("button", { name: m.mfa.confirm }));
    const list = await screen.findByRole("list", { name: m.mfa.recoveryListLabel });
    expect(within(list).getAllByRole("listitem")).toHaveLength(10);
    const proceed = screen.getByRole("button", { name: m.mfa.continue });
    expect(proceed).toBeDisabled();
    await user.click(screen.getByLabelText(m.mfa.savedConfirm));
    await user.click(proceed);
    expect(await screen.findByRole("heading", { level: 1, name: m.workspaces.title })).toBeInTheDocument();
    expect(api.auth.user(OP)?.totp).toBe(true);
  });

  it("shows step 2 when Google sign-in comes back with auth_mfa=required", async () => {
    const api = start(locale);
    api.auth.seedUser(OP, ["admin"], { totp: true });
    api.auth.pendingMfaEmail = OP;
    window.history.replaceState(null, "", "/users?auth_mfa=required");
    render(<App authMode="email" />);
    expect(await screen.findByRole("heading", { name: m.mfa.challengeTitle })).toBeInTheDocument();
    expect(window.location.search).toBe("");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText(m.mfa.codeLabel), MOCK_TOTP_CODE);
    expect(await screen.findByRole("heading", { level: 1, name: m.users.title })).toBeInTheDocument();
  });

  it("asks to sign in again when the session skipped two-step verification", async () => {
    const api = start(locale);
    api.auth.seedUser(OP, ["admin"], { totp: true });
    api.auth.startSession(OP, ["admin"], { mfa: false });
    render(<App authMode="email" />);
    expect(await screen.findByRole("heading", { name: m.mfa.requiredTitle })).toBeInTheDocument();
  });

  it("Profile page: new Recovery Codes, then turning TOTP off sends to enrollment", async () => {
    const api = start(locale);
    api.auth.startSession(OP, ["admin"]);
    // The old /security address still opens the Profile page.
    window.history.replaceState(null, "", "/security");
    render(<App authMode="email" />);
    expect(await screen.findByRole("heading", { level: 1, name: m.profile.title })).toBeInTheDocument();
    expect(window.location.pathname).toBe("/profile");
    expect(await screen.findByText(m.security.statusOn)).toBeInTheDocument();
    const user = userEvent.setup();

    const [regenerate] = screen.getAllByLabelText(m.security.codeLabel);
    await user.type(regenerate!, "000000");
    await user.click(screen.getByRole("button", { name: m.security.regenerate }));
    expect(await screen.findByText(m.mfa.invalidCode)).toBeInTheDocument();
    await user.clear(regenerate!);
    await user.type(regenerate!, MOCK_TOTP_CODE);
    await user.click(screen.getByRole("button", { name: m.security.regenerate }));
    const list = await screen.findByRole("list", { name: m.mfa.recoveryListLabel });
    expect(within(list).getByText(mockRecoveryCodes(2)[0]!)).toBeInTheDocument();
    await user.click(screen.getByLabelText(m.mfa.savedConfirm));
    await user.click(screen.getByRole("button", { name: m.security.done }));

    expect(await screen.findByText(m.security.statusOn)).toBeInTheDocument();
    const fields = screen.getAllByLabelText(m.security.codeLabel);
    await user.type(fields[1]!, MOCK_TOTP_CODE);
    await user.click(screen.getByRole("button", { name: m.security.disable }));
    expect(await screen.findByRole("heading", { name: m.mfa.enrollTitle })).toBeInTheDocument();
    expect(api.auth.user(OP)?.totp).toBe(false);
  });
});
