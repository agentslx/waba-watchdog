// Options for the time zone and Workspace Currency pickers, built from the
// browser's Intl data and labelled in the UI locale.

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

/** IANA zones, UTC first, labelled "(GMT+07:00) Asia/Ho_Chi_Minh". */
export function timeZoneOptions(locale: string, ensure: string[] = []): Option[] {
  const zones = Array.from(new Set(["UTC", ...supported("timeZone"), ...ensure]));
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
    const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    return zone && supported("timeZone").includes(zone) ? zone : "UTC";
  } catch {
    return "UTC";
  }
}
