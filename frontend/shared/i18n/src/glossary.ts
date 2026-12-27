// Terms that stay exactly as written in every locale (product and brand names).
// `pnpm i18n:check` fails when en uses one of these and a translation drops it.
// Other product terms (Workspace, Plan, Entitlement, ...) ARE translated; see CONTEXT.md
// for their meaning and keep one consistent translation per locale.

export interface GlossaryTerm {
  term: string;
  note: string;
}

export const NEVER_TRANSLATED: readonly GlossaryTerm[] = [
  { term: "SaaS Template", note: "Product name." },
  { term: "Slack", note: "Channel brand name." },
  { term: "Discord", note: "Channel brand name." },
  { term: "Telegram", note: "Channel brand name." },
  { term: "Paddle", note: "Payment provider name." },
  { term: "Google", note: "Sign-in provider name." },
];

export const NEVER_TRANSLATED_TERMS: readonly string[] = NEVER_TRANSLATED.map((t) => t.term);
