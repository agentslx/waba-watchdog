// Playwright fixtures: the admin API is mocked with MSW (@msw/playwright)
// over a fresh MockApi per test; `signIn` stores a dev-auth identity and the
// UI language before the page loads (the build under test uses VITE_AUTH_MODE=dev).
import { defineNetworkFixture, type NetworkFixture } from "@msw/playwright";
import { test as base } from "@playwright/test";
import type { AdminLocale } from "@waba/i18n";
import { LOCALE_STORAGE_KEY } from "../src/i18n";
import { DEV_AUTH_STORAGE_KEY, devIdentity } from "../src/lib/auth/dev-token";
import { MockApi } from "../test/mock-api";

interface Fixtures {
  api: MockApi;
  network: NetworkFixture;
  /** Signs in as `email` (admin role unless `admin: false`) with UI language `locale`. */
  signIn(email: string, options?: { admin?: boolean; locale?: AdminLocale }): Promise<void>;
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
  signIn: async ({ context }, use) => {
    await use(async (email, { admin = true, locale = "en" } = {}) => {
      const identity = JSON.stringify(devIdentity(email, admin));
      await context.addInitScript(
        ([authKey, auth, localeKey, lang]) => {
          window.localStorage.setItem(authKey, auth);
          window.localStorage.setItem(localeKey, lang);
        },
        [DEV_AUTH_STORAGE_KEY, identity, LOCALE_STORAGE_KEY, locale] as const,
      );
    });
  },
});

export { expect } from "@playwright/test";
