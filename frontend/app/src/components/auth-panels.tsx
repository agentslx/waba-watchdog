"use client";

// Sign-in and sign-up: email -> emailed 6-digit code (`auth` Lambda). Both pages
// run the same flow; the backend creates the account on the first verified code
// (`new_user` -> onboarding). "Continue with Google" (when configured) leaves for
// Google and comes back here signed in (restored from the refresh cookie, then
// the redirect below) or with `?auth_error=`. Dev auth mode shows the dev-only form instead.
import { type OidcErrorCode, oidcStartUrl, readOidcError, type SessionStore, withoutOidcError } from "@waba/auth";
import { EmailCodeForm, type EmailCodeLabels, GoogleSignInLink, OrDivider } from "@waba/auth/react";
import { Button, Callout, describedBy, Field, Input } from "@waba/ui";
import { CircleAlert, FlaskConical } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type FormEvent, useEffect, useMemo, useRef, useState } from "react";
import { Link, useRouter } from "@/i18n/navigation";
import { API_ERROR_CODES, type ApiErrorCode } from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { config } from "@/lib/config";
import { devIdentity, useDevSignIn } from "@/lib/auth/dev-auth";
import { useOptionalSessionStore } from "@/lib/auth/email-auth";
import { CenteredLayout } from "./centered-layout";
import { FullPageSpinner } from "./workspace-gate";

/**
 * Visitors who arrive already signed in go to the app. A sign-in on this page
 * navigates by itself (to onboarding for a new account).
 */
function useRedirectWhenSignedIn(): boolean {
  const auth = useAuth();
  const router = useRouter();
  const sawSignedOut = useRef(false);
  if (auth.status === "signedOut") sawSignedOut.current = true;
  useEffect(() => {
    if (auth.status === "signedIn" && !sawSignedOut.current) router.replace("/");
  }, [auth.status, router]);
  return auth.status === "loading" || (auth.status === "signedIn" && !sawSignedOut.current);
}

function DevNotice() {
  const t = useTranslations("auth");
  return (
    <Callout tone="warning" title={t("devModeTitle")} icon={<FlaskConical className="size-5" />}>
      {t("devModeBody")}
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

function DevSignInForm({ afterSignIn }: { afterSignIn: "/" | "/onboarding" }) {
  const t = useTranslations("auth");
  const te = useTranslations("errors");
  const signIn = useDevSignIn();
  const router = useRouter();
  const [email, setEmail] = useState("");
  const [admin, setAdmin] = useState(false);
  const [invalid, setInvalid] = useState(false);
  const message = invalid ? te("invalid_email") : undefined;

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!email.includes("@")) {
      setInvalid(true);
      return;
    }
    signIn(devIdentity(email, admin));
    router.replace(afterSignIn);
  }

  return (
    <form onSubmit={submit} noValidate className="space-y-5">
      <Field id="email" label={t("emailLabel")} error={message}>
        <Input
          id="email"
          name="email"
          type="email"
          autoComplete="email"
          required
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          placeholder={t("emailPlaceholder")}
          aria-invalid={invalid ? true : undefined}
          aria-describedby={describedBy("email", undefined, message)}
        />
      </Field>
      <label className="flex min-h-10 cursor-pointer items-center gap-2 text-sm text-foreground">
        <input type="checkbox" className="size-4" checked={admin} onChange={(e) => setAdmin(e.target.checked)} />
        {t("devAdminLabel")}
      </label>
      <Button type="submit" className="w-full">
        {t("devSubmit")}
      </Button>
    </form>
  );
}

function useCodeLabels(): EmailCodeLabels {
  const t = useTranslations("auth");
  return useMemo(
    () => ({
      emailLabel: t("emailLabel"),
      emailPlaceholder: t("emailPlaceholder"),
      sendCode: t("sendCode"),
      sending: t("sending"),
      codeLabel: t("codeLabel"),
      codeSentTo: (email: string) => t("codeSentTo", { email }),
      verify: t("continue"),
      verifying: t("verifying"),
      resend: t("resend"),
      resendIn: (seconds: number) => t("resendIn", { seconds }),
      resent: t("resent"),
      changeEmail: t("changeEmail"),
    }),
    [t],
  );
}

function CodeSignIn({ store }: { store: SessionStore }) {
  const te = useTranslations("errors");
  const locale = useLocale();
  const router = useRouter();
  const labels = useCodeLabels();
  return (
    <EmailCodeForm
      store={store}
      locale={locale}
      labels={labels}
      errorMessage={(code) => te((API_ERROR_CODES as readonly string[]).includes(code) ? (code as ApiErrorCode) : "generic")}
      onSignedIn={(session) => router.replace(session.new_user ? "/onboarding" : "/")}
    />
  );
}

/** The provider sign-in error on the address (read once, then removed from it). */
function useProviderError(): OidcErrorCode | null {
  const [code, setCode] = useState<OidcErrorCode | null>(null);
  useEffect(() => {
    const found = readOidcError(window.location.search);
    if (!found) return;
    setCode(found);
    window.history.replaceState(window.history.state, "", withoutOidcError(window.location.href));
  }, []);
  return code;
}

/** "Continue with Google" back to this page (its URL is known in the browser only). */
function ProviderSignIn() {
  const t = useTranslations("auth");
  const [returnTo, setReturnTo] = useState<string | null>(null);
  useEffect(() => setReturnTo(`${window.location.origin}${window.location.pathname}`), []);
  if (!config.authProviders.includes("google") || !returnTo) return null;
  return (
    <div className="space-y-5">
      <GoogleSignInLink href={oidcStartUrl(config.authApiUrl, "google", returnTo)} label={t("continueWithGoogle")} />
      <OrDivider label={t("orDivider")} />
    </div>
  );
}

function AuthPanel({ kind }: { kind: "signIn" | "signUp" }) {
  const t = useTranslations("auth");
  const te = useTranslations("errors");
  const store = useOptionalSessionStore();
  const providerError = useProviderError();
  const waiting = useRedirectWhenSignedIn();
  if (waiting) return <FullPageSpinner />;

  const signIn = kind === "signIn";
  return (
    <CenteredLayout
      title={signIn ? t("signInTitle") : t("signUpTitle")}
      description={signIn ? t("signInDescription") : t("signUpDescription")}
    >
      {!store ? (
        <div className="space-y-5">
          <DevNotice />
          <DevSignInForm afterSignIn={signIn ? "/" : "/onboarding"} />
        </div>
      ) : (
        <div className="space-y-5">
          {providerError ? (
            <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
              {te(providerError)}
            </Callout>
          ) : null}
          <ProviderSignIn />
          <CodeSignIn store={store} />
        </div>
      )}
      {signIn ? (
        <SwitchLink prompt={t("noAccount")} href="/sign-up" label={t("createAccount")} />
      ) : (
        <SwitchLink prompt={t("haveAccount")} href="/sign-in" label={t("signInLink")} />
      )}
    </CenteredLayout>
  );
}

export function SignInPanel() {
  return <AuthPanel kind="signIn" />;
}

export function SignUpPanel() {
  return <AuthPanel kind="signUp" />;
}
