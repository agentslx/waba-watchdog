"use client";

import type { AppLocale } from "@waba/i18n";
import { createContext, type ReactNode, useCallback, useContext, useMemo, useState } from "react";
import { type Account, authorized, updateLanguage, updateWorkspace, type WorkspacePatch } from "./api";
import { useAuth } from "./auth/context";

export interface AccountState {
  account: Account;
  saveWorkspace(patch: WorkspacePatch): Promise<Account>;
  saveLanguage(language: AppLocale): Promise<Account>;
}

const AccountContext = createContext<AccountState | null>(null);

/** Account of the signed-in user. Only inside <WorkspaceGate>. */
export function useAccount(): AccountState {
  const state = useContext(AccountContext);
  if (!state) throw new Error("useAccount must be used inside <WorkspaceGate>");
  return state;
}

/** Same, or null outside the gate (e.g. on the sign-in page). */
export const useOptionalAccount = () => useContext(AccountContext);

export function AccountProvider({ initial, children }: { initial: Account; children: ReactNode }) {
  const auth = useAuth();
  const [account, setAccount] = useState(initial);

  const withToken = useCallback(
    async (call: (token: string) => Promise<Account>) => {
      const next = await authorized(auth, call);
      setAccount(next);
      return next;
    },
    [auth],
  );

  const state = useMemo<AccountState>(
    () => ({
      account,
      saveWorkspace: (patch) => withToken((t) => updateWorkspace(t, patch)),
      saveLanguage: (language) => withToken((t) => updateLanguage(t, language)),
    }),
    [account, withToken],
  );

  return <AccountContext.Provider value={state}>{children}</AccountContext.Provider>;
}
