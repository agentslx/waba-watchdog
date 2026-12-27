// Two-step verification (TOTP) screens of the admin portal: sign-in step 2,
// forced enrollment (QR, manual key, confirm, recovery codes) and the parts the
// Security page reuses. Calls go to the `auth` Lambda through `@waba/auth`.
import { type AuthClient, AuthError, type AuthErrorCode, type TotpEnrollment, withToken } from "@waba/auth";
import { type MfaCodeLabels, MfaCodeForm, RecoveryCodeList, TotpQrCode, isTotpCode } from "@waba/auth/react";
import { Button, Callout, Field, Input, describedBy } from "@waba/ui";
import { Check, Copy, Download, KeyRound, ShieldCheck } from "lucide-react";
import { type FormEvent, useMemo, useState } from "react";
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

/** Runs a two-factor settings call with the access token (one refresh + retry on 401). */
export function useAuthCall() {
  const auth = useAuth();
  return async <T,>(call: (client: AuthClient, token: string) => Promise<T>): Promise<T> => {
    const store = auth.store;
    if (!store) throw new AuthError(0, "generic");
    return withToken(
      (options) => auth.getToken(options),
      (token) => call(store.client, token),
      (e) => e instanceof AuthError && e.status === 401,
      () => new AuthError(401, "unauthorized"),
    );
  };
}

const codeOf = (e: unknown): AuthErrorCode => (e instanceof AuthError ? e.code : "generic");

/** Sign-in step 2 (after the email code or Google): TOTP or recovery code. */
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

/** Copy button with a short "Copied" confirmation (announced to screen readers). */
function CopyButton({ text, label }: { text: string; label: string }) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  return (
    <Button
      variant="secondary"
      onClick={() => {
        void navigator.clipboard?.writeText(text).then(() => {
          setCopied(true);
          window.setTimeout(() => setCopied(false), 2000);
        });
      }}
    >
      {copied ? <Check aria-hidden="true" className="size-4" /> : <Copy aria-hidden="true" className="size-4" />}
      <span aria-live="polite">{copied ? t("common.copied") : label}</span>
    </Button>
  );
}

/** A code field (TOTP or recovery code) with its error, for settings actions. */
export function SecondFactorField({
  id,
  label,
  value,
  onChange,
  error,
  totpOnly = false,
}: {
  id: string;
  label: string;
  value: string;
  onChange(value: string): void;
  error?: string;
  totpOnly?: boolean;
}) {
  return (
    <Field id={id} label={label} error={error}>
      <Input
        id={id}
        name={id}
        type="text"
        inputMode={totpOnly ? "numeric" : "text"}
        autoComplete="one-time-code"
        autoCapitalize="off"
        spellCheck={false}
        maxLength={totpOnly ? 6 : 16}
        required
        value={value}
        onChange={(e) => onChange(totpOnly ? e.target.value.replace(/\D/g, "").slice(0, 6) : e.target.value.replace(/[^0-9A-Za-z-]/g, "").slice(0, 16))}
        className="font-mono tracking-widest"
        aria-invalid={error ? true : undefined}
        aria-describedby={describedBy(id, undefined, error)}
      />
    </Field>
  );
}

/** Recovery codes shown once: copy, download, "I saved them", continue. */
export function RecoveryCodesPanel({ codes, onDone, doneLabel }: { codes: string[]; onDone(): void; doneLabel: string }) {
  const { t } = useTranslation();
  const { email } = useAuth();
  const [saved, setSaved] = useState(false);
  const text = `${t("mfa.recoveryFileHeader", { email: email ?? "" })}\n\n${codes.join("\n")}\n`;
  const download = () => {
    const url = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = "waba-watchdog-recovery-codes.txt";
    a.click();
    URL.revokeObjectURL(url);
  };
  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-base font-semibold text-foreground">{t("mfa.recoveryTitle")}</h2>
        <p className="mt-1 text-sm text-muted-foreground">{t("mfa.recoveryDescription")}</p>
      </div>
      <RecoveryCodeList codes={codes} label={t("mfa.recoveryListLabel")} />
      <div className="flex flex-wrap gap-2">
        <CopyButton text={codes.join("\n")} label={t("mfa.copyCodes")} />
        <Button variant="secondary" onClick={download}>
          <Download aria-hidden="true" className="size-4" />
          <span>{t("mfa.downloadCodes")}</span>
        </Button>
      </div>
      <label className="flex cursor-pointer items-center gap-2 text-sm text-foreground">
        <input type="checkbox" className="size-4 cursor-pointer accent-primary" checked={saved} onChange={(e) => setSaved(e.target.checked)} />
        {t("mfa.savedConfirm")}
      </label>
      <Button className="w-full" disabled={!saved} onClick={onDone}>
        {doneLabel}
      </Button>
    </div>
  );
}

