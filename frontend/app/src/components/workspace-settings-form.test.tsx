// Onboarding form against the MSW-mocked API.
import { APP_MESSAGES } from "@waba/i18n";
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, expect, it } from "vitest";
import { ProfileProvider } from "@/lib/profile";
import { AuthContext } from "@/lib/auth/context";
import { devIdentity, devToken } from "@/lib/auth/dev-token";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { router } from "../../test/router";
import { WorkspaceSettingsForm } from "./workspace-settings-form";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const EMAIL = "owner@acme.example";

function renderForm(locale: "en" | "vi", variant: "onboarding" | "settings" = "onboarding") {
  const profile = api.seed(EMAIL, { onboarded: false });
  const token = devToken(devIdentity(EMAIL, false));
  const auth = { status: "signedIn" as const, email: EMAIL, getToken: async () => token, signOut: async () => {}, signOutEverywhere: async () => {}, mfaPending: false, store: null };
  renderIn(
    locale,
    <AuthContext.Provider value={auth}>
      <ProfileProvider initial={structuredClone(profile)}>
        <WorkspaceSettingsForm variant={variant} />
      </ProfileProvider>
    </AuthContext.Provider>,
  );
}

it("saves time zone, currency and language, then opens the app in that language", async () => {
  const m = APP_MESSAGES.vi;
  renderForm("vi");
  const user = userEvent.setup();
  await user.selectOptions(screen.getByLabelText(m.workspaceSettings.timezoneLabel), "Asia/Jakarta");
  await user.selectOptions(screen.getByLabelText(m.workspaceSettings.currencyLabel), "VND");
  await user.selectOptions(screen.getByLabelText(m.workspaceSettings.languageLabel), "pt-BR");
  await user.click(screen.getByRole("button", { name: m.workspaceSettings.submitOnboarding }));

  await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/", { locale: "pt-BR" }));
  expect(api.profile(EMAIL)!.workspace).toMatchObject({
    timezone: "Asia/Jakarta",
    currency: "VND",
    onboarding_completed: true,
  });
  expect(api.profile(EMAIL)!.user.language).toBe("pt-BR");
});

it("keeps the default currency open when the user does not pick one", async () => {
  renderForm("en");
  const user = userEvent.setup();
  let sent: Record<string, unknown> = {};
  server.use(
    http.patch("*/workspace", async ({ request }) => {
      sent = (await request.json()) as Record<string, unknown>;
      return HttpResponse.json({ ...api.profile(EMAIL)!, workspace: { ...api.profile(EMAIL)!.workspace, ...sent } });
    }),
  );
  await user.click(screen.getByRole("button", { name: APP_MESSAGES.en.workspaceSettings.submitOnboarding }));
  await waitFor(() => expect(router.replace).toHaveBeenCalled());
  expect(sent).not.toHaveProperty("currency");
  expect(sent).toMatchObject({ onboarding_completed: true });
});

it("shows a rejected field's translated error next to it", async () => {
  const m = APP_MESSAGES.vi;
  renderForm("vi");
  server.use(http.patch("*/workspace", () => HttpResponse.json({ code: "invalid_timezone" }, { status: 422 })));
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: m.workspaceSettings.submitOnboarding }));

  expect(await screen.findByText(m.errors.invalid_timezone)).toBeInTheDocument();
  expect(screen.getByLabelText(m.workspaceSettings.timezoneLabel)).toHaveAttribute("aria-invalid", "true");
  expect(router.replace).not.toHaveBeenCalled();
});

it("starts at the Workspace time zone (UTC) and offers the browser's zone in one click", async () => {
  const m = APP_MESSAGES.en;
  const browserZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  renderForm("en");
  const zone = screen.getByLabelText(m.workspaceSettings.timezoneLabel);
  expect(zone).toHaveValue("UTC");
  if (browserZone && browserZone !== "UTC") {
    await userEvent.setup().click(screen.getByRole("button", { name: new RegExp(m.workspaceSettings.useBrowserZone.split("(")[0]!.trim()) }));
    expect(zone).toHaveValue(browserZone);
  }
});

it("Workspace settings do not hold the language (it is on the Profile page)", () => {
  const m = APP_MESSAGES.en;
  renderForm("en", "settings");
  expect(screen.queryByLabelText(m.workspaceSettings.languageLabel)).not.toBeInTheDocument();
  expect(screen.getByLabelText(m.workspaceSettings.currencyLabel)).toBeInTheDocument();
});
