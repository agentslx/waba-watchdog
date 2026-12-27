// Two-Step Verification (TOTP) settings, shared by the app Profile page and the
// admin portal: set up (QR, manual key, confirm, Recovery Codes), status, new
// Recovery Codes, turn off. Calls go to the `auth` Lambda with the access token.
// No UI text inside: callers pass translated labels and an error translator.
import { Badge, Button, Callout, Field, Input, Spinner, describedBy } from "@saas-template/ui";
import { Check, CircleCheck, Copy, Download, TriangleAlert } from "lucide-react";
import { type FormEvent, type ReactNode, useCallback, useEffect, useState } from "react";
import { type AuthClient, AuthError, type AuthErrorCode, type TotpEnrollment, type TotpStatus } from "./client.ts";
import type { Auth } from "./provider.tsx";
import { RecoveryCodeList, TotpQrCode, isTotpCode, normalizeSecondFactorInput } from "./react.tsx";
import { withToken } from "./session.ts";

export interface TwoStepSetupLabels {
  enrollStart: string;
  starting: string;
  scanStep: string;
  qrLabel: string;
  manualKeyLabel: string;
  copyKey: string;
  copied: string;
  confirmStep: string;
  confirm: string;
  confirming: string;
  expiresNote(minutes: number): string;
}

export interface RecoveryCodesLabels {
  recoveryTitle: string;
  recoveryDescription: string;
  recoveryListLabel: string;
  copyCodes: string;
  copied: string;
  downloadCodes: string;
  /** First line of the downloaded file. */
  recoveryFileHeader(email: string): string;
  savedConfirm: string;
}

export interface TwoStepSettingsLabels extends TwoStepSetupLabels, RecoveryCodesLabels {
  loading: string;
  statusOn: string;
  statusOff: string;
  recoveryLeft(count: number): string;
  recoveryLow: string;
  /** Field label for a TOTP code or a Recovery Code. */
  codeLabel: string;
  regenerateTitle: string;
  regenerateBody: string;
  regenerate: string;
  regenerating: string;
  disableTitle: string;
  disableBody: string;
  disable: string;
  disabling: string;
  /** Button after new Recovery Codes were saved. */
  done: string;
  /** Button after setup: the Recovery Codes were saved. */
  continue: string;
}

/** A two-factor settings call with the access token (one refresh + retry on 401). */
export type AuthCall = <T>(call: (client: AuthClient, token: string) => Promise<T>) => Promise<T>;

export function useAuthCall(auth: Pick<Auth, "getToken" | "store">): AuthCall {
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

/** Copy button with a short "Copied" confirmation (announced to screen readers). */
export function CopyButton({ text, label, copiedLabel }: { text: string; label: string; copiedLabel: string }) {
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
      <span aria-live="polite">{copied ? copiedLabel : label}</span>
    </Button>
  );
}

/** A code field (TOTP or Recovery Code) with its error, for settings actions. */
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
        onChange={(e) => onChange(totpOnly ? e.target.value.replace(/\D/g, "").slice(0, 6) : normalizeSecondFactorInput(e.target.value))}
        className="font-mono tracking-widest"
        aria-invalid={error ? true : undefined}
        aria-describedby={describedBy(id, undefined, error)}
      />
    </Field>
  );
}

/** Recovery Codes shown once: copy, download, "I saved them", continue. */
export function RecoveryCodesPanel({
  codes,
  email,
  labels,
  doneLabel,
  onDone,
}: {
  codes: string[];
  email: string;
  labels: RecoveryCodesLabels;
  doneLabel: string;
  onDone(): void;
}) {
  const [saved, setSaved] = useState(false);
  const text = `${labels.recoveryFileHeader(email)}\n\n${codes.join("\n")}\n`;
  const download = () => {
    const url = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = "saas-template-recovery-codes.txt";
    a.click();
    URL.revokeObjectURL(url);
  };
  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-base font-semibold text-foreground">{labels.recoveryTitle}</h2>
        <p className="mt-1 text-sm text-muted-foreground">{labels.recoveryDescription}</p>
      </div>
      <RecoveryCodeList codes={codes} label={labels.recoveryListLabel} />
      <div className="flex flex-wrap gap-2">
        <CopyButton text={codes.join("\n")} label={labels.copyCodes} copiedLabel={labels.copied} />
        <Button variant="secondary" onClick={download}>
          <Download aria-hidden="true" className="size-4" />
          <span>{labels.downloadCodes}</span>
        </Button>
      </div>
      <label className="flex cursor-pointer items-center gap-2 text-sm text-foreground">
        <input type="checkbox" className="size-4 cursor-pointer accent-primary" checked={saved} onChange={(e) => setSaved(e.target.checked)} />
        {labels.savedConfirm}
      </label>
      <Button className="w-full sm:w-auto" disabled={!saved} onClick={onDone}>
        {doneLabel}
      </Button>
    </div>
  );
}

