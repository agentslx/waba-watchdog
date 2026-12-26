// Playwright fixtures: the API is mocked with MSW (@msw/playwright) over a
// fresh MockApi per test. The static build under test uses the email-code auth
// mode; `signIn` gives the browser a live session (the mock's refresh cookie),
// so the page restores it through POST /auth/refresh on load.
import { defineNetworkFixture, type NetworkFixture } from "@msw/playwright";
import { test as base } from "@playwright/test";
import { MockApi } from "../test/mock-api";

interface Fixtures {
  api: MockApi;
  network: NetworkFixture;
  /** Signs in as `email` (an onboarded account unless `onboarded: false`). */
  signIn(email: string, options?: Parameters<MockApi["seed"]>[1]): Promise<void>;
}

export const test = base.extend<Fixtures>({
  // Playwright requires an object pattern here, even when empty.
  // eslint-disable-next-line no-empty-pattern
  api: async ({}, use) => {
    await use(new MockApi());
  },
  network: [
    async ({ context, api }, use) => {
      const network = defineNetworkFixture({ context, handlers: api.handlers() });
      await network.enable();
      await use(network);
      await network.disable();
    },
    { auto: true },
  ],
  signIn: async ({ api }, use) => {
    await use(async (email, options) => {
      api.seed(email, options);
      api.auth.startSession(email);
    });
  },
});

export { expect } from "@playwright/test";
