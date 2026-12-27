"use client";

import type { ReactNode } from "react";
import { config } from "../config";
import { DevAuthProvider } from "./dev-auth";
import { EmailAuthProvider } from "./email-auth";

/** Picks the auth impl from the build config (see lib/config.ts). */
export function AuthProvider({ children }: { children: ReactNode }) {
  return config.authMode === "dev" ? (
    <DevAuthProvider>{children}</DevAuthProvider>
  ) : (
    <EmailAuthProvider>{children}</EmailAuthProvider>
  );
}