type SetupState = { kind: "idle" } | { kind: "started"; enrollment: TotpEnrollment } | { kind: "codes"; codes: string[] };

/**
 * Turns TOTP on: start -> QR + manual key -> confirm with a code -> Recovery
 * Codes. The store reloads after the confirm (the token then carries the second
 * factor); `onEnabled` runs after the codes were saved. `idleExtra` is shown
 * next to the start button.
 */
export function TotpSetup({
  auth,
  call,
  email,
  labels,
  recoveryLabels,
  doneLabel,
  errorMessage,
  onEnabled,
  idleExtra,
  /** Header shown above the setup steps (not above the Recovery Codes). */
  heading,
}: {
  auth: Pick<Auth, "store">;
  call: AuthCall;
  email: string;
  labels: TwoStepSetupLabels;
  recoveryLabels: RecoveryCodesLabels;
  doneLabel: string;
  errorMessage(code: AuthErrorCode): string;
  onEnabled(): void;
  idleExtra?: ReactNode;
  heading?: ReactNode;
}) {
  const [state, setState] = useState<SetupState>({ kind: "idle" });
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
  if (state.kind === "codes") {
    return <RecoveryCodesPanel codes={state.codes} email={email} labels={recoveryLabels} doneLabel={doneLabel} onDone={onEnabled} />;
  }
  return (
    <div className="space-y-5">
      {heading}
      {state.kind === "idle" ? (
        <div className="space-y-3">
          {message ? (
            <Callout tone="danger" role="alert">
              {message}
            </Callout>
          ) : null}
          <Button className="w-full sm:w-auto" disabled={busy} onClick={() => void start()}>
            {busy ? labels.starting : labels.enrollStart}
          </Button>
          {idleExtra}
        </div>
      ) : (
        <form className="space-y-5" onSubmit={(e) => void confirm(e)} noValidate>
          <ol className="space-y-5">
            <li className="space-y-3">
              <p className="text-sm font-medium text-foreground">{labels.scanStep}</p>
              <div className="flex justify-center sm:justify-start">
                <TotpQrCode uri={state.enrollment.otpauth_uri} label={labels.qrLabel} />
              </div>
              <div className="space-y-1.5">
                <p id="manual-key-label" className="text-xs text-muted-foreground">
                  {labels.manualKeyLabel}
                </p>
                <div className="flex flex-wrap items-center gap-2">
                  <code
                    aria-labelledby="manual-key-label"
                    translate="no"
                    className="min-w-0 flex-1 rounded-md border border-border bg-surface-muted px-3 py-2 font-mono text-sm break-all"
                  >
                    {state.enrollment.manual_key.replace(/(.{4})/g, "$1 ").trim()}
                  </code>
                  <CopyButton text={state.enrollment.manual_key} label={labels.copyKey} copiedLabel={labels.copied} />
                </div>
              </div>
            </li>
            <li className="space-y-3">
              <SecondFactorField id="totp-confirm" label={labels.confirmStep} value={code} onChange={setCode} error={message} totpOnly />
            </li>
          </ol>
          <p className="text-xs text-muted-foreground">{labels.expiresNote(Math.round(state.enrollment.expires_in / 60))}</p>
          <Button type="submit" className="w-full sm:w-auto" disabled={busy}>
            {busy ? labels.confirming : labels.confirm}
          </Button>
        </form>
      )}
    </div>
  );
}

