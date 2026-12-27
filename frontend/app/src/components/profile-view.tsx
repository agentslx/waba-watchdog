"use client";

// Profile page: who is signed in, UI language, sign-in methods (Login
// Identities), Two-Step Verification, sign out (here or on every device), and
// in development builds the RTL preview.
import { GoogleMark } from "@saas-template/auth/react";
import { TwoStepSettings } from "@saas-template/auth/two-step";
import { AvatarInitial, Button, Callout, SettingsSection } from "@saas-template/ui";
import { CircleAlert, FlaskConical, LogOut, Mail } from "lucide-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useRouter } from "@/i18n/navigation";
import { useAuth } from "@/lib/auth/context";
import { config } from "@/lib/config";
import { useProfile } from "@/lib/profile";
import { LanguageSwitcher } from "./language-switcher";
import { RtlToggle } from "./rtl-toggle";
import { useTwoStepErrorMessage, useTwoStepSettingsLabels } from "./two-step";

function SignInMethods({ email }: { email: string }) {
  const t = useTranslations("profile");
  const google = config.authMode === "email" && config.authProviders.includes("google");
  return (
    <ul className="divide-y divide-border">
      <li className="flex items-start gap-3 py-3 first:pt-0">
        <Mail aria-hidden="true" className="mt-0.5 size-5 shrink-0 text-muted-foreground" />
        <div className="min-w-0">
          <p className="text-sm font-medium text-foreground">{t("emailMethod")}</p>
          <p className="text-sm text-muted-foreground">{t("emailMethodBody", { email })}</p>
        </div>
      </li>
      {google ? (
        <li className="flex items-start gap-3 py-3 last:pb-0">
          <GoogleMark />
          <div className="min-w-0">
            <p className="text-sm font-medium text-foreground">{t("googleMethod")}</p>
            <p className="text-sm text-muted-foreground">{t("googleMethodBody", { email })}</p>
          </div>
        </li>
      ) : null}
    </ul>
  );
}

function Sessions() {
  const t = useTranslations("profile");
  const te = useTranslations("errors");
  const auth = useAuth();
  const router = useRouter();
  const [busy, setBusy] = useState<"one" | "all" | null>(null);
  const [failed, setFailed] = useState(false);
  const failedMessage = te("network");

  async function run(kind: "one" | "all") {
    setBusy(kind);
    setFailed(false);
    try {
      await (kind === "one" ? auth.signOut() : auth.signOutEverywhere());
      router.replace("/sign-in");
    } catch {
      setFailed(true);
      setBusy(null);
    }
  }

  return (
    <div className="space-y-4">
      {failed ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
          {failedMessage}
        </Callout>
      ) : null}
      <div className="flex flex-wrap gap-3">
        <Button variant="secondary" disabled={busy !== null} onClick={() => void run("one")}>
          <LogOut aria-hidden="true" className="size-4 rtl:-scale-x-100" />
          {t("signOut")}
        </Button>
        <Button variant="ghost" disabled={busy !== null} className="text-danger!" onClick={() => void run("all")}>
          {busy === "all" ? t("signingOutEverywhere") : t("signOutEverywhere")}
        </Button>
      </div>
    </div>
  );
}

function TwoStep({ email }: { email: string }) {
  const tt = useTranslations("twoStep");
  const auth = useAuth();
  const labels = useTwoStepSettingsLabels();
  const errorMessage = useTwoStepErrorMessage();
  const devMode = tt("devMode");
  if (!auth.store) {
    return (
      <Callout tone="info" icon={<FlaskConical className="size-4" />}>
        {devMode}
      </Callout>
    );
  }
  return <TwoStepSettings auth={auth} email={email} labels={labels} errorMessage={errorMessage} />;
}

export function ProfileView() {
  const t = useTranslations("profile");
  const td = useTranslations("devTools");
  const { profile } = useProfile();
  const email = profile.user.email;
  const devTools = { title: td("title"), description: td("description") };

  return (
    <div className="max-w-2xl space-y-6">
      <section aria-label={t("signedInAs")} className="flex items-center gap-4">
        <AvatarInitial text={email} size="lg" />
        <div className="min-w-0">
          <p className="text-sm text-muted-foreground">{t("signedInAs")}</p>
          <p className="truncate text-base font-semibold text-foreground" title={email}>
            <bdi>{email}</bdi>
          </p>
        </div>
      </section>

      <SettingsSection id="language" title={t("languageTitle")} description={t("languageDescription")}>
        <LanguageSwitcher variant="field" />
      </SettingsSection>

      <SettingsSection id="sign-in" title={t("signInTitle")} description={t("signInDescription")}>
        <SignInMethods email={email} />
      </SettingsSection>

      <SettingsSection id="two-step" title={t("twoStepTitle")} description={t("twoStepDescription")}>
        <TwoStep email={email} />
      </SettingsSection>

      <SettingsSection id="sessions" title={t("sessionsTitle")} description={t("sessionsDescription")}>
        <Sessions />
      </SettingsSection>

      {process.env.NODE_ENV === "development" ? (
        <SettingsSection id="dev-tools" title={devTools.title} description={devTools.description}>
          <RtlToggle />
        </SettingsSection>
      ) : null}
    </div>
  );
}
