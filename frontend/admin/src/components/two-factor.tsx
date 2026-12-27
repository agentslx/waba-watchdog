// Two-Step Verification (TOTP) screens of the admin portal: sign-in step 2 and
// forced setup. The parts (setup steps, Recovery Codes, settings) are shared
// with the app (`@saas-template/auth/two-step`); this file gives them translated labels.
import type { AuthErrorCode } from "@saas-template/auth";
import { type MfaCodeLabels, MfaCodeForm } from "@saas-template/auth/react";
import { type TwoStepSettingsLabels, TotpSetup, useAuthCall } from "@saas-template/auth/two-step";
import { Button } from "@saas-template/ui";
import { KeyRound, ShieldCheck } from "lucide-react";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { API_ERROR_CODES, type ApiErrorCode } from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { CenteredCard } from "./centered-card";

/** Translated message for an auth error in a second-factor form. */
export function useMfaErrorMessage(): (code: AuthErrorCode) => string {
  const { t } = useTranslation();
  return (code) => {
    if (code === "invalid_code") return t("mfa.invalidCode");
    const known = (API_ERROR_CODES as readonly string[]).includes(code) ? (code as ApiErrorCode) : "generic";
    return t(`errors.${known}`);
  };
}

export function useTwoStepLabels(): TwoStepSettingsLabels {
  const { t } = useTranslation();
  return useMemo(
    () => ({
      enrollStart: t("mfa.enrollStart"),
      starting: t("mfa.starting"),
      scanStep: t("mfa.scanStep"),
      qrLabel: t("mfa.qrLabel"),
      manualKeyLabel: t("mfa.manualKeyLabel"),
      copyKey: t("mfa.copyKey"),
      copied: t("common.copied"),
      confirmStep: t("mfa.confirmStep"),
      confirm: t("mfa.confirm"),
      confirming: t("mfa.confirming"),
      expiresNote: (minutes) => t("mfa.expiresNote", { minutes }),
      recoveryTitle: t("mfa.recoveryTitle"),
      recoveryDescription: t("mfa.recoveryDescription"),
      recoveryListLabel: t("mfa.recoveryListLabel"),
      copyCodes: t("mfa.copyCodes"),
      downloadCodes: t("mfa.downloadCodes"),
      recoveryFileHeader: (email) => t("mfa.recoveryFileHeader", { email }),
      savedConfirm: t("mfa.savedConfirm"),
      loading: t("common.loading"),
      statusOn: t("security.statusOn"),
      statusOff: t("security.statusOff"),
      recoveryLeft: (count) => t("security.recoveryLeft", { count }),
      recoveryLow: t("security.recoveryLow"),
      codeLabel: t("security.codeLabel"),
      regenerateTitle: t("security.regenerateTitle"),
      regenerateBody: t("security.regenerateBody"),
      regenerate: t("security.regenerate"),
      regenerating: t("security.regenerating"),
      disableTitle: t("security.disableTitle"),
      disableBody: t("security.disableBody"),
      disable: t("security.disable"),
      disabling: t("security.disabling"),
      done: t("security.done"),
      continue: t("mfa.continue"),
    }),
    [t],
  );
}

/** Sign-in step 2 (after the email code or Google): TOTP or Recovery Code. */
export function MfaChallengePanel() {
  const { t } = useTranslation();
  const { store } = useAuth();
  const errorMessage = useMfaErrorMessage();
  const labels = useMemo<MfaCodeLabels>(
    () => ({
      codeLabel: t("mfa.codeLabel"),
      codeHint: t("mfa.codeHint"),
      verify: t("mfa.verify"),
      verifying: t("mfa.verifying"),
      useRecoveryCode: t("mfa.useRecoveryCode"),
      useAuthenticator: t("mfa.useAuthenticator"),
      recoveryLabel: t("mfa.recoveryLabel"),
      recoveryHint: t("mfa.recoveryHint"),
      startOver: t("mfa.startOver"),
    }),
    [t],
  );
  if (!store) return null;
  return (
    <CenteredCard>
      <div className="space-y-5">
        <div className="flex items-start gap-3">
          <ShieldCheck aria-hidden="true" className="mt-0.5 size-6 shrink-0 text-primary" />
          <div>
            <h1 className="text-lg font-semibold text-foreground">{t("mfa.challengeTitle")}</h1>
            <p className="mt-1 text-sm text-muted-foreground">{t("mfa.challengeDescription")}</p>
          </div>
        </div>
        <MfaCodeForm store={store} labels={labels} errorMessage={errorMessage} />
      </div>
    </CenteredCard>
  );
}

/**
 * Forced setup (admin without TOTP): start -> QR + manual key -> confirm with a
 * code -> Recovery Codes. `onEnabled` runs after the codes were saved.
 */
export function TotpEnrollmentPanel({ onEnabled }: { onEnabled(): void }) {
  const { t } = useTranslation();
  const auth = useAuth();
  const call = useAuthCall(auth);
  const labels = useTwoStepLabels();
  const errorMessage = useMfaErrorMessage();
  return (
    <CenteredCard>
      <TotpSetup
        auth={auth}
        call={call}
        email={auth.email ?? ""}
        labels={labels}
        recoveryLabels={labels}
        doneLabel={t("mfa.continue")}
        errorMessage={errorMessage}
        onEnabled={onEnabled}
        heading={
          <div className="flex items-start gap-3">
            <KeyRound aria-hidden="true" className="mt-0.5 size-6 shrink-0 text-primary" />
            <div>
              <h1 className="text-lg font-semibold text-foreground">{t("mfa.enrollTitle")}</h1>
              <p className="mt-1 text-sm text-muted-foreground">{t("mfa.enrollDescription")}</p>
            </div>
          </div>
        }
        idleExtra={
          <Button variant="ghost" className="w-full sm:w-auto" onClick={() => void auth.signOut()}>
            {t("auth.signOut")}
          </Button>
        }
      />
    </CenteredCard>
  );
}
