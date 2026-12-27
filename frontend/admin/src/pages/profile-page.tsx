// Profile of the signed-in operator: email, portal language, Two-Step
// Verification (new Recovery Codes, turn off) and sign out. The portal requires
// TOTP, so turning it off sends the operator straight back to the forced setup.
import { TwoStepSettings } from "@saas-template/auth/two-step";
import { AvatarInitial, Button, Callout, PageHeader, SettingsSection } from "@saas-template/ui";
import { FlaskConical, LogOut } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useMe, useRecheckAccess } from "@/components/admin-gate";
import { LanguageSwitcher } from "@/components/language-switcher";
import { useMfaErrorMessage, useTwoStepLabels } from "@/components/two-factor";
import { useAuth } from "@/lib/auth/context";

export function ProfilePage() {
  const { t } = useTranslation();
  const auth = useAuth();
  const me = useMe();
  const recheck = useRecheckAccess();
  const labels = useTwoStepLabels();
  const errorMessage = useMfaErrorMessage();

  return (
    <div className="space-y-6">
      <PageHeader title={t("profile.title")} description={t("profile.description")} />
      <div className="max-w-2xl space-y-6">
        <section aria-label={t("profile.signedInAs")} className="flex items-center gap-4">
          <AvatarInitial text={me.email} size="lg" />
          <div className="min-w-0">
            <p className="text-sm text-muted-foreground">{t("profile.signedInAs")}</p>
            <p className="truncate text-base font-semibold text-foreground" title={me.email}>
              <bdi>{me.email}</bdi>
            </p>
          </div>
        </section>

        <SettingsSection id="language" title={t("profile.languageTitle")} description={t("profile.languageDescription")}>
          <LanguageSwitcher variant="field" />
        </SettingsSection>

        <SettingsSection id="two-step" title={t("profile.twoStepTitle")} description={t("profile.twoStepDescription")}>
          {auth.store ? (
            <TwoStepSettings auth={auth} email={me.email} labels={labels} errorMessage={errorMessage} required onDisabled={recheck} />
          ) : (
            <Callout tone="info" icon={<FlaskConical className="size-4" />}>
              {t("security.devMode")}
            </Callout>
          )}
        </SettingsSection>

        <SettingsSection id="session" title={t("profile.sessionTitle")} description={t("profile.sessionDescription")}>
          <Button variant="secondary" onClick={() => void auth.signOut()}>
            <LogOut aria-hidden="true" className="size-4 shrink-0 rtl:-scale-x-100" />
            {t("auth.signOut")}
          </Button>
        </SettingsSection>
      </div>
    </div>
  );
}
