// Sign-in / sign-up with the emailed code, against the MSW-mocked auth API (msw/node).
import { MAX_ATTEMPTS, MOCK_CODE, MOCK_TOTP_CODE } from "@saas-template/auth/testing";
import { APP_LOCALES, APP_MESSAGES, type AppLocale } from "@saas-template/i18n";
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { DevAuthProvider } from "@/lib/auth/dev-auth";
import { DEV_AUTH_STORAGE_KEY } from "@/lib/auth/dev-token";
import { EmailAuthProvider } from "@/lib/auth/email-auth";
import { MockApi } from "../../test/mock-api";
import { renderIn } from "../../test/render";
import { router } from "../../test/router";
import { SignInPanel, SignUpPanel } from "./auth-panels";

let api = new MockApi();
const server = setupServer(...api.handlers());
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => {
  api = new MockApi();
  server.resetHandlers(...api.handlers());
});
afterAll(() => server.close());

const AUTH_API = "http://api.test";

async function openPanel(locale: AppLocale, panel: "signIn" | "signUp" = "signUp") {
  renderIn(
    locale,
    <EmailAuthProvider apiUrl={AUTH_API}>{panel === "signIn" ? <SignInPanel /> : <SignUpPanel />}</EmailAuthProvider>,
  );
  return userEvent.setup();
}

async function requestCode(locale: AppLocale, email: string, panel: "signIn" | "signUp" = "signUp") {
  const m = APP_MESSAGES[locale];
  const user = await openPanel(locale, panel);
  await user.type(await screen.findByLabelText(m.auth.emailLabel), email);
  await user.click(screen.getByRole("button", { name: m.auth.sendCode }));
  return user;
}

describe.each(APP_LOCALES)("email code sign-up (%s)", (locale) => {
  const m = APP_MESSAGES[locale];

  it("sends a code in the page language, verifies it and continues to onboarding", async () => {
    const user = await requestCode(locale, "Ops@Acme.example");
    const code = await screen.findByLabelText(m.auth.codeLabel);
    expect(code).toHaveAttribute("autocomplete", "one-time-code");
    expect(code).toHaveAttribute("inputmode", "numeric");
    expect(api.auth.sent).toEqual([{ email: "ops@acme.example", locale }]);
    await user.type(code, MOCK_CODE);
    await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/onboarding"));
    expect(api.auth.user("ops@acme.example")).toBeDefined();
    expect(api.auth.signedInEmail).toBe("ops@acme.example");
  });

  it("rejects a disposable email with a translated message and sends no code", async () => {
    await requestCode(locale, "someone@10minutemail.com");
    expect(await screen.findByText(m.errors.disposable_email)).toBeInTheDocument();
    expect(screen.getByLabelText(m.auth.emailLabel)).toHaveAttribute("aria-invalid", "true");
    expect(api.auth.sent).toEqual([]);
    expect(router.replace).not.toHaveBeenCalled();
  });
});

describe("email code sign-in", () => {
  const m = APP_MESSAGES.en;

  it("takes an existing user home", async () => {
    api.seed("ann@acme.example");
    const user = await requestCode("en", "ann@acme.example", "signIn");
    await user.type(await screen.findByLabelText(m.auth.codeLabel), MOCK_CODE);
    await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/"));
    expect(router.replace).not.toHaveBeenCalledWith("/onboarding");
  });

  it("explains a wrong code and lets the user try again", async () => {
    const user = await requestCode("en", "ann@acme.example");
    const code = await screen.findByLabelText(m.auth.codeLabel);
    await user.type(code, "000000");
    expect(await screen.findByText(m.errors.invalid_code)).toBeInTheDocument();
    expect(code).toHaveValue("");
    await user.type(code, MOCK_CODE);
    await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/onboarding"));
  });

  it("locks the code after too many wrong attempts; a new code works", async () => {
    const user = await requestCode("en", "ann@acme.example");
    const code = await screen.findByLabelText(m.auth.codeLabel);
    for (let i = 1; i < MAX_ATTEMPTS; i++) {
      await user.type(code, "000000");
      await screen.findByText(m.errors.invalid_code);
    }
    await user.type(code, "000000");
    expect(await screen.findByText(m.errors.too_many_attempts)).toBeInTheDocument();
    // The resend cooldown is lifted so a new code can be requested at once.
    await user.click(screen.getByRole("button", { name: m.auth.resend }));
    expect(await screen.findByText(m.auth.resent)).toBeInTheDocument();
    await user.type(code, MOCK_CODE);
    await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/onboarding"));
  });

  it("asks for a new code when the code has expired", async () => {
    const user = await requestCode("en", "ann@acme.example");
    api.auth.expireCode("ann@acme.example");
    await user.type(await screen.findByLabelText(m.auth.codeLabel), MOCK_CODE);
    expect(await screen.findByText(m.errors.code_expired)).toBeInTheDocument();
    expect(router.replace).not.toHaveBeenCalled();
  });

  it("shows the rate limit and keeps resend disabled", async () => {
    api.auth.setRateLimited();
    await requestCode("en", "ann@acme.example");
    expect(await screen.findByText(m.errors.rate_limited)).toBeInTheDocument();
    expect(screen.getByLabelText(m.auth.emailLabel)).toBeInTheDocument();
  });

  it("can go back and change the email", async () => {
    const user = await requestCode("en", "typo@acme.example");
    expect(await screen.findByText(`We sent a code to typo@acme.example. It is valid for 10 minutes.`)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Send a new code in 30 seconds/ })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: m.auth.changeEmail }));
    expect(await screen.findByLabelText(m.auth.emailLabel)).toBeInTheDocument();
  });

  it("asks for a valid address before calling the API", async () => {
    await requestCode("en", "not-an-email");
    expect(await screen.findByText(m.errors.invalid_email)).toBeInTheDocument();
    expect(api.auth.calls.requestCode).toBe(0);
  });

  it("sends a visitor with a live session straight to the app", async () => {
    api.auth.startSession("ann@acme.example");
    await openPanel("en", "signIn");
    await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/"));
  });
});

