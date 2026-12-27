import { describe, expect, it } from "vitest";
import { ACCESS_RETRY_MS, accessLoginNeeded, accessLoginUrl } from "./access";

function deps(start = 1_000_000) {
  const store = new Map<string, string>();
  const visits: string[] = [];
  let now = start;
  return {
    visits,
    tick: (ms: number) => (now += ms),
    d: {
      href: () => "https://admin.example/workspaces?q=a&open=ws_1",
      assign: (url: string) => void visits.push(url),
      storage: { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) },
      now: () => now,
    },
  };
}

describe("Cloudflare Access login for the admin API", () => {
  it("sends the browser through the API's access-return and back to this page", () => {
    const t = deps();
    expect(accessLoginNeeded("https://api.example/", t.d)).toBe(true);
    expect(t.visits).toEqual([
      "https://api.example/admin/access-return?to=https%3A%2F%2Fadmin.example%2Fworkspaces%3Fq%3Da%26open%3Dws_1",
    ]);
  });

  it("does not loop: one automatic login per minute", () => {
    const t = deps();
    accessLoginNeeded("https://api.example", t.d);
    expect(accessLoginNeeded("https://api.example", t.d)).toBe(false);
    t.tick(ACCESS_RETRY_MS);
    expect(accessLoginNeeded("https://api.example", t.d)).toBe(true);
    expect(t.visits).toHaveLength(2);
  });

  it("still logs in when storage is blocked", () => {
    const t = deps();
    expect(accessLoginNeeded("https://api.example", { ...t.d, storage: null })).toBe(true);
    expect(accessLoginUrl("https://api.example", "x")).toBe("https://api.example/admin/access-return?to=x");
  });
});
