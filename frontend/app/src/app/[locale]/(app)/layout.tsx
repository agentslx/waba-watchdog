import type { ReactNode } from "react";
import { AppShell } from "@/components/app-shell";
import { WorkspaceGate } from "@/components/workspace-gate";

// Signed-in app pages: the gate provisions the Workspace and enforces onboarding.
export default function AppLayout({ children }: { children: ReactNode }) {
  return (
    <WorkspaceGate mode="app">
      <AppShell>{children}</AppShell>
    </WorkspaceGate>
  );
}
