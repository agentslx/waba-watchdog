import { afterEach, describe, expect, it, vi } from "vitest";
import {
  monitoringConfig,
  resetMonitoringForTests,
  scrubBreadcrumb,
  scrubEvent,
  scrubText,
  sentryOptions,
  startMonitoring,
} from "./index.ts";

const DSN = "https://abc123@o42.ingest.de.sentry.io/4508";

afterEach(() => resetMonitoringForTests());

describe("config", () => {
  it("is off without a valid DSN", () => {
    expect(monitoringConfig({})).toBeUndefined();
    expect(monitoringConfig({ dsn: " " })).toBeUndefined();
    expect(monitoringConfig({ dsn: "not a dsn" })).toBeUndefined();
    expect(monitoringConfig({ dsn: "http://abc@o1.ingest.sentry.io/1" })).toBeUndefined();
  });

  it("carries environment and release tags", () => {
    expect(monitoringConfig({ dsn: DSN, environment: "prod", release: "saas-template@abc" })).toEqual({
      dsn: DSN,
      environment: "prod",
      release: "saas-template@abc",
    });
    expect(monitoringConfig({ dsn: DSN })).toEqual({ dsn: DSN, environment: "local" });
  });
});

describe("startMonitoring", () => {
  it("loads nothing without a DSN", async () => {
    const load = vi.fn();
    expect(await startMonitoring({}, load)).toBe(false);
    expect(load).not.toHaveBeenCalled();
  });

  it("initialises the SDK once, errors only, without PII", async () => {
    const init = vi.fn();
    const load = vi.fn(async () => ({ init, captureException: vi.fn() }) as never);
    expect(await startMonitoring({ dsn: DSN, environment: "dev" }, load)).toBe(true);
    expect(await startMonitoring({ dsn: DSN, environment: "dev" }, load)).toBe(true);
    expect(load).toHaveBeenCalledTimes(1);
    const opts = init.mock.calls[0]![0];
    expect(opts).toMatchObject({ dsn: DSN, environment: "dev" });
    expect(opts.dataCollection).toEqual({
      userInfo: false,
      cookies: false,
      httpHeaders: false,
      httpBodies: [],
      urlQueryParams: false,
    });
    expect(opts.tracesSampleRate).toBeUndefined();
    expect(opts.replaysSessionSampleRate).toBeUndefined();
  });

  it("drops the session integration and keeps the error handlers", () => {
    const opts = sentryOptions({ dsn: DSN, environment: "prod" });
    const integrations = opts.integrations as (d: { name: string }[]) => { name: string }[];
    const kept = integrations([{ name: "GlobalHandlers" }, { name: "BrowserSession" }, { name: "Breadcrumbs" }]);
    expect(kept.map((i) => i.name)).toEqual(["GlobalHandlers", "Breadcrumbs"]);
  });
});

describe("scrub", () => {
  it("removes emails, tokens and phone numbers from text", () => {
    const s = scrubText("ana.b+x@example.co.uk Bearer abc.def from +1 650-555-1234 or 16505551234");
    expect(s).toBe("[email] Bearer [token] from [phone] or [phone]");
    expect(scrubText("jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln")).toBe("jwt [token]");
    expect(scrubText("https://app.example/x?code=123&e=a@b.io#frag end")).toBe("https://app.example/x end");
  });

  it("keeps Meta ids and Unix seconds", () => {
    expect(scrubText("account 1022901293403981 at 1767225600")).toBe("account 1022901293403981 at 1767225600");
  });

  it("keeps only the user id and drops request details", () => {
    const e = scrubEvent({
      message: "failed for a@b.io",
      exception: { values: [{ type: "Error", value: "no +84901234567" }] },
      user: { id: "user_1", email: "a@b.io", ip_address: "1.2.3.4", username: "ana" },
      request: {
        url: "https://app.example/sign-in?token=abc",
        cookies: "refresh=x",
        query_string: "token=abc",
        data: { email: "a@b.io" },
        headers: { Authorization: "Bearer x", "User-Agent": "UA" },
      },
      extra: { accessToken: "EAAG", note: "owner a@b.io", nested: { phone: "1" } },
      tags: { email: "a@b.io", page: "/sign-in" },
      breadcrumbs: [{ message: "typed a@b.io", data: { url: "https://x.io/?q=1" } }],
    });
    const json = JSON.stringify(e);
    for (const leaked of ["a@b.io", "1.2.3.4", "ana", "refresh", "token=abc", "Bearer x", "4567", "EAAG"]) {
      expect(json, leaked).not.toContain(leaked);
    }
    expect(e.user).toEqual({ id: "user_1" });
    expect(e.request?.url).toBe("https://app.example/sign-in");
    expect(e.request?.headers).toEqual({ "User-Agent": "UA" });
    expect(e.tags).toEqual({ email: "[Filtered]", page: "/sign-in" });
  });

  it("scrubs breadcrumbs", () => {
    expect(scrubBreadcrumb({ category: "fetch", data: { url: "https://api.x/a?t=1", password: "p" } })).toEqual({
      category: "fetch",
      data: { url: "https://api.x/a", password: "[Filtered]" },
    });
  });
});
