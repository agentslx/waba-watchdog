// Tech Provider Data Mode: Meta Embedded Signup in the onboarding wizard (every locale)
// and in settings, against the MSW-mocked ingest API. The Facebook JS SDK is replaced by
// a stub: `FB.login` records its options, posts Meta's session info message (origin
// www.facebook.com) and answers with the authorization code, or with a cancel.
// `make fe-e2e` builds with a fake NEXT_PUBLIC_META_APP_ID / NEXT_PUBLIC_META_CONFIG_ID.
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import type { Page } from "@playwright/test";
import { MOCK_SIGNUP } from "../test/mock-api";
import { expect, test } from "./fixtures";

const FACEBOOK_SDK = "https://connect.facebook.net/en_US/sdk.js";

const STUB = `
window.__fb = { init: null, logins: [], outcome: window.__fbOutcome || "finish" };
window.FB = {
  init: (o) => { window.__fb.init = o; },
  login: (cb, o) => {
    window.__fb.logins.push(o);
    const finish = window.__fb.outcome === "finish";
    const data = finish
      ? { type: "WA_EMBEDDED_SIGNUP", event: "FINISH", version: 3, data: { waba_id: ${JSON.stringify(MOCK_SIGNUP.wabaId)}, phone_number_id: ${JSON.stringify(MOCK_SIGNUP.phoneNumberId)} } }
      : { type: "WA_EMBEDDED_SIGNUP", event: "CANCEL", version: 3, data: { current_step: "WABA_SETUP" } };
    setTimeout(() => {
      window.dispatchEvent(new MessageEvent("message", { origin: "https://www.facebook.com", data: JSON.stringify(data) }));
      cb(finish ? { status: "connected", authResponse: { code: ${JSON.stringify(MOCK_SIGNUP.code)} } } : { status: "unknown", authResponse: null });
    }, 10);
  },
};
`;

interface FbStub {
  init: { appId: string; version: string } | null;
  logins: { config_id: string; response_type: string; override_default_response_type: boolean }[];
}

async function stubFacebook(page: Page, outcome: "finish" | "cancel" = "finish") {
  await page.addInitScript((o) => {
    (window as unknown as { __fbOutcome: string }).__fbOutcome = o;
  }, outcome);
  await page.route(FACEBOOK_SDK, (route) => route.fulfill({ contentType: "text/javascript", body: STUB }));
}

const fbState = (page: Page) => page.evaluate(() => (window as unknown as { __fb: FbStub }).__fb);

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`onboarding connects a WABA with Meta's one-click signup (${locale})`, async ({ page, signIn, api }) => {
    api.setFeature("tech_provider", true);
    await stubFacebook(page);
    const email = `signup-${locale.toLowerCase()}@acme.example`;
    await signIn(email, { onboarded: false });
    await page.goto(`/${locale}/onboarding/`);

    await page.getByRole("button", { name: m.techProvider.start }).click();
    await expect(page.getByText(m.connections.connectedTitle)).toBeVisible();
    await expect(page.getByText("Acme Support")).toBeVisible();

    const fb = await fbState(page);
    expect(fb.init).toMatchObject({ appId: "1234567890", version: "v24.0" });
    expect(fb.logins).toEqual([
      expect.objectContaining({ config_id: "9876543210", response_type: "code", override_default_response_type: true }),
    ]);
    const profile = api.profile(email)!;
    expect(api.connections.get(profile.workspace.id)).toEqual([expect.objectContaining({ data_mode: "tech_provider" })]);

    await page.getByRole("button", { name: m.onboarding.continue }).click();
    await expect(page.getByLabel(m.workspaceSettings.currencyLabel, { exact: true })).toHaveValue("EUR");
  });
}

test("one-click signup stays hidden while the flag is off", async ({ page, signIn }) => {
  const m = APP_MESSAGES.en;
  await signIn("signup-off@acme.example", { onboarded: false });
  await page.goto("/en/onboarding/");
  await expect(page.getByText(m.connections.setupQuestion)).toBeVisible();
  await expect(page.getByRole("button", { name: m.techProvider.start })).toHaveCount(0);
});

test("settings: a closed Meta window is not an error, the card has no token rotation", async ({ page, signIn, api }) => {
  api.setFeature("tech_provider", true);
  await stubFacebook(page, "cancel");
  const m = APP_MESSAGES.en;
  await signIn("signup-settings@acme.example");
  await page.goto("/en/settings/");
  const section = page.getByRole("region", { name: m.connections.sectionTitle });
  await section.getByRole("button", { name: m.connections.add }).click();

  await section.getByRole("button", { name: m.techProvider.start }).click();
  await expect(section.getByText(m.techProvider.cancelled)).toBeVisible();

  await page.evaluate(() => {
    (window as unknown as { __fb: { outcome: string } }).__fb.outcome = "finish";
  });
  await section.getByRole("button", { name: m.techProvider.start }).click();
  await expect(section.getByText(m.connections.connectedTitle)).toBeVisible();
  const card = section.getByRole("listitem", { name: m.connections.connectionTitle });
  await expect(card.getByText(m.connections.dataMode.tech_provider)).toBeVisible();
  await expect(card.getByRole("button", { name: m.connections.rotate })).toHaveCount(0);
  await expect(card.getByRole("button", { name: m.webhook.setUp })).toHaveCount(0);
});
