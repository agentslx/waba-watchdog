// Small ICU translator used at build time (.astro) and inside React islands.
// No catalogs here, so islands only ship the section of messages they receive.
import { IntlMessageFormat } from "intl-messageformat";

type MessageTree = { readonly [key: string]: string | MessageTree };

/** Dotted paths of the string leaves of a catalog: "hero.title" | "hero.note" | ... */
export type MessageKey<T> = {
  [K in keyof T & string]: T[K] extends string ? K : `${K}.${MessageKey<T[K]>}`;
}[keyof T & string];

export type MessageValues = Record<string, string | number>;
export type Translator<T> = (key: MessageKey<T>, values?: MessageValues) => string;

function lookup(tree: MessageTree, key: string): string {
  let node: string | MessageTree | undefined = tree;
  for (const part of key.split(".")) {
    node = typeof node === "object" ? node[part] : undefined;
  }
  if (typeof node !== "string") throw new Error(`missing message ${key}`);
  return node;
}

/** Translator over a catalog or a section of it (islands get only their section). */
export function createTranslator<T extends MessageTree>(messages: T, locale: string): Translator<T> {
  const cache = new Map<string, IntlMessageFormat>();
  return (key, values) => {
    let format = cache.get(key);
    if (!format) {
      format = new IntlMessageFormat(lookup(messages, key), locale);
      cache.set(key, format);
    }
    return String(format.format(values));
  };
}
