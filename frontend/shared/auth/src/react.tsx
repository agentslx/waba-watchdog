// React side of the email-code login: `useSessionState` (subscribes to a
// SessionStore) and `EmailCodeForm` (email -> 6-digit code). No UI text inside:
// callers pass translated labels and an error translator.
import { Button, Field, Input, describedBy } from "@waba/ui";
import { type FormEvent, type ReactNode, useEffect, useState, useSyncExternalStore } from "react";
import { AuthError, type AuthErrorCode, type Session } from "./client.ts";
import type { SessionState, SessionStore } from "./session.ts";

export function useSessionState(store: SessionStore): SessionState {
  return useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
}

/** Seconds before "Resend code" is enabled again after a code was sent. */
export const RESEND_COOLDOWN_SECONDS = 30;

export const CODE_LENGTH = 6;

export interface EmailCodeLabels {
  emailLabel: string;
  emailPlaceholder: string;
  sendCode: string;
  sending: string;
  codeLabel: string;
  /** Hint under the code field, e.g. "We sent a 6-digit code to {email}". */
  codeSentTo(email: string): string;
  verify: string;
  verifying: string;
  resend: string;
  resendIn(seconds: number): string;
  /** Status after a resend. */
  resent: string;
  changeEmail: string;
}

type Step = { kind: "email" } | { kind: "code"; email: string };

const toCode = (e: unknown): AuthErrorCode => (e instanceof AuthError ? e.code : "generic");

/** Errors after which the current code is useless: the user must request a new one. */
const NEEDS_NEW_CODE: AuthErrorCode[] = ["code_expired", "too_many_attempts"];

export function EmailCodeForm({
  store,
  locale,
  labels,
  errorMessage,
  onSignedIn,
  emailExtra,
}: {
  store: SessionStore;
  /** Language of the emailed code (backend renders it in this locale). */
  locale: string;
  labels: EmailCodeLabels;
  errorMessage(code: AuthErrorCode): string;
  onSignedIn(session: Session): void;
  /** Rendered under the email field (e.g. a note). */
  emailExtra?: ReactNode;
}) {
  const [step, setStep] = useState<Step>({ kind: "email" });
  const [email, setEmail] = useState("");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AuthErrorCode | null>(null);
  const [cooldown, setCooldown] = useState(0);
  const [resent, setResent] = useState(false);

  // Focus the code field when it appears and after a failed attempt.
  const codeStep = step.kind === "code";
  useEffect(() => {
    if (codeStep && !busy) document.getElementById("code")?.focus();
  }, [codeStep, busy]);

  useEffect(() => {
    if (cooldown <= 0) return;
    const timer = window.setTimeout(() => setCooldown((s) => s - 1), 1000);
    return () => window.clearTimeout(timer);
  }, [cooldown]);

  async function send(address: string, again: boolean) {
    setBusy(true);
    setError(null);
    setResent(false);
    try {
      await store.requestCode(address, locale);
      setStep({ kind: "code", email: address });
      setCode("");
      setCooldown(RESEND_COOLDOWN_SECONDS);
      setResent(again);
    } catch (e) {
      setError(toCode(e));
      if (e instanceof AuthError && e.retryAfter) setCooldown(e.retryAfter);
    } finally {
      setBusy(false);
    }
  }

  async function submitEmail(event: FormEvent) {
    event.preventDefault();
    const address = email.trim();
    if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(address)) {
      setError("invalid_email");
      return;
    }
    await send(address, false);
  }

  async function verify(value: string) {
    if (step.kind !== "code" || busy) return;
    if (value.length !== CODE_LENGTH) {
      setError("invalid_code");
      return;
    }
    setBusy(true);
    setError(null);
    setResent(false);
    try {
      const session = await store.verifyCode(step.email, value);
      onSignedIn(session);
    } catch (e) {
      const failure = toCode(e);
      setError(failure);
      setCode("");
      if (NEEDS_NEW_CODE.includes(failure)) setCooldown(0);
      setBusy(false);
    }
  }

  if (step.kind === "email") {
    const message = error ? errorMessage(error) : undefined;
    return (
      <form onSubmit={submitEmail} noValidate className="space-y-5">
        <Field id="email" label={labels.emailLabel} error={message}>
          <Input
            id="email"
            name="email"
            type="email"
            autoComplete="email"
            inputMode="email"
            required
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            placeholder={labels.emailPlaceholder}
            aria-invalid={error ? true : undefined}
            aria-describedby={describedBy("email", undefined, message)}
          />
        </Field>
        {emailExtra}
        <Button type="submit" disabled={busy} className="w-full">
          {busy ? labels.sending : labels.sendCode}
        </Button>
      </form>
    );
  }

  const message = error ? errorMessage(error) : undefined;
  const hint = labels.codeSentTo(step.email);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void verify(code);
      }}
      noValidate
      className="space-y-5"
    >
      <Field id="code" label={labels.codeLabel} hint={hint} error={message}>
        <Input
          id="code"
          name="code"
          type="text"
          inputMode="numeric"
          autoComplete="one-time-code"
          pattern="[0-9]*"
          maxLength={CODE_LENGTH}
          required
          value={code}
          onChange={(e) => {
            const digits = e.target.value.replace(/\D/g, "").slice(0, CODE_LENGTH);
            setCode(digits);
            if (digits.length === CODE_LENGTH) void verify(digits);
          }}
          className="text-center font-mono text-lg tracking-[0.5em]"
          aria-invalid={error ? true : undefined}
          aria-describedby={describedBy("code", hint, message)}
        />
      </Field>
      {resent ? (
        <p role="status" className="text-sm text-muted-foreground">
          {labels.resent}
        </p>
      ) : null}
      <Button type="submit" disabled={busy} className="w-full">
        {busy ? labels.verifying : labels.verify}
      </Button>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Button
          variant="ghost"
          disabled={busy}
          onClick={() => {
            setStep({ kind: "email" });
            setError(null);
            setResent(false);
          }}
        >
          {labels.changeEmail}
        </Button>
        <Button variant="ghost" disabled={busy || cooldown > 0} onClick={() => void send(step.email, true)}>
          {cooldown > 0 ? labels.resendIn(cooldown) : labels.resend}
        </Button>
      </div>
    </form>
  );
}
