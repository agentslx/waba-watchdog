// Data Mode choice in the onboarding wizard (ADR-0005): Polling is the base
// for every WABA; direct Cloud API users can add a webhook later for real-time data.
import type { DataMode } from "./api";

/** The one question the wizard asks. */
export type MessagingSetup = "bsp" | "direct" | "unsure";

export const MESSAGING_SETUPS: readonly MessagingSetup[] = ["bsp", "direct", "unsure"];

export interface DataModeAdvice {
  /** The Data Mode to connect now. */
  mode: DataMode;
  /** A webhook (own Meta app) can be added later for real-time data. */
  webhookLater: boolean;
}

export function recommendDataMode(setup: MessagingSetup): DataModeAdvice {
  // A BSP's Meta app owns the webhook, so BSP users (and anyone unsure) read with Polling only.
  return { mode: "polling", webhookLater: setup === "direct" };
}

/** Meta Business settings page where system users are created. */
export const META_SYSTEM_USERS_URL = "https://business.facebook.com/settings/system-users";

/** The only permission the token needs (read-only). */
export const READ_ONLY_SCOPE = "whatsapp_business_management";

/** Meta App Dashboard (App ID, App Secret, WhatsApp > Configuration). */
export const META_APP_DASHBOARD_URL = "https://developers.facebook.com/apps/";

/** Webhook fields the app subscribes to in the Meta App Dashboard (WhatsApp > Configuration). */
export const WEBHOOK_FIELDS = [
  "messages",
  "template_category_update",
  "phone_number_quality_update",
  "message_template_quality_update",
] as const;
