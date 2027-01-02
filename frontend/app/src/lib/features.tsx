"use client";

// Feature flags of the Workspace (GET /workspace/features), loaded once inside the
// signed-in area and again when the tab comes back after `STALE_MS` (the backend
// caches 30 s too). Never blocking. Rule while unknown (loading, failed): basic
// features stay visible (the backend still refuses a disabled one), optional ones
// such as AI review stay hidden. So: hide a basic feature only when `=== false`,
// show an optional one only when `=== true`.
import { createContext, type ReactNode, useContext, useEffect, useState } from "react";
import { authorized, type Features, getFeatures } from "./api";
import { useAuth } from "./auth/context";

/** Flags the app reads (catalog `shared_entities::flag_catalog`). */
export type FeatureName =
  | "lint_rules"
  | "ai_lint"
  | "waba_connections"
  | "webhook_mode"
  | "template_monitoring"
  | "tech_provider"
  | "appeal_pack"
  | "appeal_pack_ai_text"
  | "bsp_reconciliation"
  | "alerts"
  | "quality_monitoring"
  | "budgets"
  | "alert_channels"
  | "action_webhook";

const STALE_MS = 30_000;

const FeaturesContext = createContext<Features | null>(null);

/** On / off for the Workspace; `undefined` while unknown (see the rule above). */
export function useFeature(name: FeatureName): boolean | undefined {
  return useContext(FeaturesContext)?.[name];
}

export function FeaturesProvider({ children }: { children: ReactNode }) {
  const auth = useAuth();
  const [features, setFeatures] = useState<Features | null>(null);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    let cancelled = false;
    let loadedAt = 0;
    const load = async () => {
      loadedAt = Date.now();
      try {
        const next = await authorized(auth, getFeatures);
        if (!cancelled) setFeatures(next);
      } catch {
        // Unknown stays unknown: see the rule above.
      }
    };
    const onVisible = () => {
      if (document.visibilityState === "visible" && Date.now() - loadedAt > STALE_MS) void load();
    };
    void load();
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      cancelled = true;
      document.removeEventListener("visibilitychange", onVisible);
    };
    // `auth` is stable across token refreshes (it changes with the signed-in user only).
  }, [auth]);

  return <FeaturesContext.Provider value={features}>{children}</FeaturesContext.Provider>;
}

/** Renders `children` unless the feature is known to be off. */
export function UnlessFeatureOff({ name, children }: { name: FeatureName; children: ReactNode }) {
  return useFeature(name) === false ? null : <>{children}</>;
}
