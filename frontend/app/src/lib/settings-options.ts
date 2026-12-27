// Options for the time zone and Workspace Currency pickers, built from the
// browser's Intl data and labelled in the UI locale.
import TIME_ZONE_ALIASES from "./time-zone-aliases.json";

/** `X..` ISO 4217 codes that are real currencies; other X codes (metals, funds, test) are not offered. */
const X_CURRENCIES = ["XAF", "XCD", "XOF", "XPF"];

export interface Option {
  value: string;
  label: string;
}

const supported = (key: "timeZone" | "currency"): string[] => {
  try {
    return Intl.supportedValuesOf(key);
  } catch {
    return [];
  }
};

/** Offset like "GMT+07:00" for a zone, in the UI locale's notation. */
function offsetName(locale: string, timeZone: string): string {
  try {
    const parts = new Intl.DateTimeFormat(locale, { timeZone, timeZoneName: "longOffset" }).formatToParts(new Date());
    return parts.find((p) => p.type === "timeZoneName")?.value ?? "";
  } catch {
    return "";
  }
}

/**
 * Modern IANA name of a zone: browsers' ICU still lists or reports old names
 * (Asia/Saigon, Asia/Calcutta) next to the modern ones (Asia/Ho_Chi_Minh,
 * Asia/Kolkata). Same map as the backend `Timezone::parse` (checked by its test).
 */
export function canonicalTimeZone(zone: string): string {
  return (TIME_ZONE_ALIASES as Record<string, string>)[zone] ?? zone;
}

/** Zones offered in the picker: modern names only, UTC first, then by name. */
function timeZones(): string[] {
  const zones = new Set(supported("timeZone").map(canonicalTimeZone));
  zones.delete("UTC");
  return ["UTC", ...Array.from(zones).sort()];
}

/** IANA zones, UTC first, labelled "(GMT+07:00) Asia/Ho_Chi_Minh". */
export function timeZoneOptions(locale: string, ensure: string[] = []): Option[] {
  const zones = Array.from(new Set([...timeZones(), ...ensure.map(canonicalTimeZone)]));
  return zones.map((zone) => {
    const offset = offsetName(locale, zone);
    return { value: zone, label: offset ? `(${offset}) ${zone.replace(/_/g, " ")}` : zone };
  });
}

/** Active ISO 4217 currencies labelled "VND · Vietnamese dong" in the UI locale, sorted by code. */
export function currencyOptions(locale: string, ensure: string[] = []): Option[] {
  let names: Intl.DisplayNames | null = null;
  try {
    names = new Intl.DisplayNames([locale], { type: "currency" });
  } catch {
    names = null;
  }
  const codes = Array.from(new Set([...supported("currency"), ...ensure]))
    .filter((c) => !c.startsWith("X") || X_CURRENCIES.includes(c))
    .sort();
  return codes.map((code) => {
    const name = names?.of(code);
    return { value: code, label: name && name !== code ? `${code} · ${name}` : code };
  });
}

/** Browser time zone when it is a known IANA zone, else UTC. */
export function browserTimeZone(): string {
  try {
    const zone = canonicalTimeZone(Intl.DateTimeFormat().resolvedOptions().timeZone ?? "");
    return zone && timeZones().includes(zone) ? zone : "UTC";
  } catch {
    return "UTC";
  }
}
