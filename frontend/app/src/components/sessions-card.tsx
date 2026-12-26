"use client";

// Settings: sign out of every device (POST /auth/logout-all revokes all
// refresh sessions of the user). Access tokens elsewhere expire within minutes.
import { Button, Callout, Card } from "@waba/ui";
import { CircleAlert, LogOut } from "lucide-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useRouter } from "@/i18n/navigation";
import { useAuth } from "@/lib/auth/context";

export function SessionsCard() {
  const t = useTranslations("settings");
  const te = useTranslations("errors");
  const auth = useAuth();
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const failedMessage = te("network");

  async function signOutEverywhere() {
    setBusy(true);
    setFailed(false);
    try {
      await auth.signOutEverywhere();
      router.replace("/sign-in");
    } catch {
      setFailed(true);
      setBusy(false);
    }
  }

  return (
    <Card className="mb-6 max-w-2xl p-6">
      <h2 className="text-base font-semibold text-foreground">{t("sessionsTitle")}</h2>
      <p className="mt-1 mb-5 text-sm text-muted-foreground">{t("sessionsDescription")}</p>
      {failed ? (
        <div className="mb-4">
          <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
            {failedMessage}
          </Callout>
        </div>
      ) : null}
      <Button variant="secondary" disabled={busy} onClick={() => void signOutEverywhere()}>
        <LogOut aria-hidden="true" className="size-4 rtl:-scale-x-100" />
        {busy ? t("signingOutEverywhere") : t("signOutEverywhere")}
      </Button>
    </Card>
  );
}
