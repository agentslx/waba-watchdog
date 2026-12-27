// Email-code mode (default): the same own login as the customer app, against
// the `auth` Lambda (shared provider: `@saas-template/auth/react`). The backend decides on the admin role.
import { DevAuthProvider, EmailAuthProvider } from "@saas-template/auth/react";
import type { ReactNode } from "react";
import { type AuthMode, config } from "../config";

/** Picks the auth impl from the build config (see lib/config.ts); tests may pass `mode`. */
export function AuthProvider({ mode = config.authMode, children }: { mode?: AuthMode; children: ReactNode }) {
  return mode === "dev" ? (
    <DevAuthProvider>{children}</DevAuthProvider>
  ) : (
    <EmailAuthProvider apiUrl={config.authApiUrl}>{children}</EmailAuthProvider>
  );
}
