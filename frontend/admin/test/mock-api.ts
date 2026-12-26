// In-memory fake of the `admin` and `auth` APIs as MSW handlers, shared by
// Vitest (msw/node) and Playwright (@msw/playwright). Mirrors the backend
// contract: every admin route needs a token with role admin (401 / 403
// otherwise), lists are `{items, next_cursor}`, search = exact user id or
// email prefix, errors {"code"}. Login: @waba/auth/testing (email code,
// refresh cookie as mock state); dev tokens work too (dev mode).
import { MockAuthApi, type TokenClaims } from "@waba/auth/testing";
import { http, HttpResponse } from "msw";
import type { Membership, UserRow, WorkspaceRow } from "../src/lib/api";

const error = (status: number, code: string) => HttpResponse.json({ code }, { status });

function decodeDevToken(header: string | null): TokenClaims | null {
  const token = header?.replace(/^Bearer /, "");
  if (!token?.startsWith("dev.")) return null;
  try {
    const json = atob(token.slice(4).replace(/-/g, "+").replace(/_/g, "/"));
    return JSON.parse(new TextDecoder().decode(Uint8Array.from(json, (c) => c.charCodeAt(0))));
  } catch {
    return null;
  }
}

/** Opaque cursor: base64 of the next offset. */
const encodeCursor = (offset: number) => btoa(`o${offset}`);
const decodeCursor = (cursor: string): number | null => {
  try {
    const raw = atob(cursor);
    return raw.startsWith("o") ? Number(raw.slice(1)) : null;
  } catch {
    return null;
  }
};

export class MockApi {
  /** The `auth` API: codes, users with roles, the refresh-cookie session. */
  readonly auth = new MockAuthApi();
  readonly workspaces: WorkspaceRow[] = [];
  readonly users: UserRow[] = [];
  /** Every request path + query the fake saw (for asserting on search). */
  readonly requests: string[] = [];

  /** Adds one signed-up user with their Workspace (`n` orders `created_at`). */
  seed(email: string, options: { onboarded?: boolean; language?: string | null } = {}): WorkspaceRow {
    const n = this.users.length + 1;
    const created_at = 1798300000 + n * 3600;
    // Internal user ids are UUIDs.
    const id = `9a7c0000-0000-4000-8000-${String(n).padStart(12, "0")}`;
    const ws: WorkspaceRow = {
      id: `ws_${String(n).padStart(3, "0")}`,
      owner: { id, email: email.toLowerCase() },
      onboarding: options.onboarded === false ? "pending" : "completed",
      timezone: "Asia/Ho_Chi_Minh",
      currency: "USD",
      created_at,
    };
    this.workspaces.push(ws);
    this.users.push({
      id,
      email: email.toLowerCase(),
      language: options.language ?? null,
      workspace_id: ws.id,
      created_at,
    });
    return ws;
  }

  /** `count` users named user<n>@acme.example. */
  seedMany(count: number) {
    for (let i = 1; i <= count; i++) this.seed(`user${String(i).padStart(2, "0")}@acme.example`);
  }

  private membership(ws: WorkspaceRow): Membership {
    return { workspace_id: ws.id, user_id: ws.owner.id, email: ws.owner.email, role: "owner", joined_at: ws.created_at };
  }

  private claims(request: Request): TokenClaims | null {
    const header = request.headers.get("authorization");
    const claims = this.auth.claims(header) ?? decodeDevToken(header);
    return claims === "invalid" ? null : claims;
  }

  private guard(request: Request): Response | null {
    this.requests.push(new URL(request.url).pathname + new URL(request.url).search);
    const claims = this.claims(request);
    if (!claims?.email) return error(401, "unauthorized");
    if (claims.role !== "admin") return error(403, "forbidden");
    return null;
  }

  private page<T>(request: Request, items: T[]): Response {
    const url = new URL(request.url);
    const limit = Number(url.searchParams.get("limit") ?? "25");
    const cursor = url.searchParams.get("cursor");
    const offset = cursor ? decodeCursor(cursor) : 0;
    if (offset === null || Number.isNaN(offset) || !(limit >= 1 && limit <= 100)) return error(400, "invalid_query");
    const slice = items.slice(offset, offset + limit);
    const next = offset + limit < items.length ? encodeCursor(offset + limit) : null;
    return HttpResponse.json({ items: slice, next_cursor: next });
  }

  handlers() {
    return [
      ...this.auth.handlers(),
      http.get("*/admin/me", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const claims = this.claims(request)!;
        return HttpResponse.json({ id: claims.sub, email: claims.email });
      }),
      http.get("*/admin/workspaces", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const q = (new URL(request.url).searchParams.get("q") ?? "").trim().toLowerCase();
        const newest = [...this.workspaces].sort((a, b) => b.created_at - a.created_at);
        const found = !q
          ? newest
          : q.startsWith("ws_")
            ? newest.filter((w) => w.id === q)
            : newest
                .filter((w) => w.owner.email?.startsWith(q))
                .sort((a, b) => (a.owner.email ?? "").localeCompare(b.owner.email ?? ""));
        return this.page(request, found);
      }),
      http.get("*/admin/workspaces/:id", ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const ws = this.workspaces.find((w) => w.id === params.id);
        if (!ws) return error(404, "not_found");
        return HttpResponse.json({ workspace: ws, members: [this.membership(ws)] });
      }),
      http.get("*/admin/users", ({ request }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const q = (new URL(request.url).searchParams.get("q") ?? "").trim().toLowerCase();
        const byEmail = [...this.users].sort((a, b) => a.email.localeCompare(b.email));
        const byId = q && !q.includes("@") ? byEmail.filter((u) => u.id === q) : [];
        const found = byId.length ? byId : byEmail.filter((u) => u.email.startsWith(q));
        return this.page(request, found);
      }),
      http.get("*/admin/users/:id", ({ request, params }) => {
        const denied = this.guard(request);
        if (denied) return denied;
        const user = this.users.find((u) => u.id === params.id);
        if (!user) return error(404, "not_found");
        const ws = this.workspaces.find((w) => w.id === user.workspace_id)!;
        return HttpResponse.json({ user, memberships: [this.membership(ws)] });
      }),
    ];
  }
}
