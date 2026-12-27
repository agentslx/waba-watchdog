import {
  type AuthErrorCode,
  type OidcErrorCode,
  oidcStartUrl,
  readOidcError,
  type SessionStore,
  withoutOidcError,
} from "@saas-template/auth";
import { EmailCodeForm, type EmailCodeLabels, GoogleSignInLink, OrDivider } from "@saas-template/auth/react";
import { Button, Callout, Field, Input } from "@saas-template/ui";
import { CircleAlert, FlaskConical, Info } from "lucide-react";
import { type FormEvent, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { API_ERROR_CODES, type ApiErrorCode } from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { config } from "@/lib/config";
import { useOptionalDevSignIn } from "@/lib/auth/dev-auth";
import { devIdentity } from "@/lib/auth/dev-token";
import { useLocale } from "@/lib/locale";
import { CenteredCard } from "./centered-card";

function DevSignInForm() {
  const { t } = useTranslation();
  const signIn = useOptionalDevSignIn();
  const [email, setEmail] = useState("");
  const [admin, setAdmin] = useState(false);
  if (!signIn) return null;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (email.trim()) signIn(devIdentity(email, admin));
  };
  return (
    <form className="space-y-4" onSubmit={submit}>
      <Callout tone="warning" title={t("auth.devBannerTitle")} icon={<FlaskConical className="size-4" />}>
        {t("auth.devBannerBody")}
      </Callout>
      <Field id="dev-email" label={t("auth.emailLabel")}>
        <Input
          id="dev-email"
          type="email"
          autoComplete="email"
          required
          value={email}
          onChange={(e) => setEmail(e.target.value)}
        />
      </Field>
      <label className="flex cursor-pointer items-center gap-2 text-sm text-foreground">
        <input
          type="checkbox"
          className="size-4 cursor-pointer accent-primary"
          checked={admin}
          onChange={(e) => setAdmin(e.target.checked)}
        />
        {t("auth.adminLabel")}
      </label>
      <Button type="submit" className="w-full">
        {t("auth.submit")}
      </Button>
    </form>
  );
}

function CodeSignIn({ store }: { store: SessionStore }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const labels = useMemo<EmailCodeLabels>(
    () => ({
      emailLabel: t("auth.emailLabel"),
      emailPlaceholder: t("auth.emailPlaceholder"),
      sendCode: t("auth.sendCode"),
      sending: t("auth.sending"),
      codeLabel: t("auth.codeLabel"),
      codeSentTo: (email: string) => t("auth.codeSentTo", { email }),
      verify: t("auth.submit"),
      verifying: t("auth.verifying"),
      resend: t("auth.resend"),
      resendIn: (seconds: number) => t("auth.resendIn", { seconds }),
      resent: t("auth.resent"),
      changeEmail: t("auth.changeEmail"),
    }),
    [t],
  );
  const errorMessage = (code: AuthErrorCode) =>
    t(`errors.${(API_ERROR_CODES as readonly string[]).includes(code) ? (code as ApiErrorCode) : "generic"}`);
  // Signed in -> AdminGate asks the backend for the admin role; nothing to navigate.
  return <EmailCodeForm store={store} locale={locale} labels={labels} errorMessage={errorMessage} onSignedIn={() => {}} />;
}

/** The "Continue with Google" error on the address (read once, then removed from it). */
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

/** "Continue with Google", back to this admin page (signed in, or with `?auth_error=`). */
function ProviderSignIn() {
  const { t } = useTranslation();
  if (!config.authProviders.includes("google")) return null;
  const here = `${window.location.origin}${window.location.pathname}${window.location.search}`;
  return (
    <>
      <GoogleSignInLink href={oidcStartUrl(config.authApiUrl, "google", here)} label={t("auth.continueWithGoogle")} />
      <OrDivider label={t("auth.orDivider")} />
    </>
  );
}

/** Sign-in screen for the build's auth mode. `notice`: why the user is here again. */
export function SignInPanel({ notice }: { notice?: string }) {
  const { t } = useTranslation();
  const { store } = useAuth();
  const providerError = useProviderError();
  return (
    <CenteredCard>
      <div className="space-y-5">
        <div>
          <h1 className="text-lg font-semibold text-foreground">{t("auth.signInTitle")}</h1>
          <p className="mt-1 text-sm text-muted-foreground">{t("auth.signInDescription")}</p>
        </div>
        {notice ? (
          <Callout tone="info" role="status" icon={<Info className="size-4" />}>
            {notice}
          </Callout>
        ) : null}
        {providerError ? (
          <Callout tone="danger" role="alert" icon={<CircleAlert className="size-4" />}>
            {t(`errors.${providerError}`)}
          </Callout>
        ) : null}
        {store ? (
          <>
            <ProviderSignIn />
            <CodeSignIn store={store} />
          </>
        ) : (
          <DevSignInForm />
        )}
      </div>
    </CenteredCard>
  );
}
