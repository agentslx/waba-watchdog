#!/usr/bin/env node
// Security headers of the static sites (Cloudflare Pages `_headers`), built from the
// same public build env the bundles get, so the CSP names the real API origins.
// Usage (after the site build): write-security-headers <app|admin|landing> <outDir>
// Writes `<outDir>/_headers` (Cloudflare Pages) and `<pkg>/.serve-headers.json`
// (`serve -c`, so Playwright runs every e2e suite under the same headers).
//
// CSP per site:
// - script-src: self + third parties the site loads at run time (Paddle.js in the
//   app; GA4 / Clarity / PostHog only when configured, they load after consent;
//   the Facebook JS SDK for Meta Embedded Signup only when NEXT_PUBLIC_META_APP_ID is set).
//   Inline scripts: the app (Next static export) streams per-page RSC payloads in
//   inline scripts, which no static host can nonce, so it needs 'unsafe-inline';
//   admin and landing get the sha256 of each inline script found in the build.
// - connect-src: self + API origins (env, else any localhost port like the code's
//   defaults) + the Sentry ingest origin from the DSN + analytics endpoints.
// - frame-ancestors 'none' everywhere (no clickjacking of admin or app actions).
// - With a Sentry DSN, violations are reported to Sentry's security endpoint.
// CSP_REPORT_ONLY=1 sends the policy as Content-Security-Policy-Report-Only.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, realpathSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const SITES = ["app", "admin", "landing"];

/** Env prefix of each site's public build vars. */
const PREFIX = { app: "NEXT_PUBLIC_", admin: "VITE_", landing: "PUBLIC_" };

/** API base URL vars of each site (the bundles fall back to localhost ports when unset). */
const API_VARS = {
  app: ["API_URL", "AUTH_API_URL", "BILLING_API_URL", "TEMPLATES_API_URL", "INGEST_API_URL", "ALERTS_API_URL"],
  admin: ["API_URL", "AUTH_API_URL", "BILLING_API_URL", "SPEND_API_URL", "TEMPLATES_API_URL", "ALERTS_API_URL"],
  landing: [],
};

const ANALYTICS_SITES = new Set(["app", "landing"]);
const GA4 = {
  script: ["https://*.googletagmanager.com"],
  connect: ["https://*.google-analytics.com", "https://*.analytics.google.com", "https://*.googletagmanager.com"],
  img: ["https://*.google-analytics.com", "https://*.googletagmanager.com"],
};
const CLARITY = {
  script: ["https://*.clarity.ms"],
  connect: ["https://*.clarity.ms"],
  img: ["https://*.clarity.ms", "https://c.bing.com"],
};
const POSTHOG_DEFAULT_HOST = "https://eu.i.posthog.com";
// Paddle.js v2 (developer.paddle.com, "Content Security Policy"): script and styles
// from the CDN, checkout in an iframe on buy.paddle.com, API calls on *.paddle.com.
const PADDLE = {
  script: ["https://cdn.paddle.com"],
  style: ["https://cdn.paddle.com"],
  connect: ["https://*.paddle.com"],
  img: ["https://*.paddle.com"],
  frame: ["https://buy.paddle.com", "https://sandbox-buy.paddle.com"],
};

// Facebook JS SDK for Meta Embedded Signup (Tech Provider Data Mode, app only, when
// NEXT_PUBLIC_META_APP_ID is set): the SDK script, its cross-domain frames and the
// signup popup's calls back to facebook.com and the Graph API.
const FACEBOOK = {
  script: ["https://connect.facebook.net"],
  connect: ["https://www.facebook.com", "https://graph.facebook.com"],
  img: ["https://www.facebook.com"],
  frame: ["https://www.facebook.com", "https://web.facebook.com", "https://staticxx.facebook.com"],
};

/** Cloudflare Pages limit for one header value. */
export const MAX_HEADER_LENGTH = 2000;

const origin = (value) => {
  try {
    const url = new URL(value.trim());
    return url.protocol === "https:" || url.protocol === "http:" ? url.origin : null;
  } catch {
    return null;
  }
};

/** Sentry DSN `https://<key>@<host>/<project>` -> ingest origin and CSP report URL. */
export function sentryTarget(dsn) {
  if (!dsn?.trim()) return null;
  try {
    const url = new URL(dsn.trim());
    const project = url.pathname.replace(/^\/+|\/+$/g, "");
    if (url.protocol !== "https:" || !url.username || !project) return null;
    return {
      origin: url.origin,
      reportUri: `${url.origin}/api/${project}/security/?sentry_key=${encodeURIComponent(url.username)}`,
    };
  } catch {
    return null;
  }
}

/** PostHog API host plus its assets host (recorder and other lazy scripts). */
function posthogOrigins(host) {
  const api = origin(host?.trim() || POSTHOG_DEFAULT_HOST);
  if (!api) return [];
  const region = /^https:\/\/(eu|us)\.i\.posthog\.com$/.exec(api);
  return region ? [api, `https://${region[1]}-assets.i.posthog.com`] : [api];
}

