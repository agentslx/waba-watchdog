import type { ReactNode } from "react";
import { AppShell } from "@/components/app-shell";
import { WorkspaceGate } from "@/components/workspace-gate";
import { BillingProvider } from "@/lib/billing";
import { FeaturesProvider } from "@/lib/features";

// Signed-in app pages: the gate provisions the Workspace and enforces onboarding.
// Billing (Plan badge, trial banner) and the feature flags load alongside and never block the pages.
export default function AppLayout({ children }: { children: ReactNode }) {
  return (
    <WorkspaceGate mode="app">
      <BillingProvider>
        <FeaturesProvider>
          <AppShell>{children}</AppShell>
        </FeaturesProvider>
      </BillingProvider>
    </WorkspaceGate>
  );
}
