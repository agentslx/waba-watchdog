"use client";

import type { AppLocale } from "@saas-template/i18n";
import { createContext, type ReactNode, useCallback, useContext, useMemo, useState } from "react";
import { type Profile, authorized, updateLanguage, updateWorkspace, type WorkspacePatch } from "./api";
import { useAuth } from "./auth/context";

export interface ProfileState {
  profile: Profile;
  saveWorkspace(patch: WorkspacePatch): Promise<Profile>;
  saveLanguage(language: AppLocale): Promise<Profile>;
}

const ProfileContext = createContext<ProfileState | null>(null);

/** Profile of the signed-in user. Only inside <WorkspaceGate>. */
export function useProfile(): ProfileState {
  const state = useContext(ProfileContext);
  if (!state) throw new Error("useProfile must be used inside <WorkspaceGate>");
  return state;
}

/** Same, or null outside the gate (e.g. on the sign-in page). */
export const useOptionalProfile = () => useContext(ProfileContext);

export function ProfileProvider({ initial, children }: { initial: Profile; children: ReactNode }) {
  const auth = useAuth();
  const [profile, setProfile] = useState(initial);

  const withToken = useCallback(
    async (call: (token: string) => Promise<Profile>) => {
      const next = await authorized(auth, call);
      setProfile(next);
      return next;
    },
    [auth],
  );

  const state = useMemo<ProfileState>(
    () => ({
      profile,
      saveWorkspace: (patch) => withToken((t) => updateWorkspace(t, patch)),
      saveLanguage: (language) => withToken((t) => updateLanguage(t, language)),
    }),
    [profile, withToken],
  );

  return <ProfileContext.Provider value={state}>{children}</ProfileContext.Provider>;
}
