"use client";

// Email-code mode (default): own login against the `auth` Lambda (shared
// provider: `@waba/auth/react`, which also handles `?auth_mfa=required` after Google).
import { EmailAuthProvider as SharedEmailAuthProvider, useAuth } from "@waba/auth/react";
import type { ReactNode } from "react";
import { config } from "../config";

/** The session store (email-code mode only), or null in dev mode. */
export const useOptionalSessionStore = () => useAuth().store;

export function EmailAuthProvider({ children, apiUrl = config.authApiUrl }: { children: ReactNode; apiUrl?: string }) {
  return <SharedEmailAuthProvider apiUrl={apiUrl}>{children}</SharedEmailAuthProvider>;
}