type EnrollState = { kind: "idle" } | { kind: "started"; enrollment: TotpEnrollment } | { kind: "codes"; codes: string[] };

/**
 * Forced enrollment (admin without TOTP): start -> QR + manual key -> confirm
 * with a code -> recovery codes. `onEnabled` runs after the codes were saved.
 */
export function TotpEnrollmentPanel({ onEnabled }: { onEnabled(): void }) {
  const { t } = useTranslation();
  const auth = useAuth();
  const call = useAuthCall();
  const errorMessage = useMfaErrorMessage();
  const [state, setState] = useState<EnrollState>({ kind: "idle" });
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AuthErrorCode | null>(null);

  async function start() {
    setBusy(true);
    setError(null);
    try {
      const enrollment = await call((c, token) => c.startTotpEnrollment(token));
      setState({ kind: "started", enrollment });
      setCode("");
    } catch (e) {
      setError(codeOf(e));
    } finally {
      setBusy(false);
    }
  }

  async function confirm(event: FormEvent) {
    event.preventDefault();
    if (!isTotpCode(code)) {
      setError("invalid_code");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const codes = await call((c, token) => c.confirmTotp(token, code));
      // A fresh access token now carries the second factor.
      await auth.store?.reload();
      setState({ kind: "codes", codes });
    } catch (e) {
      const failure = codeOf(e);
      setError(failure);
      setCode("");
      if (failure === "mfa_enrollment_expired") setState({ kind: "idle" });
    } finally {
      setBusy(false);
    }
  }

  const message = error ? errorMessage(error) : undefined;
  return (
    <CenteredCard>
      <div className="space-y-5">
        {state.kind !== "codes" ? (
          <div className="flex items-start gap-3">
            <KeyRound aria-hidden="true" className="mt-0.5 size-6 shrink-0 text-primary" />
            <div>
              <h1 className="text-lg font-semibold text-foreground">{t("mfa.enrollTitle")}</h1>
              <p className="mt-1 text-sm text-muted-foreground">{t("mfa.enrollDescription")}</p>
            </div>
          </div>
        ) : null}
        {state.kind === "idle" ? (
          <div className="space-y-3">
            {message ? (
              <Callout tone="danger" role="alert">
                {message}
              </Callout>
            ) : null}
            <Button className="w-full" disabled={busy} onClick={() => void start()}>
              {busy ? t("mfa.starting") : t("mfa.enrollStart")}
            </Button>
            <Button variant="ghost" className="w-full" onClick={() => void auth.signOut()}>
              {t("auth.signOut")}
            </Button>
          </div>
        ) : null}
        {state.kind === "started" ? (
          <form className="space-y-5" onSubmit={(e) => void confirm(e)} noValidate>
            <ol className="space-y-5">
              <li className="space-y-3">
                <p className="text-sm font-medium text-foreground">{t("mfa.scanStep")}</p>
                <div className="flex justify-center">
                  <TotpQrCode uri={state.enrollment.otpauth_uri} label={t("mfa.qrLabel")} />
                </div>
                <div className="space-y-1.5">
                  <p id="manual-key-label" className="text-xs text-muted-foreground">
                    {t("mfa.manualKeyLabel")}
                  </p>
                  <div className="flex flex-wrap items-center gap-2">
                    <code
                      aria-labelledby="manual-key-label"
                      translate="no"
                      className="min-w-0 flex-1 rounded-md border border-border bg-surface-muted px-3 py-2 font-mono text-sm break-all"
                    >
                      {state.enrollment.manual_key.replace(/(.{4})/g, "$1 ").trim()}
                    </code>
                    <CopyButton text={state.enrollment.manual_key} label={t("mfa.copyKey")} />
                  </div>
                </div>
              </li>
              <li className="space-y-3">
                <SecondFactorField
                  id="totp-confirm"
                  label={t("mfa.confirmStep")}
                  value={code}
                  onChange={setCode}
                  error={message}
                  totpOnly
                />
              </li>
            </ol>
            <p className="text-xs text-muted-foreground">
              {t("mfa.expiresNote", { minutes: Math.round(state.enrollment.expires_in / 60) })}
            </p>
            <Button type="submit" className="w-full" disabled={busy}>
              {busy ? t("mfa.confirming") : t("mfa.confirm")}
            </Button>
          </form>
        ) : null}
        {state.kind === "codes" ? <RecoveryCodesPanel codes={state.codes} onDone={onEnabled} doneLabel={t("mfa.continue")} /> : null}
      </div>
    </CenteredCard>
  );
}
