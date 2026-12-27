// JSON over HTTP for the backend's APIs (app, admin portal and the auth client):
// one fetch + parse path, the stable error `code` of the body, and runtime
// checks of response bodies at the client edge. A body that does not match
// what the UI expects fails here (as `generic`), not later inside a component.

/** The fetch itself failed (offline, DNS, CORS). */
export class NetworkError extends Error {
  constructor() {
    super("network");
  }
}

/** A response body did not have the expected shape. */
export class DecodeError extends Error {
  constructor(what: string) {
    super(`unexpected response body: ${what}`);
  }
}

/** Turns a parsed JSON body into `T` or throws {@link DecodeError}. */
export type Decoder<T> = (data: unknown) => T;

export interface JsonResponse {
  status: number;
  ok: boolean;
  headers: Headers;
  /** Parsed body; null for an empty or non-JSON body. */
  data: unknown;
}

/** `fetch` + JSON body; throws {@link NetworkError} when the request could not be made. */
export async function fetchJson(url: string, init: { method: string; headers?: Record<string, string>; body?: unknown; credentials?: RequestCredentials }): Promise<JsonResponse> {
  const headers: Record<string, string> = { ...init.headers };
  if (init.body !== undefined) headers["content-type"] = "application/json";
  let res: Response;
  try {
    res = await fetch(url, {
      method: init.method,
      headers,
      body: init.body === undefined ? undefined : JSON.stringify(init.body),
      ...(init.credentials ? { credentials: init.credentials } : {}),
    });
  } catch {
    throw new NetworkError();
  }
  const data: unknown = res.status === 204 ? null : await res.json().catch(() => null);
  return { status: res.status, ok: res.ok, headers: res.headers, data };
}

/** The `code` of an error body (`{"code": "..."}`), if it is one of `codes`. */
export function errorCode<C extends string>(data: unknown, codes: readonly C[]): C | undefined {
  const code = isRecord(data) ? data.code : undefined;
  return typeof code === "string" && (codes as readonly string[]).includes(code) ? (code as C) : undefined;
}

// --- Runtime checks (small hand-written decoders, no schema library) ---

export const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

type Check = (v: unknown) => boolean;

export const check = {
  string: ((v) => typeof v === "string") as Check,
  number: ((v) => typeof v === "number" && Number.isFinite(v)) as Check,
  boolean: ((v) => typeof v === "boolean") as Check,
  array: ((v) => Array.isArray(v)) as Check,
  record: isRecord as Check,
  nullable: (inner: Check): Check => (v) => v === null || v === undefined || inner(v),
  arrayOf: (inner: Check): Check => (v) => Array.isArray(v) && v.every(inner),
  /** An object whose listed fields pass their checks (other fields are allowed). */
  shape: (fields: Record<string, Check>): Check => (v) => isRecord(v) && Object.entries(fields).every(([k, c]) => c(v[k])),
};

/** A decoder from a {@link check}: the body is returned as `T` when it passes. */
export function decoder<T>(what: string, ok: Check): Decoder<T> {
  return (data) => {
    if (!ok(data)) throw new DecodeError(what);
    return data as T;
  };
}

// --- A typed client for one backend API ---

export interface JsonApiOptions<Code extends string> {
  /** Credentials mode for every call (e.g. a Cloudflare Access cookie). */
  credentials?: RequestCredentials;
  /** Called when the fetch failed; may return a code to throw instead of `network`. */
  onNetworkError?(): Code | undefined;
  /** Called with every error code the backend returned. */
  onErrorCode?(code: Code): void;
}

/** Error of a backend API with its stable `code`; each app subclasses it with its code list. */
export class JsonApiError<Code extends string = string> extends Error {
  constructor(
    readonly status: number,
    readonly code: Code,
    /** The parsed error body, for codes that carry more fields (e.g. a CSV line). */
    readonly body?: unknown,
  ) {
    super(`API ${status}: ${code}`);
  }
}

/**
 * `request` and `authorized` for an API whose errors are `codes` (must include
 * `network`, `generic` and `unauthorized`), thrown as `ApiError`.
 */
export function createJsonApi<Code extends string>(
  codes: readonly Code[],
  ApiError: new (status: number, code: Code, body?: unknown) => JsonApiError<Code>,
  options: JsonApiOptions<Code> = {},
) {
  const NETWORK = "network" as Code;
  const GENERIC = "generic" as Code;
  const UNAUTHORIZED = "unauthorized" as Code;

  async function request<T>(
    url: string,
    method: string,
    token: string | null,
    body?: unknown,
    decode?: Decoder<T>,
  ): Promise<T> {
    let res: JsonResponse;
    try {
      res = await fetchJson(url, {
        method,
        headers: token ? { authorization: `Bearer ${token}` } : {},
        body,
        credentials: options.credentials,
      });
    } catch {
      throw new ApiError(0, options.onNetworkError?.() ?? NETWORK);
    }
    if (!res.ok) {
      const code = errorCode(res.data, codes);
      if (code) options.onErrorCode?.(code);
      throw new ApiError(res.status, code ?? GENERIC, res.data);
    }
    if (!decode) return res.data as T;
    try {
      return decode(res.data);
    } catch {
      throw new ApiError(res.status, GENERIC);
    }
  }

  /**
   * Runs an API call with the session's access token. On a 401 it refreshes the
   * session once and retries once; a second 401 (or no session) throws
   * `unauthorized`. A failed refresh request throws `network` (else `generic`).
   */
  async function authorized<T>(
    auth: { getToken(options?: { forceRefresh?: boolean }): Promise<string | null> },
    call: (token: string) => Promise<T>,
  ): Promise<T> {
    try {
      // Same as `withToken` (session.ts), kept here so this module has no imports.
      const token = await auth.getToken();
      if (!token) throw new ApiError(401, UNAUTHORIZED);
      try {
        return await call(token);
      } catch (e) {
        if (!(e instanceof JsonApiError && e.status === 401)) throw e;
        const fresh = await auth.getToken({ forceRefresh: true });
        if (!fresh) throw e;
        return await call(fresh);
      }
    } catch (e) {
      if (e instanceof JsonApiError) throw e;
      // An auth client error from the refresh (`AuthError`): only "unreachable" is worth telling apart.
      const code = isRecord(e) && e.code === "network" ? NETWORK : GENERIC;
      const status = isRecord(e) && typeof e.status === "number" ? e.status : 0;
      throw new ApiError(status, code);
    }
  }

  return { request, authorized };
}