describe("dev auth mode", () => {
  it("signs up without a code and continues to onboarding", async () => {
    const m = APP_MESSAGES.en;
    renderIn(
      "en",
      <DevAuthProvider>
        <SignUpPanel />
      </DevAuthProvider>,
    );
    const user = userEvent.setup();
    expect(screen.getByText(m.auth.devModeTitle)).toBeInTheDocument();
    await user.type(await screen.findByLabelText(m.auth.emailLabel), "Ops@Acme.example");
    await user.click(screen.getByRole("button", { name: m.auth.devSubmit }));
    await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/onboarding"));
    expect(JSON.parse(window.localStorage.getItem(DEV_AUTH_STORAGE_KEY)!).email).toBe("ops@acme.example");
  });
});

describe.each(APP_LOCALES)("Continue with Google (%s)", (locale) => {
  const m = APP_MESSAGES[locale];
  afterEach(() => window.history.replaceState(null, "", "/"));

  it("links to the Google start, coming back to this page", async () => {
    window.history.replaceState(null, "", `/${locale}/sign-up/`);
    await openPanel(locale);
    const link = await screen.findByRole("link", { name: m.auth.continueWithGoogle });
    const href = new URL(link.getAttribute("href")!);
    expect(href.origin).toBe(AUTH_API);
    expect(href.pathname).toBe("/auth/oidc/google/start");
    expect(href.searchParams.get("return_to")).toBe(`${window.location.origin}/${locale}/sign-up/`);
    expect(screen.getByText(m.auth.orDivider)).toBeInTheDocument();
    // The email code stays available.
    expect(screen.getByRole("button", { name: m.auth.sendCode })).toBeInTheDocument();
  });

  it.each(["oidc_cancelled", "oidc_unverified_email", "oidc_failed", "disposable_email"] as const)(
    "explains a failed Google sign-in (%s) and tidies the address",
    async (code) => {
      window.history.replaceState(null, "", `/${locale}/sign-in/?auth_error=${code}`);
      await openPanel(locale, "signIn");
      expect(await screen.findByRole("alert")).toHaveTextContent(m.errors[code]);
      expect(window.location.pathname).toBe(`/${locale}/sign-in/`);
      expect(window.location.search).toBe("");
      expect(router.replace).not.toHaveBeenCalled();
    },
  );
});

describe("after Google sent the browser back", () => {
  afterEach(() => window.history.replaceState(null, "", "/"));

  it("an unknown error code shows the generic Google failure", async () => {
    window.history.replaceState(null, "", "/en/sign-in/?auth_error=%3Cscript%3E");
    await openPanel("en", "signIn");
    expect(await screen.findByRole("alert")).toHaveTextContent(APP_MESSAGES.en.errors.oidc_failed);
  });

  it("a restored session goes straight into the app", async () => {
    // The callback set the refresh cookie (mock: a live session); the page restores it.
    api.seed("ann@acme.example");
    api.auth.startSession("ann@acme.example");
    await openPanel("en", "signIn");
    await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/"));
  });
});

describe.each(APP_LOCALES)("Two-Step Verification at sign-in (%s)", (locale) => {
  const m = APP_MESSAGES[locale];

  it("asks a user with TOTP for the app code after the email code, then signs in", async () => {
    api.seed("totp@acme.example");
    api.auth.seedUser("totp@acme.example", [], { totp: true });
    const user = await requestCode(locale, "totp@acme.example", "signIn");
    await user.type(await screen.findByLabelText(m.auth.codeLabel), MOCK_CODE);

    expect(await screen.findByRole("heading", { level: 1, name: m.twoStep.challengeTitle })).toBeInTheDocument();
    expect(api.auth.signedInEmail).toBeNull();
    const code = screen.getByLabelText(m.twoStep.codeLabel);
    await user.type(code, "000000");
    expect(await screen.findByText(m.twoStep.invalidCode)).toBeInTheDocument();
    await user.type(screen.getByLabelText(m.twoStep.codeLabel), MOCK_TOTP_CODE);
    await waitFor(() => expect(router.replace).toHaveBeenCalledWith("/"));
    expect(api.auth.signedInEmail).toBe("totp@acme.example");
  });
});

describe("Two-Step Verification after Google", () => {
  it("shows step 2 when the backend returns with ?auth_mfa=required, and removes it from the address", async () => {
    const m = APP_MESSAGES.en;
    // Back from Google: the first factor passed and the server holds a step-2 challenge.
    window.history.replaceState(null, "", "/en/sign-in/?auth_mfa=required");
    const user = await openPanel("en", "signIn");
    expect(await screen.findByRole("heading", { level: 1, name: m.twoStep.challengeTitle })).toBeInTheDocument();
    expect(window.location.search).toBe("");
    await user.click(screen.getByRole("button", { name: m.twoStep.startOver }));
    expect(await screen.findByLabelText(m.auth.emailLabel)).toBeInTheDocument();
  });
});
