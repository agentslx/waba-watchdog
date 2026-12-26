import { Button, Callout, Field, Input } from "@waba/ui";
import { FlaskConical, Info } from "lucide-react";
import { type FormEvent, lazy, Suspense, useState } from "react";
import { useTranslation } from "react-i18next";
import { useOptionalDevSignIn } from "@/lib/auth/dev-auth";
import { devIdentity } from "@/lib/auth/dev-token";
import { config } from "@/lib/config";
import { CenteredCard } from "./centered-card";

const ClerkSignIn = lazy(() => import("@/lib/auth/clerk-auth").then((m) => ({ default: m.ClerkSignIn })));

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

/** Sign-in screen for the build's auth mode. `notice`: why the user is here again. */
export function SignInPanel({ notice }: { notice?: string }) {
  const { t } = useTranslation();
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
        {config.authMode === "clerk" ? (
          <Suspense fallback={null}>
            <ClerkSignIn />
          </Suspense>
        ) : null}
        {config.authMode === "dev" ? <DevSignInForm /> : null}
        {config.authMode === "unconfigured" ? (
          <Callout tone="warning" title={t("auth.notConfiguredTitle")} icon={<Info className="size-4" />}>
            {t("auth.notConfiguredBody")}
          </Callout>
        ) : null}
      </div>
    </CenteredCard>
  );
}
