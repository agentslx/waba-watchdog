import type { ReactNode } from "react";
import { AppShell } from "@/components/app-shell";
import { WorkspaceGate } from "@/components/workspace-gate";
import { BillingProvider } from "@/lib/billing";

// Signed-in app pages: the gate provisions the Workspace and enforces onboarding.
// Billing (Plan badge, trial banner) loads alongside and never blocks the pages.
export default function AppLayout({ children }: { children: ReactNode }) {
  return (
    <WorkspaceGate mode="app">
      <BillingProvider>
        <AppShell>{children}</AppShell>
      </BillingProvider>
    </WorkspaceGate>
  );
}
