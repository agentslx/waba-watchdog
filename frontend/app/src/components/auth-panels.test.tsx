// Sign-up gating with the API mocked by MSW (msw/node).
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { DevAuthProvider } from "@/lib/auth/dev-auth";
import { DEV_AUTH_STORAGE_KEY } from "@/lib/auth/dev-token";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { router } from "../../test/router";
import { SignUpPanel } from "./auth-panels";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

describe.each(APP_LOCALES)("sign-up (%s)", (locale) => {
  const m = APP_MESSAGES[locale];

  async function submit(email: string) {
    renderIn(
      locale,
      <DevAuthProvider>
        <SignUpPanel />
      </DevAuthProvider>,
    );
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText(m.auth.emailLabel), email);
    await user.click(screen.getByRole("button", { name: m.auth.continue }));
  }

  it("rejects a disposable email with a translated message and creates no session", async () => {
    await submit("someone@10minutemail.com");
    expect(await screen.findByText(m.errors.disposable_email)).toBeInTheDocument();
    expect(screen.getByLabelText(m.auth.emailLabel)).toHaveAttribute("aria-invalid", "true");
    expect(window.localStorage.getItem(DEV_AUTH_STORAGE_KEY)).toBeNull();
    expect(router.replace).not.toHaveBeenCalled();
  });

  it("signs up a work email and continues to onboarding", async () => {
    await submit("Ops@Acme.example");
    await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/onboarding"));
    expect(JSON.parse(window.localStorage.getItem(DEV_AUTH_STORAGE_KEY)!).email).toBe("ops@acme.example");
  });
});

it("asks for a valid address before calling the API", async () => {
  const m = APP_MESSAGES.en;
  renderIn(
    "en",
    <DevAuthProvider>
      <SignUpPanel />
    </DevAuthProvider>,
  );
  const user = userEvent.setup();
  await user.type(await screen.findByLabelText(m.auth.emailLabel), "not-an-email");
  await user.click(screen.getByRole("button", { name: m.auth.continue }));
  expect(await screen.findByText(m.errors.invalid_email)).toBeInTheDocument();
});
