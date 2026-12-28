// Small parts shared by the Alert settings page and the Playbook editor.
import { LOCALE_INFO } from "@waba/i18n";
import { useTranslation } from "react-i18next";
import { Mono } from "./format";

/**
 * Catalog text for a key built from server data (threshold key, variant,
 * step, ...), or `null` when the catalog has no such entry yet (the caller
 * shows the raw value instead).
 */
export function useCatalogText(): (key: string) => string | null {
  const { t, i18n } = useTranslation();
  return (key) => (i18n.exists(key) ? t(key as "alertSettings.title") : null);
}

/** Autonym of a content locale; the raw tag when unknown. */
export function localeAutonym(tag: string): string {
  return (LOCALE_INFO as Record<string, { autonym: string } | undefined>)[tag]?.autonym ?? tag;
}

export function LocaleName({ tag }: { tag: string }) {
  const known = (LOCALE_INFO as Record<string, unknown>)[tag] !== undefined;
  return known ? <span lang={tag}>{localeAutonym(tag)}</span> : <Mono>{tag}</Mono>;
}
