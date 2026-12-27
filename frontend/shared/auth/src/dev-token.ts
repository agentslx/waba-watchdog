// Dev auth token format, shared with the backend (infra-auth `dev.rs`) and the e2e fixtures.
// One format and storage key for the app and the admin portal (a dev identity works in both).

export const DEV_AUTH_STORAGE_KEY = "saas_template.devAuth";

export interface DevIdentity {
  sub: string;
  email: string;
  role?: "admin";
}

const toBase64Url = (text: string) => {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  bytes.forEach((b) => (binary += String.fromCharCode(b)));
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
};

export function devToken(identity: DevIdentity): string {
  return `dev.${toBase64Url(JSON.stringify({ ...identity, email_verified: true }))}`;
}

export function devIdentity(email: string, admin: boolean): DevIdentity {
  const normalized = email.trim().toLowerCase();
  const sub = `dev_${normalized.replace(/[^a-z0-9]+/g, "_")}`;
  return admin ? { sub, email: normalized, role: "admin" } : { sub, email: normalized };
}

