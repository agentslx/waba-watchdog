// Meta Embedded Signup (Tech Provider Data Mode, docs/runbooks/meta-tech-provider.md).
// Loads the Facebook JS SDK from Meta's CDN on the first click only (no tracking before
// that: the SDK is not loaded on page view), runs `FB.login` with the Embedded Signup
// configuration id and `response_type: "code"`, and listens for Meta's session info
// message (`WA_EMBEDDED_SIGNUP`) for the WABA id and Phone Number id. The code goes to
// our backend, which exchanges it for the business token (the browser never sees a token).
// Tests replace the SDK script (Playwright) or this module (Vitest).
import { config } from "./config";

export const FACEBOOK_SDK_URL = "https://connect.facebook.net/en_US/sdk.js";
/** Same Graph API version as the backend (`infra_meta_graph::GRAPH_API_VERSION`). */
export const GRAPH_API_VERSION = "v24.0";
/** Origins Meta posts the session info message from. */
const META_ORIGINS = new Set(["https://www.facebook.com", "https://web.facebook.com"]);
/** After `FB.login` returns a code, how long to wait for a late session info message. */
const SESSION_INFO_GRACE_MS = 3000;

/** What Meta's session info message tells us. */
export type SessionInfo =
  | { event: "finish"; wabaId: string; phoneNumberId?: string }
  | { event: "cancel"; step?: string }
  | { event: "error"; message?: string };

export type SignupOutcome =
  | { status: "finished"; code: string; wabaId: string; phoneNumberId?: string }
  | { status: "cancelled" }
  | { status: "error" };

interface LoginResponse {
  authResponse?: { code?: string } | null;
  status?: string;
}

interface LoginOptions {
  config_id: string;
  response_type: "code";
  override_default_response_type: true;
  extras: { setup: Record<string, never>; sessionInfoVersion: string };
}

export interface FacebookGlobal {
  init(options: { appId: string; version: string; xfbml: boolean; cookie: boolean; autoLogAppEvents: boolean }): void;
  login(callback: (response: LoginResponse) => void, options: LoginOptions): void;
}

declare global {
  interface Window {
    FB?: FacebookGlobal;
  }
}

export class SignupUnavailable extends Error {}

const isId = (v: unknown): v is string => typeof v === "string" && /^\d{1,32}$/.test(v);

/** Reads a `message` event; anything not from Meta or not the signup message is `null`. */
export function parseSessionInfo(event: { origin: string; data: unknown }): SessionInfo | null {
  if (!META_ORIGINS.has(event.origin)) return null;
  let data = event.data;
  if (typeof data === "string") {
    try {
      data = JSON.parse(data);
    } catch {
      return null;
    }
  }
  if (!data || typeof data !== "object") return null;
  const message = data as { type?: unknown; event?: unknown; data?: Record<string, unknown> };
  if (message.type !== "WA_EMBEDDED_SIGNUP") return null;
  const details = message.data ?? {};
  switch (message.event) {
    case "FINISH":
    case "FINISH_ONLY_WABA":
    case "FINISH_WHATSAPP_BUSINESS_APP_ONBOARDING": {
      if (!isId(details.waba_id)) return { event: "error" };
      return {
        event: "finish",
        wabaId: details.waba_id,
        ...(isId(details.phone_number_id) ? { phoneNumberId: details.phone_number_id } : {}),
      };
    }
    case "CANCEL":
      return { event: "cancel", ...(typeof details.current_step === "string" ? { step: details.current_step } : {}) };
    case "ERROR":
      return { event: "error", ...(typeof details.error_message === "string" ? { message: details.error_message } : {}) };
    default:
      return null;
  }
}

let loading: Promise<FacebookGlobal> | null = null;

function loadScript(): Promise<FacebookGlobal> {
  return new Promise((resolve, reject) => {
    if (window.FB) return resolve(window.FB);
    const script = document.createElement("script");
    script.src = FACEBOOK_SDK_URL;
    script.async = true;
    script.crossOrigin = "anonymous";
    script.onload = () => (window.FB ? resolve(window.FB) : reject(new SignupUnavailable("no FB")));
    script.onerror = () => reject(new SignupUnavailable("Facebook JS SDK failed to load"));
    document.head.appendChild(script);
  });
}

/** Loads and initializes the SDK once per page. */
function sdk(appId: string): Promise<FacebookGlobal> {
  loading ??= loadScript()
    .then((fb) => {
      fb.init({ appId, version: GRAPH_API_VERSION, xfbml: false, cookie: false, autoLogAppEvents: false });
      return fb;
    })
    .catch((e) => {
      loading = null;
      throw e;
    });
  return loading;
}

/**
 * Runs Embedded Signup in Meta's popup. Resolves with the code and the shared WABA once
 * the user finished, `cancelled` when they closed it, `error` when Meta reported one.
 * Rejects with `SignupUnavailable` when not configured or the SDK cannot load.
 */
export async function runEmbeddedSignup(): Promise<SignupOutcome> {
  const signup = config.metaSignup;
  if (!signup) throw new SignupUnavailable("NEXT_PUBLIC_META_APP_ID / NEXT_PUBLIC_META_CONFIG_ID not set");
  const fb = await sdk(signup.appId);
  return new Promise<SignupOutcome>((resolve) => {
    let info: SessionInfo | null = null;
    let code: string | null | undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const finish = (outcome: SignupOutcome) => {
      window.removeEventListener("message", onMessage);
      if (timer) clearTimeout(timer);
      resolve(outcome);
    };
    const settle = () => {
      if (code === undefined) return; // FB.login not returned yet
      if (!code) return finish({ status: info?.event === "error" ? "error" : "cancelled" });
      if (info?.event === "finish") {
        return finish({
          status: "finished",
          code,
          wabaId: info.wabaId,
          ...(info.phoneNumberId ? { phoneNumberId: info.phoneNumberId } : {}),
        });
      }
      if (info) return finish({ status: info.event === "cancel" ? "cancelled" : "error" });
      // A code but no session info yet: Meta may post it right after the callback.
      timer ??= setTimeout(() => finish({ status: "error" }), SESSION_INFO_GRACE_MS);
    };
    const onMessage = (event: MessageEvent) => {
      const parsed = parseSessionInfo(event);
      if (!parsed) return;
      info = parsed;
      settle();
    };
    window.addEventListener("message", onMessage);
    fb.login(
      (response) => {
        code = response.authResponse?.code ?? null;
        settle();
      },
      {
        config_id: signup.configId,
        response_type: "code",
        override_default_response_type: true,
        extras: { setup: {}, sessionInfoVersion: "3" },
      },
    );
  });
}
