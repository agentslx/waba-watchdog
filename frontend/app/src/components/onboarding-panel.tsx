"use client";

import { useTranslations } from "next-intl";
import { CenteredLayout } from "./centered-layout";
import { WorkspaceGate } from "./workspace-gate";
import { WorkspaceSettingsForm } from "./workspace-settings-form";

export function OnboardingPanel() {
  const t = useTranslations("onboarding");
  return (
    <WorkspaceGate mode="onboarding">
      <CenteredLayout title={t("title")} description={t("description")} wide>
        <WorkspaceSettingsForm variant="onboarding" />
      </CenteredLayout>
    </WorkspaceGate>
  );
}