/** One action that needs a fresh code: field + button, error under the field. */
function CodeAction({
  id,
  title,
  body,
  action,
  busyLabel,
  codeLabel,
  danger,
  errorMessage,
  onSubmit,
}: {
  id: string;
  title: string;
  body: string;
  action: string;
  busyLabel: string;
  codeLabel: string;
  danger?: boolean;
  errorMessage(code: AuthErrorCode): string;
  onSubmit(code: string): Promise<void>;
}) {
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AuthErrorCode | null>(null);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (code.replace(/-/g, "").length < 6) {
      setError("invalid_code");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onSubmit(code);
      setCode("");
    } catch (e) {
      setError(codeOf(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-4 border-t border-border pt-5">
      <div>
        <h3 className="text-sm font-semibold text-foreground">{title}</h3>
        <p className="mt-1 text-sm text-muted-foreground">{body}</p>
      </div>
      <form className="space-y-4" onSubmit={(e) => void submit(e)} noValidate>
        <SecondFactorField id={id} label={codeLabel} value={code} onChange={setCode} error={error ? errorMessage(error) : undefined} />
        <Button type="submit" variant="secondary" disabled={busy} className={danger ? "text-danger!" : undefined}>
          {busy ? busyLabel : action}
        </Button>
      </form>
    </div>
  );
}

/**
 * Two-Step Verification of the signed-in user: status, and either the setup
 * (when off) or new Recovery Codes + turn off (both need a fresh code).
 * `required` (admin portal): no setup here, `onDisabled` sends the user to the
 * forced setup instead.
 */
export function TwoStepSettings({
  auth,
  email,
  labels,
  errorMessage,
  required = false,
  onDisabled,
}: {
  auth: Pick<Auth, "getToken" | "store">;
  email: string;
  labels: TwoStepSettingsLabels;
  errorMessage(code: AuthErrorCode): string;
  required?: boolean;
  onDisabled?(): void;
}) {
  const call = useAuthCall(auth);
  const [status, setStatus] = useState<TotpStatus | null>(null);
  const [failed, setFailed] = useState<AuthErrorCode | null>(null);
  const [codes, setCodes] = useState<string[] | null>(null);

  const load = useCallback(async () => {
    setFailed(null);
    try {
      setStatus(await call((c, token) => c.totpStatus(token)));
    } catch (e) {
      setFailed(codeOf(e));
    }
    // `call` only reads `auth`, which is stable for the session.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auth.store]);

  useEffect(() => {
    void load();
  }, [load]);

  if (codes) {
    return (
      <RecoveryCodesPanel
        codes={codes}
        email={email}
        labels={labels}
        doneLabel={labels.done}
        onDone={() => {
          setCodes(null);
          void load();
        }}
      />
    );
  }
  if (failed) {
    return (
      <Callout tone="danger" role="alert" icon={<TriangleAlert className="size-4" />}>
        {errorMessage(failed)}
      </Callout>
    );
  }
  if (!status) return <Spinner label={labels.loading} />;

  const badge = status.enabled ? (
    <Badge tone="success">
      <CircleCheck aria-hidden="true" className="size-3.5" />
      {labels.statusOn}
    </Badge>
  ) : (
    <Badge tone="warning">{labels.statusOff}</Badge>
  );

  if (!status.enabled) {
    if (required) return <div>{badge}</div>;
    return (
      <TotpSetup
        auth={auth}
        call={call}
        email={email}
        labels={labels}
        recoveryLabels={labels}
        doneLabel={labels.continue}
        errorMessage={errorMessage}
        onEnabled={() => void load()}
        heading={<div>{badge}</div>}
      />
    );
  }

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center gap-3">
        {badge}
        <span className="text-sm text-muted-foreground">{labels.recoveryLeft(status.recovery_codes_left)}</span>
      </div>
      {status.recovery_codes_left <= 3 ? (
        <Callout tone="warning" role="status" icon={<TriangleAlert className="size-4" />}>
          {labels.recoveryLow}
        </Callout>
      ) : null}
      <CodeAction
        id="regenerate-code"
        title={labels.regenerateTitle}
        body={labels.regenerateBody}
        action={labels.regenerate}
        busyLabel={labels.regenerating}
        codeLabel={labels.codeLabel}
        errorMessage={errorMessage}
        onSubmit={async (code) => setCodes(await call((c, token) => c.regenerateRecoveryCodes(token, code)))}
      />
      <CodeAction
        id="disable-code"
        title={labels.disableTitle}
        body={labels.disableBody}
        action={labels.disable}
        busyLabel={labels.disabling}
        codeLabel={labels.codeLabel}
        danger
        errorMessage={errorMessage}
        onSubmit={async (code) => {
          await call((c, token) => c.disableTotp(token, code));
          // The token loses the second factor.
          await auth.store?.reload();
          if (onDisabled) onDisabled();
          else await load();
        }}
      />
    </div>
  );
}
