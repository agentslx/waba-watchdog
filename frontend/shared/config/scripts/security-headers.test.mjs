// Security headers of the static sites. Run: pnpm --filter @waba/config test
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, it } from "node:test";
import { inlineScriptHashes, pagesHeadersFile, securityHeaders, sentryTarget, serveConfig } from "./security-headers.mjs";

const csp = (headers) => headers["Content-Security-Policy"];
const directive = (headers, name) =>
  csp(headers)
    .split("; ")
    .find((d) => d.startsWith(`${name} `))
    ?.split(" ")
    .slice(1) ?? [];

describe("every site", () => {
  for (const site of ["app", "admin", "landing"]) {
    it(`${site}: no framing, no sniffing, short referrer, no plugins`, () => {
      const h = securityHeaders(site, {});
      assert.equal(h["X-Frame-Options"], "DENY");
      assert.equal(h["X-Content-Type-Options"], "nosniff");
      assert.equal(h["Referrer-Policy"], "strict-origin-when-cross-origin");
      assert.deepEqual(directive(h, "frame-ancestors"), ["'none'"]);
      assert.deepEqual(directive(h, "object-src"), ["'none'"]);
      assert.deepEqual(directive(h, "base-uri"), ["'self'"]);
      assert.ok(!csp(h).includes("unsafe-eval"));
    });
  }
});

describe("app", () => {
  const env = {
    NEXT_PUBLIC_API_URL: "https://api.watchdog.example/",
    NEXT_PUBLIC_GA4_MEASUREMENT_ID: "G-E2ETEST000",
    NEXT_PUBLIC_POSTHOG_KEY: "phc_test",
    NEXT_PUBLIC_CLARITY_PROJECT_ID: "e2eclarity",
    NEXT_PUBLIC_SENTRY_DSN: "https://pubkey@o1.ingest.de.sentry.io/42",
  };

  it("allows the API origin from env, and localhost only when a URL is unset", () => {
    const set = securityHeaders("app", {
      ...env,
      NEXT_PUBLIC_AUTH_API_URL: "https://api.watchdog.example",
      NEXT_PUBLIC_BILLING_API_URL: "https://api.watchdog.example",
      NEXT_PUBLIC_TEMPLATES_API_URL: "https://api.watchdog.example",
    });
    assert.ok(directive(set, "connect-src").includes("https://api.watchdog.example"));
    assert.ok(!directive(set, "connect-src").includes("http://localhost:*"));
    assert.ok(directive(securityHeaders("app", {}), "connect-src").includes("http://localhost:*"));
    // Unset per-Lambda URLs follow NEXT_PUBLIC_API_URL, like the app config.
    assert.ok(!directive(securityHeaders("app", env), "connect-src").includes("http://localhost:*"));
  });

  it("loads Paddle.js and its checkout frame", () => {
    const h = securityHeaders("app", {});
    assert.ok(directive(h, "script-src").includes("https://cdn.paddle.com"));
    assert.deepEqual(directive(h, "frame-src"), ["https://buy.paddle.com", "https://sandbox-buy.paddle.com"]);
  });

  it("loads the Facebook JS SDK only when Embedded Signup is configured", () => {
    const off = securityHeaders("app", {});
    assert.ok(!csp(off).includes("facebook"));
    const on = securityHeaders("app", { NEXT_PUBLIC_META_APP_ID: "1234567890" });
    assert.ok(directive(on, "script-src").includes("https://connect.facebook.net"));
    assert.ok(directive(on, "frame-src").includes("https://www.facebook.com"));
    assert.ok(directive(on, "connect-src").includes("https://graph.facebook.com"));
    assert.ok(!csp(securityHeaders("landing", { PUBLIC_META_APP_ID: "1234567890" })).includes("facebook"));
  });

  it("allows analytics hosts only for configured providers", () => {
    const none = securityHeaders("app", {});
    assert.ok(!csp(none).includes("googletagmanager") && !csp(none).includes("clarity") && !csp(none).includes("posthog"));
    const all = securityHeaders("app", env);
    assert.ok(directive(all, "script-src").includes("https://*.googletagmanager.com"));
    assert.ok(directive(all, "script-src").includes("https://*.clarity.ms"));
    assert.ok(directive(all, "script-src").includes("https://eu-assets.i.posthog.com"));
    assert.ok(directive(all, "connect-src").includes("https://eu.i.posthog.com"));
    assert.ok(directive(all, "connect-src").includes("https://*.google-analytics.com"));
  });

  it("sends errors and CSP reports to Sentry when a DSN is set", () => {
    const h = securityHeaders("app", env);
    assert.ok(directive(h, "connect-src").includes("https://o1.ingest.de.sentry.io"));
    assert.deepEqual(directive(h, "report-uri"), ["https://o1.ingest.de.sentry.io/api/42/security/?sentry_key=pubkey"]);
    assert.equal(sentryTarget("not a dsn"), null);
  });

  it("can ship the policy report-only", () => {
    const h = securityHeaders("app", { CSP_REPORT_ONLY: "1" });
    assert.equal(h["Content-Security-Policy"], undefined);
    assert.ok(h["Content-Security-Policy-Report-Only"].includes("frame-ancestors 'none'"));
  });
});

describe("admin and landing", () => {
  it("admin: no third-party scripts or frames, no analytics, no inline script by default", () => {
    const h = securityHeaders("admin", { VITE_API_URL: "https://api.watchdog.example", VITE_GA4_MEASUREMENT_ID: "G-X1234" });
    assert.deepEqual(directive(h, "script-src"), ["'self'"]);
    assert.deepEqual(directive(h, "frame-src"), ["'none'"]);
    assert.ok(directive(h, "connect-src").includes("https://api.watchdog.example"));
  });

  it("landing: inline scripts by hash, never 'unsafe-inline'", () => {
    const dir = mkdtempSync(join(tmpdir(), "headers-"));
    mkdirSync(join(dir, "vi"));
    writeFileSync(
      join(dir, "index.html"),
      '<script>document.documentElement.classList.add("js");</script><script type="application/ld+json">{"a":1}</script><script src="/x.js"></script>',
    );
    writeFileSync(join(dir, "vi", "index.html"), '<script>document.documentElement.classList.add("js");</script>');
    const hashes = inlineScriptHashes(dir);
    assert.equal(hashes.length, 1);
    const h = securityHeaders("landing", { PUBLIC_CLARITY_PROJECT_ID: "abc123" }, hashes);
    assert.deepEqual(directive(h, "script-src"), ["'self'", hashes[0], "https://*.clarity.ms"]);
  });
});

it("writes the same headers for Cloudflare Pages and for the local `serve`", () => {
  const h = securityHeaders("admin", {});
  const file = pagesHeadersFile(h);
  assert.ok(file.startsWith("/*\n  Content-Security-Policy: default-src 'self'"));
  assert.equal(serveConfig(h).headers[0].headers.length, Object.keys(h).length);
});
