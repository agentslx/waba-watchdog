// Connect a WABA in Polling mode (onboarding wizard step, every locale) and manage
// Meta App Connections in Workspace settings (Webhook mode, connection health),
// against the MSW-mocked ingest API.
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import { META_TOKENS, MOCK_APP } from "../test/mock-api";
import { expect, test } from "./fixtures";

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`onboarding connects a WABA and preselects its currency (${locale})`, async ({ page, signIn, api }) => {
    const email = `wizard-${locale.toLowerCase()}@acme.example`;
    await signIn(email, { onboarded: false });
    await page.goto(`/${locale}/onboarding/`);
    await expect(page.getByRole("heading", { level: 2, name: m.onboarding.connectTitle })).toBeVisible();

    await page.getByLabel(m.connections.setup.bsp).check();
    await expect(page.getByText(m.connections.adviceTitle)).toBeVisible();
    await expect(page.getByRole("heading", { name: m.connections.guideTitle })).toBeVisible();
    await page.getByLabel(m.connections.tokenLabel, { exact: true }).fill(META_TOKENS.readOnly);
    await page.getByRole("button", { name: m.connections.connect, exact: true }).click();
    await expect(page.getByText(m.connections.connectedTitle)).toBeVisible();
    await expect(page.getByText("Acme Support")).toBeVisible();
    await expect(page.getByText(META_TOKENS.readOnly)).toHaveCount(0);

    await page.getByRole("button", { name: m.onboarding.continue }).click();
    await expect(page.getByLabel(m.workspaceSettings.currencyLabel, { exact: true })).toHaveValue("EUR");
    await page.getByRole("button", { name: m.workspaceSettings.submitOnboarding }).click();
    await expect(page).toHaveURL(`/${locale}/`);
    const profile = api.profile(email)!;
    expect(profile.workspace).toMatchObject({ currency: "EUR", onboarding_completed: true });
    expect(api.connections.get(profile.workspace.id)).toHaveLength(1);
  });
}

test("settings: add a connection, rotate its token, remove it", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en;
  const c = m.connections;
  await signIn("settings@acme.example");
  await page.goto("/en/settings/");
  const section = page.getByRole("region", { name: c.sectionTitle });
  await expect(section.getByText(c.empty)).toBeVisible();

  await section.getByRole("button", { name: c.add }).click();
  await section.getByLabel(c.setup.direct).check();
  await expect(section.getByText(c.adviceWebhookLater)).toBeVisible();
  await section.getByLabel(c.tokenLabel, { exact: true }).fill(META_TOKENS.taken);
  await section.getByRole("button", { name: c.connect, exact: true }).click();
  await expect(section.getByRole("alert").filter({ hasText: m.errors.waba_already_connected })).toBeVisible();
  await section.getByLabel(c.tokenLabel, { exact: true }).fill(META_TOKENS.readOnly);
  await section.getByRole("button", { name: c.connect, exact: true }).click();
  await expect(section.getByText(c.connectedTitle)).toBeVisible();
  await section.getByRole("button", { name: c.cancel }).click();

  const card = section.getByRole("listitem", { name: c.connectionTitle });
  await expect(card.getByText("Token ending in 0001")).toBeVisible();
  await card.getByRole("button", { name: c.rotate }).click();
  await card.getByLabel(c.newTokenLabel).fill(META_TOKENS.readOnly2);
  await card.getByRole("button", { name: c.saveToken }).click();
  await expect(section.getByText(c.rotated)).toBeVisible();
  await expect(card.getByText("Token ending in 0002")).toBeVisible();

  await card.getByRole("button", { name: c.remove, exact: true }).click();
  await card.getByRole("button", { name: c.removeConfirm }).click();
  await expect(section.getByText(c.removed)).toBeVisible();
  await expect(section.getByText(c.empty)).toBeVisible();
  expect(api.connections.get(api.profile("settings@acme.example")!.workspace.id)).toEqual([]);
});

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`waba_connections off: onboarding has no connect step (${locale})`, async ({ page, signIn, api }) => {
    api.setFeature("waba_connections", false);
    const email = `noconnect-${locale.toLowerCase()}@acme.example`;
    await signIn(email, { onboarded: false });
    await page.goto(`/${locale}/onboarding/`);
    await expect(page.getByRole("heading", { level: 2, name: m.onboarding.settingsTitle })).toBeVisible();
    await expect(page.getByText(m.onboarding.descriptionSettingsOnly)).toBeVisible();
    await expect(page.getByRole("heading", { name: m.onboarding.connectTitle })).toHaveCount(0);
    await expect(page.getByLabel(m.connections.setup.bsp)).toHaveCount(0);
    await page.getByRole("button", { name: m.workspaceSettings.submitOnboarding }).click();
    await expect(page).toHaveURL(`/${locale}/`);
    expect(api.profile(email)!.workspace.onboarding_completed).toBe(true);
  });
}

test("waba_connections off: settings has no connections section", async ({ page, signIn, api }) => {
  const m = APP_MESSAGES.en;
  api.setFeature("waba_connections", false);
  await signIn("settings-off@acme.example");
  await page.goto("/en/settings/");
  await expect(page.getByRole("heading", { name: m.settings.workspaceTitle, exact: true })).toBeVisible();
  await expect.poll(() => api.featureReads).toBeGreaterThan(0);
  await expect(page.getByRole("region", { name: m.connections.sectionTitle })).toHaveCount(0);
});

for (const locale of APP_LOCALES) {
  const m = APP_MESSAGES[locale];

  test(`settings: switch a connection to Webhook mode and see its health (${locale})`, async ({ page, signIn, api }) => {
    const email = `webhook-${locale.toLowerCase()}@acme.example`;
    await signIn(email);
    api.seedConnection(email);
    await page.goto(`/${locale}/settings/`);
    const card = page.getByRole("region", { name: m.connections.sectionTitle }).getByRole("listitem", { name: m.connections.connectionTitle });
    await expect(card.getByText(m.health.title, { exact: true })).toBeVisible();
    await expect(card.getByText(m.health.state.healthy, { exact: true })).toBeVisible();

    await card.getByRole("button", { name: m.webhook.setUp }).click();
    await card.getByLabel(m.webhook.appIdLabel, { exact: true }).fill(MOCK_APP.id);
    await card.getByLabel(m.webhook.appSecretLabel, { exact: true }).fill(MOCK_APP.secret);
    await card.getByRole("button", { name: m.webhook.save }).click();

    await expect(card.getByLabel(m.webhook.urlLabel, { exact: true })).toHaveValue(/\/webhooks\/meta\/conn-\d+$/);
    await expect(card.getByLabel(m.webhook.verifyTokenLabel, { exact: true })).toHaveValue(/^fakeverifytoken\d{4}$/);
    await expect(card.getByText("message_template_quality_update")).toBeVisible();
    await expect(card.getByText(m.health.state.awaiting_first_event, { exact: true })).toBeVisible();
    await expect(card.getByText(m.connections.dataMode.webhook, { exact: true })).toBeVisible();
    await expect(page.getByText(MOCK_APP.secret)).toHaveCount(0);
  });
}
