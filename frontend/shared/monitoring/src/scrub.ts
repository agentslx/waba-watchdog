// PII scrubbing for Sentry events and breadcrumbs (beforeSend /
// beforeBreadcrumb). Same rules as the backend (infra-observability scrub.rs).
// Over-redacting is fine; leaking is not.
//
// - Text: emails -> [email]; bearer tokens, JWTs, Meta access tokens -> [token];
//   "+"-prefixed phone numbers and bare 11-15 digit runs (WhatsApp wa_id) ->
//   [phone]; URL query strings and fragments dropped.
// - Objects: values under a sensitive key (token, secret, password, email,
//   phone, cookie, ...) -> [Filtered]; other strings scrubbed as text.
// - Request: body, query string, cookies dropped; sensitive headers dropped.
//   User: only the opaque id kept (no email, username or IP).

const FILTERED = "[Filtered]";

const SENSITIVE_KEYS = [
  "token",
  "secret",
  "password",
  "passwd",
  "authorization",
  "cookie",
  "email",
  "phone",
  "wa_id",
  "signature",
  "api_key",
  "apikey",
  "credential",
  "private",
];

const RULES: [RegExp, string][] = [
  [/(https?:\/\/[^\s?#"']+)[?#][^\s"']*/g, "$1"],
  [/\bbearer\s+[A-Za-z0-9._~+/=-]+/gi, "Bearer [token]"],
  [/\beyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+/g, "[token]"],
  [/\bEAA[A-Za-z0-9]{20,}/g, "[token]"],
  [/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g, "[email]"],
  [/\+\d[\d\s().-]{6,18}\d/g, "[phone]"],
  [/\b\d{11,15}\b/g, "[phone]"],
];

export function scrubText(text: string): string {
  return RULES.reduce((out, [re, to]) => out.replace(re, to), text);
}

const isSensitive = (key: string) => {
  const k = key.toLowerCase();
  return SENSITIVE_KEYS.some((s) => k.includes(s));
};

export function scrubValue(value: unknown, depth = 0): unknown {
  if (typeof value === "string") return scrubText(value);
  if (depth > 8 || value === null || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map((v) => scrubValue(v, depth + 1));
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(value)) out[k] = isSensitive(k) ? FILTERED : scrubValue(v, depth + 1);
  return out;
}

const scrubObject = <T>(value: T): T => scrubValue(value) as T;

/** Minimal structural shapes of a Sentry event/breadcrumb (no SDK import). */
export interface ScrubbableBreadcrumb {
  message?: string;
  data?: Record<string, unknown>;
}

export interface ScrubbableEvent {
  message?: string;
  transaction?: string;
  exception?: { values?: { value?: string }[] };
  user?: { id?: string | number };
  request?: {
    url?: string;
    data?: unknown;
    query_string?: unknown;
    cookies?: unknown;
    headers?: Record<string, string>;
    };
  extra?: Record<string, unknown>;
  tags?: Record<string, unknown>;
  contexts?: Record<string, unknown>;
  breadcrumbs?: ScrubbableBreadcrumb[];
}

export function scrubBreadcrumb<B extends ScrubbableBreadcrumb>(b: B): B {
  return {
    ...b,
    ...(b.message !== undefined ? { message: scrubText(b.message) } : {}),
    ...(b.data ? { data: scrubObject(b.data) } : {}),
  };
}

export function scrubEvent<E extends ScrubbableEvent>(e: E): E {
  const out: E = { ...e };
  if (e.message !== undefined) out.message = scrubText(e.message);
  if (e.transaction !== undefined) out.transaction = scrubText(e.transaction);
  if (e.exception?.values) {
    out.exception = {
      ...e.exception,
      values: e.exception.values.map((v) => (v.value === undefined ? v : { ...v, value: scrubText(v.value) })),
    };
  }
  if (e.user) out.user = e.user.id === undefined ? {} : { id: e.user.id };
  if (e.request) {
    const { headers, url } = e.request;
    const rest = { ...e.request };
    delete rest.data;
    delete rest.query_string;
    delete rest.cookies;
    out.request = {
      ...rest,
      ...(url !== undefined ? { url: scrubText(url) } : {}),
      ...(headers
        ? {
            headers: Object.fromEntries(
              Object.entries(headers)
                .filter(([k]) => !isSensitive(k))
                .map(([k, v]) => [k, scrubText(v)]),
            ),
          }
        : {}),
    };
  }
  if (e.extra) out.extra = scrubObject(e.extra);
  if (e.tags) out.tags = scrubObject(e.tags);
  if (e.contexts) out.contexts = scrubObject(e.contexts);
  if (e.breadcrumbs) out.breadcrumbs = e.breadcrumbs.map(scrubBreadcrumb);
  return out;
}
