// Playwright fixtures: every test runs under the built CSP (the e2e server sends
// the security headers); anything the browser refused fails the test.
import { expect, test as base } from "@playwright/test";
import { collectCspViolations } from "@saas-template/config/e2e-csp";

export const test = base.extend<{ csp: void }>({
  csp: [
    async ({ context }, use) => {
      const violations = collectCspViolations(context);
      await use();
      expect(violations).toEqual([]);
    },
    { auto: true },
  ],
});

export { expect } from "@playwright/test";