/** sha256 sources of the inline (executable) scripts in the built HTML files. */
export function inlineScriptHashes(outDir) {
  const hashes = new Set();
  const walk = (dir) => {
    for (const name of readdirSync(dir)) {
      const path = join(dir, name);
      if (statSync(path).isDirectory()) walk(path);
      else if (name.endsWith(".html")) {
        for (const [, attrs, body] of readFileSync(path, "utf8").matchAll(/<script([^>]*)>([\s\S]*?)<\/script>/g)) {
          if (/\ssrc=/.test(attrs) || !body) continue;
          const type = /\stype="([^"]*)"/.exec(attrs)?.[1];
          if (type && type !== "module" && type !== "text/javascript") continue; // JSON-LD etc. never run
          hashes.add(`'sha256-${createHash("sha256").update(body).digest("base64")}'`);
        }
      }
    }
  };
  walk(outDir);
  return [...hashes].sort();
}

/**
 * Headers for every path of `site`. `env` is the build env; `inlineHashes` the
 * hashes of the build's inline scripts (admin, landing).
 */
export function securityHeaders(site, env, inlineHashes = []) {
  if (!SITES.includes(site)) throw new Error(`unknown site ${site}`);
  const get = (name) => env[`${PREFIX[site]}${name}`]?.trim() || undefined;
  const script = ["'self'"];
  const style = ["'self'", "'unsafe-inline'"];
  const connect = ["'self'"];
  const img = ["'self'", "data:", "blob:"];
  const frame = [];

  if (site === "app") script.push("'unsafe-inline'");
  else script.push(...inlineHashes);

  // The app's other API URLs default to API_URL (one origin behind the edge, app/src/lib/config.ts).
  const apiUrls = API_VARS[site].map((name) => get(name) ?? (site === "app" ? get("API_URL") : undefined));
  for (const url of apiUrls) {
    const o = url && origin(url);
    if (o) connect.push(o);
  }
  // Unset API vars: the bundle calls its localhost default.
  if (apiUrls.some((url) => !url)) connect.push("http://localhost:*");

  const sentry = sentryTarget(get("SENTRY_DSN"));
  if (sentry) connect.push(sentry.origin);

  if (ANALYTICS_SITES.has(site)) {
    const add = (hosts) => {
      script.push(...hosts.script);
      connect.push(...hosts.connect);
      img.push(...(hosts.img ?? []));
    };
    if (get("GA4_MEASUREMENT_ID")) add(GA4);
    if (get("CLARITY_PROJECT_ID")) add(CLARITY);
    if (get("POSTHOG_KEY")) {
      const hosts = posthogOrigins(get("POSTHOG_HOST"));
      add({ script: hosts, connect: hosts });
    }
  }

  if (site === "app") {
    script.push(...PADDLE.script);
    style.push(...PADDLE.style);
    connect.push(...PADDLE.connect);
    img.push(...PADDLE.img);
    frame.push(...PADDLE.frame);
    if (get("META_APP_ID")) {
      script.push(...FACEBOOK.script);
      connect.push(...FACEBOOK.connect);
      img.push(...FACEBOOK.img);
      frame.push(...FACEBOOK.frame);
    }
  }

  const unique = (list) => [...new Set(list)].join(" ");
  const directives = [
    "default-src 'self'",
    `script-src ${unique(script)}`,
    `style-src ${unique(style)}`,
    `img-src ${unique(img)}`,
    "font-src 'self' data:",
    `connect-src ${unique(connect)}`,
    `frame-src ${frame.length ? unique(frame) : "'none'"}`,
    "worker-src 'self' blob:",
    "manifest-src 'self'",
    "object-src 'none'",
    "base-uri 'self'",
    "form-action 'self'",
    "frame-ancestors 'none'",
  ];
  if (sentry) directives.push(`report-uri ${sentry.reportUri}`);
  const csp = directives.join("; ");
  if (csp.length > MAX_HEADER_LENGTH) throw new Error(`${site}: CSP is ${csp.length} chars (Cloudflare limit ${MAX_HEADER_LENGTH})`);

  return {
    [env.CSP_REPORT_ONLY === "1" ? "Content-Security-Policy-Report-Only" : "Content-Security-Policy"]: csp,
    "X-Frame-Options": "DENY",
    "X-Content-Type-Options": "nosniff",
    "Referrer-Policy": "strict-origin-when-cross-origin",
    "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
    "Strict-Transport-Security": "max-age=31536000",
  };
}

/** Cloudflare Pages `_headers`: one rule for every path. */
export function pagesHeadersFile(headers) {
  return `/*\n${Object.entries(headers)
    .map(([key, value]) => `  ${key}: ${value}`)
    .join("\n")}\n`;
}

/** `serve` (serve-handler) config with the same headers on every path. */
export function serveConfig(headers) {
  return { headers: [{ source: "**", headers: Object.entries(headers).map(([key, value]) => ({ key, value })) }] };
}

function main([site, outDir]) {
  if (!SITES.includes(site) || !outDir) {
    console.error("usage: write-security-headers <app|admin|landing> <outDir>");
    process.exit(2);
  }
  const out = resolve(outDir);
  const headers = securityHeaders(site, process.env, site === "app" ? [] : inlineScriptHashes(out));
  writeFileSync(join(out, "_headers"), pagesHeadersFile(headers));
  writeFileSync(join(dirname(out), ".serve-headers.json"), `${JSON.stringify(serveConfig(headers), null, 2)}\n`);
  console.log(`${site}: wrote ${basename(out)}/_headers`);
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) main(process.argv.slice(2));
