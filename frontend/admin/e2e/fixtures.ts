// Playwright fixtures: the admin and auth APIs are mocked with MSW
// (@msw/playwright) over a fresh MockApi per test. The build under test uses
// the email-code login; `signIn` gives the browser a live session (the mock's
// refresh cookie) and stores the UI language before the page loads.
import { defineNetworkFixture, type NetworkFixture } from "@msw/playwright";
import { expect, test as base } from "@playwright/test";
import { collectCspViolations } from "@saas-template/config/e2e-csp";
import type { AdminLocale } from "@saas-template/i18n";
import { LOCALE_STORAGE_KEY } from "../src/i18n";
import { MockApi } from "../test/mock-api";

interface Fixtures {
  api: MockApi;
  network: NetworkFixture;
  csp: void;
  /** Signs in as `email` (admin role unless `admin: false`) with UI language `locale`. */
  signIn(email: string, options?: { admin?: boolean; locale?: AdminLocale }): Promise<void>;
}

export const test = base.extend<Fixtures>({
  // Playwright requires an object pattern here, even when empty.
  // eslint-disable-next-line no-empty-pattern
  api: async ({}, use) => {
    await use(new MockApi());
  },
  // Every test runs under the built CSP; anything the browser refused fails it.
  csp: [
    async ({ context }, use) => {
      const violations = collectCspViolations(context);
      await use();
      expect(violations).toEqual([]);
    },
    { auto: true },
  ],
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
    await use(async (email, { admin = true, locale = "en" } = {}) => {
      api.auth.startSession(email, admin ? ["admin"] : []);
      await context.addInitScript(([key, lang]) => window.localStorage.setItem(key, lang), [LOCALE_STORAGE_KEY, locale] as const);
    });
  },
});

export { expect } from "@playwright/test";
