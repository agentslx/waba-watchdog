// Client for the `workspace` API. Contract: backend/features/workspace (see
// .scratch/waba-watchdog-mvp/issues/07-signup-workspace.md, Comments).
// Errors carry a stable `code` that the UI translates under `errors.*`.
import type { AppLocale } from "@waba/i18n";
import { config } from "./config";

export interface Account {
  user: { id: string; email: string; language: AppLocale | null; is_admin: boolean };
  member: { role: "owner" };
  workspace: {
    id: string;
    timezone: string;
    currency: string;
    onboarding_completed: boolean;
    created_at: number;
  };
}

export interface WorkspacePatch {
  timezone?: string;
  currency?: string;
  onboarding_completed?: boolean;
}

/** Codes the backend returns, plus `network` when the API is unreachable. */
export const API_ERROR_CODES = [
  "unauthorized",
  "forbidden",
  "disposable_email",
  "email_not_verified",
  "invalid_email",
  "invalid_timezone",
  "invalid_currency",
  "invalid_language",
  "invalid_body",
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

async function request<T>(method: string, path: string, token: string | null, body?: unknown): Promise<T> {
  const headers: Record<string, string> = {};
  if (token) headers.authorization = `Bearer ${token}`;
  if (body !== undefined) headers["content-type"] = "application/json";
  let res: Response;
  try {
    res = await fetch(`${config.apiUrl}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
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

/** Provisions the Workspace on first call. */
export const getAccount = (token: string) => request<Account>("GET", "/workspace", token);

export const updateWorkspace = (token: string, patch: WorkspacePatch) =>
  request<Account>("PATCH", "/workspace", token, patch);

export const updateLanguage = (token: string, language: AppLocale) =>
  request<Account>("PATCH", "/workspace/me", token, { language });

/** Resolves when the address may sign up; throws `disposable_email` / `invalid_email`. */
export const checkEmail = (email: string) =>
  request<{ allowed: true }>("POST", "/workspace/email-check", null, { email });
