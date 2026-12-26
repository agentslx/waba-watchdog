"use client";

import { Button, Callout, describedBy, Field, Input } from "@waba/ui";
import { FlaskConical, MailCheck, Settings2 } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type FormEvent, type ReactNode, useEffect, useState } from "react";
import { Link, useRouter } from "@/i18n/navigation";
import { ApiError, type ApiErrorCode, checkEmail } from "@/lib/api";
import { ClerkSignIn, ClerkSignUp } from "@/lib/auth/clerk-auth";
import { useAuth } from "@/lib/auth/context";
import { devIdentity, useDevSignIn, useOptionalDevSignIn } from "@/lib/auth/dev-auth";
import { config } from "@/lib/config";
import { CenteredLayout } from "./centered-layout";
import { FullPageSpinner } from "./workspace-gate";

/** Signed-in visitors of sign-in / sign-up go to the app. */
function useRedirectWhenSignedIn(): boolean {
  const auth = useAuth();
  const router = useRouter();
  useEffect(() => {
    if (auth.status === "signedIn") router.replace("/");
  }, [auth.status, router]);
  return auth.status !== "signedOut";
}

function DevNotice() {
  const t = useTranslations("auth");
  return (
    <Callout tone="warning" title={t("devModeTitle")} icon={<FlaskConical className="size-5" />}>
      {t("devModeBody")}
    </Callout>
  );
}

function NotConfigured() {
  const t = useTranslations("auth");
  return (
    <Callout tone="info" role="status" icon={<Settings2 className="size-5" />}>
      {t("notConfigured")}
    </Callout>
  );
}

function SwitchLink({ prompt, href, label }: { prompt: string; href: "/sign-in" | "/sign-up"; label: string }) {
  return (
    <p className="mt-6 text-center text-sm text-muted-foreground">
      {prompt}{" "}
      <Link href={href} className="font-medium text-primary hover:underline">
        {label}
      </Link>
    </p>
  );
}

function EmailForm({
  submitLabel,
  busyLabel,
  onSubmit,
  extra,
}: {
  submitLabel: string;
  busyLabel: string;
  onSubmit(email: string): Promise<void>;
  extra?: ReactNode;
}) {
  const t = useTranslations("auth");
  const te = useTranslations("errors");
  const [email, setEmail] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);
  const message = error ? te(error) : undefined;

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!email.includes("@")) {
      setError("invalid_email");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onSubmit(email.trim());
    } catch (e) {
      setError(e instanceof ApiError ? e.code : "generic");
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} noValidate className="space-y-5">
      <Field id="email" label={t("emailLabel")} error={message}>
        <Input
          id="email"
          name="email"
          type="email"
          autoComplete="email"
          inputMode="email"
          required
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          placeholder={t("emailPlaceholder")}
          aria-invalid={error ? true : undefined}
          aria-describedby={describedBy("email", undefined, message)}
        />
      </Field>
      {extra}
      <Button type="submit" disabled={busy} className="w-full">
        {busy ? busyLabel : submitLabel}
      </Button>
    </form>
  );
}

function DevSignInForm({ afterSignIn }: { afterSignIn: "/" | "/onboarding" }) {
  const t = useTranslations("auth");
  const signIn = useDevSignIn();
  const router = useRouter();
  const [admin, setAdmin] = useState(false);
  return (
    <EmailForm
      submitLabel={t("devSubmit")}
      busyLabel={t("checking")}
      onSubmit={async (email) => {
        signIn(devIdentity(email, admin));
        router.replace(afterSignIn);
      }}
      extra={
        <label className="flex min-h-10 cursor-pointer items-center gap-2 text-sm text-foreground">
          <input type="checkbox" className="size-4" checked={admin} onChange={(e) => setAdmin(e.target.checked)} />
          {t("devAdminLabel")}
        </label>
      }
    />
  );
}

export function SignInPanel() {
  const t = useTranslations("auth");
  const locale = useLocale();
  const waiting = useRedirectWhenSignedIn();
  if (waiting && config.authMode !== "unconfigured") return <FullPageSpinner />;

  if (config.authMode === "clerk") {
    return (
      <CenteredLayout>
        <div className="flex justify-center">
          <ClerkSignIn locale={locale} />
        </div>
      </CenteredLayout>
    );
  }
  return (
    <CenteredLayout title={t("signInTitle")} description={t("signInDescription")}>
      {config.authMode === "dev" ? (
        <div className="space-y-5">
          <DevNotice />
          <DevSignInForm afterSignIn="/" />
        </div>
      ) : (
        <NotConfigured />
      )}
      <SwitchLink prompt={t("noAccount")} href="/sign-up" label={t("createAccount")} />
    </CenteredLayout>
  );
}

export function SignUpPanel() {
  const t = useTranslations("auth");
  const locale = useLocale();
  const router = useRouter();
  const waiting = useRedirectWhenSignedIn();
  const devSignIn = useOptionalDevSignIn();
  const [checkedEmail, setCheckedEmail] = useState<string | null>(null);

  if (waiting && config.authMode !== "unconfigured") return <FullPageSpinner />;

  if (config.authMode === "clerk" && checkedEmail) {
    return (
      <CenteredLayout>
        <div className="flex flex-col items-center gap-4">
          <ClerkSignUp locale={locale} email={checkedEmail} />
          <Button variant="ghost" onClick={() => setCheckedEmail(null)}>
            {t("changeEmail")}
          </Button>
        </div>
      </CenteredLayout>
    );
  }

  return (
    <CenteredLayout title={t("signUpTitle")} description={t("signUpDescription")}>
      {config.authMode === "unconfigured" ? (
        <NotConfigured />
      ) : (
        <div className="space-y-5">
          {config.authMode === "dev" ? <DevNotice /> : null}
          <EmailForm
            submitLabel={t("continue")}
            busyLabel={t("checking")}
            onSubmit={async (email) => {
              // Disposable domains are refused before the address reaches Clerk.
              await checkEmail(email);
              if (devSignIn) {
                devSignIn(devIdentity(email, false));
                router.replace("/onboarding");
              } else {
                setCheckedEmail(email);
              }
            }}
          />
          {config.authMode === "clerk" ? <VerificationNote /> : null}
        </div>
      )}
      <SwitchLink prompt={t("haveAccount")} href="/sign-in" label={t("signInLink")} />
    </CenteredLayout>
  );
}

function VerificationNote() {
  const t = useTranslations("auth");
  return (
    <p className="flex items-start gap-2 text-xs text-muted-foreground">
      <MailCheck aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
      {t("verificationNote")}
    </p>
  );
}
