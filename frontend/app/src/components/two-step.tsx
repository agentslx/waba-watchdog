"use client";

// Two-Step Verification in the app: translated labels for the shared parts
// (`@saas-template/auth/react` MfaCodeForm, `@saas-template/auth/two-step`) and the sign-in step 2.
import type { AuthErrorCode, Session, SessionStore } from "@saas-template/auth";
import { type MfaCodeLabels, MfaCodeForm } from "@saas-template/auth/react";
import type { TwoStepSettingsLabels } from "@saas-template/auth/two-step";
import { useTranslations } from "next-intl";
import { useMemo } from "react";
import { API_ERROR_CODES, type ApiErrorCode } from "@/lib/api";

const ERROR_CODES = API_ERROR_CODES as readonly string[];

/** Translated message for an auth error in a second-factor form. */
export function useTwoStepErrorMessage(): (code: AuthErrorCode) => string {
  const t = useTranslations("twoStep");
  const te = useTranslations("errors");
  return (code) => (code === "invalid_code" ? t("invalidCode") : te(ERROR_CODES.includes(code) ? (code as ApiErrorCode) : "generic"));
}

export function useMfaCodeLabels(): MfaCodeLabels {
  const t = useTranslations("twoStep");
  return useMemo(
    () => ({
      codeLabel: t("codeLabel"),
      codeHint: t("codeHint"),
      verify: t("verify"),
      verifying: t("verifying"),
      useRecoveryCode: t("useRecoveryCode"),
      useAuthenticator: t("useAuthenticator"),
      recoveryLabel: t("recoveryLabel"),
      recoveryHint: t("recoveryHint"),
      startOver: t("startOver"),
    }),
    [t],
  );
}

export function useTwoStepSettingsLabels(): TwoStepSettingsLabels {
  const t = useTranslations("twoStep");
  const ta = useTranslations("auth");
  return useMemo(
    () => ({
      enrollStart: t("enrollStart"),
      starting: t("starting"),
      scanStep: t("scanStep"),
      qrLabel: t("qrLabel"),
      manualKeyLabel: t("manualKeyLabel"),
      copyKey: t("copyKey"),
      copied: t("copied"),
      confirmStep: t("confirmStep"),
      confirm: t("confirm"),
      confirming: t("confirming"),
      expiresNote: (minutes) => t("expiresNote", { minutes }),
      recoveryTitle: t("recoveryTitle"),
      recoveryDescription: t("recoveryDescription"),
      recoveryListLabel: t("recoveryListLabel"),
      copyCodes: t("copyCodes"),
      downloadCodes: t("downloadCodes"),
      recoveryFileHeader: (email) => t("recoveryFileHeader", { email }),
      savedConfirm: t("savedConfirm"),
      loading: ta("loading"),
      statusOn: t("statusOn"),
      statusOff: t("statusOff"),
      recoveryLeft: (count) => t("recoveryLeft", { count }),
      recoveryLow: t("recoveryLow"),
      codeLabel: t("settingsCodeLabel"),
      regenerateTitle: t("regenerateTitle"),
      regenerateBody: t("regenerateBody"),
      regenerate: t("regenerate"),
      regenerating: t("regenerating"),
      disableTitle: t("disableTitle"),
      disableBody: t("disableBody"),
      disable: t("disable"),
      disabling: t("disabling"),
      done: t("done"),
      continue: t("continue"),
    }),
    [t, ta],
  );
}

/** Sign-in step 2 (after the email code or Google): a TOTP code or a Recovery Code. */
export function MfaChallenge({ store, onSignedIn }: { store: SessionStore; onSignedIn(session: Session): void }) {
  const labels = useMfaCodeLabels();
  const errorMessage = useTwoStepErrorMessage();
  return <MfaCodeForm store={store} labels={labels} errorMessage={errorMessage} onSignedIn={onSignedIn} />;
}
