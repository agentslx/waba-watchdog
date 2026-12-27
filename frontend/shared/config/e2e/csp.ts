// Playwright: the e2e server sends the built security headers (`serve -c
// ../.serve-headers.json`, see scripts/security-headers.mjs), so every suite runs
// under the real CSP. This collects what the browser refused; the fixture fails
// the test when anything was.

/** The part of a Playwright BrowserContext used here (no Playwright dependency). */
interface ConsoleSource {
  on(event: "console", listener: (message: { text(): string }) => void): unknown;
}

/** Starts collecting CSP violations reported in the console of every page of `context`. */
export function collectCspViolations(context: ConsoleSource): string[] {
  const found: string[] = [];
  context.on("console", (message) => {
    const text = message.text();
    if (/Content Security Policy/i.test(text)) found.push(text);
  });
  return found;
}
