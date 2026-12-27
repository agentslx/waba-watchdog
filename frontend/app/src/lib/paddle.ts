// Paddle.js v2 overlay checkout (developer.paddle.com/paddlejs). Loaded from Paddle's CDN
// only when the user starts a checkout (a payment script, not tracking: no consent gate).
// The backend prices the checkout (`POST /billing/checkout`: price ids, quantities,
// custom data with the Workspace id); this module only opens the overlay and reports
// what happened. Tests replace the CDN script (Playwright) or this module (Vitest).
import type { CheckoutSession } from "./api";
import { config } from "./config";

export const PADDLE_JS_URL = "https://cdn.paddle.com/paddle/v2/paddle.js";

/** What the overlay reports back. */
export type CheckoutOutcome = "completed" | "closed" | "error";

interface PaddleEvent {
  name?: string;
}

interface PaddleCheckoutOptions {
  items: { priceId: string; quantity: number }[];
  customer?: { email: string } | { id: string };
  customData: Record<string, string>;
  discountCode?: string;
  discountId?: string;
  settings: { displayMode: "overlay"; locale?: string; successUrl: string; allowLogout: boolean };
}

export interface PaddleGlobal {
  Environment: { set(env: "sandbox"): void };
  Initialize(options: { token: string; eventCallback(event: PaddleEvent): void }): void;
  Checkout: { open(options: PaddleCheckoutOptions): void; close(): void };
}

declare global {
  interface Window {
    Paddle?: PaddleGlobal;
  }
}

export class CheckoutUnavailable extends Error {}

let loading: Promise<PaddleGlobal> | null = null;
let onEvent: (event: PaddleEvent) => void = () => {};

function loadScript(): Promise<PaddleGlobal> {
  return new Promise((resolve, reject) => {
    if (window.Paddle) return resolve(window.Paddle);
    const script = document.createElement("script");
    script.src = PADDLE_JS_URL;
    script.async = true;
    script.onload = () => (window.Paddle ? resolve(window.Paddle) : reject(new CheckoutUnavailable("no Paddle")));
    script.onerror = () => reject(new CheckoutUnavailable("Paddle.js failed to load"));
    document.head.appendChild(script);
  });
}

/** Loads and initializes Paddle.js once per page. */
function paddle(): Promise<PaddleGlobal> {
  const token = config.paddleClientToken;
  if (!token) return Promise.reject(new CheckoutUnavailable("NEXT_PUBLIC_PADDLE_CLIENT_TOKEN is not set"));
  loading ??= loadScript()
    .then((p) => {
      if (config.paddleEnvironment === "sandbox") p.Environment.set("sandbox");
      p.Initialize({ token, eventCallback: (event) => onEvent(event) });
      return p;
    })
    .catch((e) => {
      loading = null;
      throw e;
    });
  return loading;
}

/** The Paddle.js options for a priced checkout. */
export function checkoutOptions(session: CheckoutSession): PaddleCheckoutOptions {
  return {
    items: session.items.map((i) => ({ priceId: i.price_id, quantity: i.quantity })),
    customer: "id" in session.customer ? { id: session.customer.id } : { email: session.customer.email },
    // Unchanged: `workspace_token` binds the checkout to the Workspace (checked by the webhook).
    customData: { ...session.custom_data },
    // Paddle takes one discount: a code the user entered, or the founding-member discount id.
    ...(session.discount_code
      ? { discountCode: session.discount_code }
      : session.discount_id
        ? { discountId: session.discount_id }
        : {}),
    settings: {
      displayMode: "overlay",
      ...(session.locale ? { locale: session.locale } : {}),
      successUrl: session.success_url,
      allowLogout: false,
    },
  };
}

/**
 * Opens the overlay. `onOutcome` gets "completed" once paid, "closed" when the user
 * leaves without paying, "error" when Paddle reports a checkout error.
 * Rejects with `CheckoutUnavailable` when Paddle.js is not configured or cannot load.
 */
export async function openCheckout(session: CheckoutSession, onOutcome: (outcome: CheckoutOutcome) => void): Promise<void> {
  const p = await paddle();
  let completed = false;
  onEvent = ({ name }) => {
    if (name === "checkout.completed") {
      completed = true;
      onOutcome("completed");
    } else if (name === "checkout.closed" && !completed) onOutcome("closed");
    else if (name === "checkout.error") onOutcome("error");
  };
  p.Checkout.open(checkoutOptions(session));
}
