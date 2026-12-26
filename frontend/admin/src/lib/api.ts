// Client for the `admin` API (backend/features/admin; contract in
// .scratch/waba-watchdog-mvp/issues/08-admin-portal-shell.md, Comments).
// Errors carry a stable `code` that the UI translates under `errors.*`.
import { config } from "./config";

export type Onboarding = "pending" | "completed";

export interface WorkspaceRow {
  id: string;
  owner: { id: string; email: string | null };
  onboarding: Onboarding;
  timezone: string;
  currency: string;
  created_at: number;
}

export interface UserRow {
  id: string;
  email: string;
  language: string | null;
  workspace_id: string;
  created_at: number;
}

export interface Membership {
  workspace_id: string;
  user_id: string;
  email: string | null;
  role: string;
  joined_at: number;
}

export interface WorkspaceDetail {
  workspace: WorkspaceRow;
  members: Membership[];
}

export interface UserDetail {
  user: UserRow;
  memberships: Membership[];
}

export interface List<T> {
  items: T[];
  next_cursor: string | null;
}

export interface ListParams {
  q?: string;
  cursor?: string | null;
  limit?: number;
}

export interface Me {
  id: string;
  email: string;
}

export const API_ERROR_CODES = [
  "unauthorized",
  "forbidden",
  "not_found",
  "invalid_query",
  "auth_unavailable",
  "network",
  "generic",
] as const;
export type ApiErrorCode = (typeof API_ERROR_CODES)[number];

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: ApiErrorCode,
  ) {
    super(`API ${status}: ${code}`);
  }
}

const isKnownCode = (code: unknown): code is ApiErrorCode =>
  typeof code === "string" && (API_ERROR_CODES as readonly string[]).includes(code);

async function get<T>(path: string, token: string | null): Promise<T> {
  const headers: Record<string, string> = {};
  if (token) headers.authorization = `Bearer ${token}`;
  let res: Response;
  try {
    res = await fetch(`${config.apiUrl}${path}`, { headers });
  } catch {
    throw new ApiError(0, "network");
  }
  const data: unknown = await res.json().catch(() => null);
  if (!res.ok) {
    const code = (data as { code?: unknown } | null)?.code;
    throw new ApiError(res.status, isKnownCode(code) ? code : "generic");
  }
  return data as T;
}

function query({ q, cursor, limit }: ListParams): string {
  const params = new URLSearchParams();
  if (q?.trim()) params.set("q", q.trim());
  if (cursor) params.set("cursor", cursor);
  if (limit) params.set("limit", String(limit));
  const s = params.toString();
  return s ? `?${s}` : "";
}

export const PAGE_SIZE = 25;

export const getMe = (token: string | null) => get<Me>("/admin/me", token);

export const listWorkspaces = (token: string | null, params: ListParams) =>
  get<List<WorkspaceRow>>(`/admin/workspaces${query({ limit: PAGE_SIZE, ...params })}`, token);

export const getWorkspace = (token: string | null, id: string) =>
  get<WorkspaceDetail>(`/admin/workspaces/${encodeURIComponent(id)}`, token);

export const listUsers = (token: string | null, params: ListParams) =>
  get<List<UserRow>>(`/admin/users${query({ limit: PAGE_SIZE, ...params })}`, token);

export const getUser = (token: string | null, id: string) =>
  get<UserDetail>(`/admin/users/${encodeURIComponent(id)}`, token);
