// Splits running text so email addresses can be rendered as mailto links.
export type TextPart = { kind: "text"; value: string } | { kind: "email"; value: string };

const EMAIL = /[\w.+-]+@[\w-]+(?:\.[\w-]+)+/g;

export function splitEmails(text: string): TextPart[] {
  const parts: TextPart[] = [];
  let last = 0;
  for (const match of text.matchAll(EMAIL)) {
    // A trailing dot ends the sentence, not the address.
    const value = match[0].replace(/\.$/, "");
    const start = match.index;
    if (start > last) parts.push({ kind: "text", value: text.slice(last, start) });
    parts.push({ kind: "email", value });
    last = start + value.length;
  }
  if (last < text.length) parts.push({ kind: "text", value: text.slice(last) });
  return parts;
}
