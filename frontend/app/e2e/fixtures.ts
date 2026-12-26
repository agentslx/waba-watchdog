// Playwright fixtures: the API is mocked with MSW (@msw/playwright) over a
// fresh MockApi per test; `signIn` stores a dev-auth identity before the page
// loads (the static build under test uses NEXT_PUBLIC_AUTH_MODE=dev).
import { defineNetworkFixture, type NetworkFixture } from "@msw/playwright";
import { test as base } from "@playwright/test";
import { DEV_AUTH_STORAGE_KEY, devIdentity } from "../src/lib/auth/dev-token";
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
  signIn: async ({ context, api }, use) => {
    await use(async (email, options) => {
      api.seed(email, options);
      const identity = devIdentity(email, false);
      await context.addInitScript(
        ([key, value]) => window.localStorage.setItem(key, value),
        [DEV_AUTH_STORAGE_KEY, JSON.stringify(identity)] as const,
      );
    });
  },
});

export { expect } from "@playwright/test";
