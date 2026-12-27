"use client";

import { Button } from "@waba/ui";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { FeaturesProvider, useFeature } from "@/lib/features";
import { CenteredLayout } from "./centered-layout";
import { ConnectWabaForm } from "./connect-waba";
import { WorkspaceGate } from "./workspace-gate";
import { WorkspaceSettingsForm } from "./workspace-settings-form";

const TOTAL_STEPS = 2;

/**
 * Onboarding wizard: 1. connect a WABA (Data Mode question, token guidance;
 * skippable), 2. time zone, Workspace Currency (preselected from the first
 * WABA's Meta currency) and language. With the `waba_connections` flag off
 * there is no connect step: only the settings.
 */
export function OnboardingPanel() {
  return (
    <WorkspaceGate mode="onboarding">
      <FeaturesProvider>
        <OnboardingContent />
      </FeaturesProvider>
    </WorkspaceGate>
  );
}

function OnboardingContent() {
  const t = useTranslations("onboarding");
  const connectionsOff = useFeature("waba_connections") === false;
  return (
    <CenteredLayout title={t("title")} description={connectionsOff ? t("descriptionSettingsOnly") : t("description")} wide>
      {connectionsOff ? (
        <>
          <h2 className="mb-5 text-base font-semibold text-foreground">{t("settingsTitle")}</h2>
          <WorkspaceSettingsForm variant="onboarding" />
        </>
      ) : (
        <OnboardingSteps />
      )}
    </CenteredLayout>
  );
}

function OnboardingSteps() {
  const t = useTranslations("onboarding");
  const [step, setStep] = useState<1 | 2>(1);
  const [connected, setConnected] = useState(false);
  const [wabaCurrency, setWabaCurrency] = useState<string | undefined>();

  const heading = (
    <div className="mb-5">
      <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
        {t("stepOf", { current: step, total: TOTAL_STEPS })}
      </p>
      <h2 className="mt-1 text-base font-semibold text-foreground">
        {step === 1 ? t("connectTitle") : t("settingsTitle")}
      </h2>
      {step === 1 ? <p className="mt-1 text-sm text-muted-foreground">{t("connectDescription")}</p> : null}
    </div>
  );

  if (step === 2) {
    return (
      <>
        {heading}
        <WorkspaceSettingsForm variant="onboarding" initialCurrency={wabaCurrency} />
      </>
    );
  }

  return (
    <>
      {heading}
      <ConnectWabaForm
        onConnected={(connection) => {
          setConnected(true);
          setWabaCurrency(connection.wabas.find((w) => w.currency)?.currency ?? undefined);
        }}
      />
      <div className="mt-6 flex justify-end border-t border-border pt-4">
        {connected ? (
          <Button onClick={() => setStep(2)}>{t("continue")}</Button>
        ) : (
          <Button variant="ghost" onClick={() => setStep(2)}>
            {t("skip")}
          </Button>
        )}
      </div>
    </>
  );
}
