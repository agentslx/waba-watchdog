"use client";

import { Button } from "@waba/ui";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { CenteredLayout } from "./centered-layout";
import { ConnectWabaForm } from "./connect-waba";
import { WorkspaceGate } from "./workspace-gate";
import { WorkspaceSettingsForm } from "./workspace-settings-form";

const TOTAL_STEPS = 2;

/**
 * Onboarding wizard: 1. connect a WABA (Data Mode question, token guidance;
 * skippable), 2. time zone, Workspace Currency (preselected from the first
 * WABA's Meta currency) and language.
 */
export function OnboardingPanel() {
  const t = useTranslations("onboarding");
  return (
    <WorkspaceGate mode="onboarding">
      <CenteredLayout title={t("title")} description={t("description")} wide>
        <OnboardingSteps />
      </CenteredLayout>
    </WorkspaceGate>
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
        onConnected={(c) => {
          setConnected(true);
          setWabaCurrency(c.connection.wabas.find((w) => w.currency)?.currency ?? undefined);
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
