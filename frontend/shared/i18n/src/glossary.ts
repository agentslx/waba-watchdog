// Terms that stay exactly as written in every locale.
// Users match them against Meta's own UI (WhatsApp Manager) and invoices.
// `pnpm i18n:check` fails when en uses one of these and a translation drops it.
// Other product terms (Alert, Workspace, Template, ...) ARE translated; see CONTEXT.md
// for their meaning and keep one consistent translation per locale.

export interface GlossaryTerm {
  term: string;
  note: string;
}

export const NEVER_TRANSLATED: readonly GlossaryTerm[] = [
  { term: "WABA Watchdog", note: "Product name." },
  { term: "Meta", note: "Company name." },
  { term: "WhatsApp", note: "Brand name." },
  { term: "WhatsApp Manager", note: "Meta's console, users look for this exact name." },
  { term: "WABA", note: "WhatsApp Business Account. Acronym kept as is." },
  { term: "BSP", note: "Business Solution Provider. Acronym kept as is." },
  { term: "Marketing", note: "Meta Category name. Capitalized only when it means the Category." },
  { term: "Utility", note: "Meta Category name." },
  { term: "Authentication", note: "Meta Category name." },
  { term: "Service", note: "Meta Category name. Capitalized only when it means the Category." },
  { term: "Slack", note: "Channel brand name." },
  { term: "Discord", note: "Channel brand name." },
  { term: "Telegram", note: "Channel brand name." },
  { term: "Paddle", note: "Payment provider name." },
];

export const NEVER_TRANSLATED_TERMS: readonly string[] = NEVER_TRANSLATED.map((t) => t.term);
