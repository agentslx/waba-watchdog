// Security: two-step verification of the signed-in admin. Status, new
// recovery codes, turn off (both need a fresh code). The admin portal requires
// TOTP, so turning it off sends the admin straight back to enrollment.
import { AuthError, type AuthErrorCode, type TotpStatus } from "@waba/auth";
import { Badge, Button, Callout, Card, PageHeader, Spinner } from "@waba/ui";
import { CircleCheck, FlaskConical, TriangleAlert } from "lucide-react";
import { type FormEvent, useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useRecheckAccess } from "@/components/admin-gate";
import { RecoveryCodesPanel, SecondFactorField, useAuthCall, useMfaErrorMessage } from "@/components/two-factor";
import { useAuth } from "@/lib/auth/context";

const codeOf = (e: unknown): AuthErrorCode => (e instanceof AuthError ? e.code : "generic");

/** One action that needs a fresh code: field + button, error under the field. */
function CodeAction({
  id,
  title,
  body,
  action,
  busyLabel,
  danger,
  onSubmit,
}: {
  id: string;
  title: string;
  body: string;
  action: string;
  busyLabel: string;
  danger?: boolean;
  onSubmit(code: string): Promise<void>;
}) {
  const { t } = useTranslation();
  const errorMessage = useMfaErrorMessage();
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
    <Card className="space-y-4">
      <div>
        <h2 className="text-base font-semibold text-foreground">{title}</h2>
        <p className="mt-1 text-sm text-muted-foreground">{body}</p>
      </div>
      <form className="space-y-4" onSubmit={(e) => void submit(e)} noValidate>
        <SecondFactorField id={id} label={t("security.codeLabel")} value={code} onChange={setCode} error={error ? errorMessage(error) : undefined} />
        <Button type="submit" variant={danger ? "secondary" : "primary"} disabled={busy} className={danger ? "text-danger" : undefined}>
          {busy ? busyLabel : action}
        </Button>
      </form>
    </Card>
  );
}

export function SecurityPage() {
  const { t } = useTranslation();
  const auth = useAuth();
  const call = useAuthCall();
  const recheck = useRecheckAccess();
  const [status, setStatus] = useState<TotpStatus | null>(null);
  const [failed, setFailed] = useState<AuthErrorCode | null>(null);
  const [codes, setCodes] = useState<string[] | null>(null);
  const errorMessage = useMfaErrorMessage();

  const load = useCallback(async () => {
    setFailed(null);
    try {
      setStatus(await call((c, token) => c.totpStatus(token)));
    } catch (e) {
      setFailed(codeOf(e));
    }
    // `call` is stable for the session.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auth.store]);

  useEffect(() => {
    if (auth.store) void load();
  }, [auth.store, load]);

  const header = <PageHeader title={t("security.title")} description={t("security.description")} />;
  if (!auth.store) {
    return (
      <div className="space-y-6">
        {header}
        <Callout tone="info" icon={<FlaskConical className="size-4" />}>
          {t("security.devMode")}
        </Callout>
      </div>
    );
  }
  if (codes) {
    return (
      <div className="space-y-6">
        {header}
        <Card className="max-w-xl">
          <RecoveryCodesPanel
            codes={codes}
            doneLabel={t("security.done")}
            onDone={() => {
              setCodes(null);
              void load();
            }}
          />
        </Card>
      </div>
    );
  }
  return (
    <div className="space-y-6">
      {header}
      {failed ? (
        <Callout tone="danger" role="alert" icon={<TriangleAlert className="size-4" />}>
          {errorMessage(failed)}
        </Callout>
      ) : null}
      {!status && !failed ? <Spinner label={t("common.loading")} /> : null}
      {status ? (
        <div className="max-w-xl space-y-4">
          <Card className="flex flex-wrap items-center gap-3">
            {status.enabled ? (
              <Badge tone="success" className="inline-flex items-center gap-1">
                <CircleCheck aria-hidden="true" className="size-3.5" />
                {t("security.statusOn")}
              </Badge>
            ) : (
              <Badge tone="warning">{t("security.statusOff")}</Badge>
            )}
            {status.enabled ? (
              <span className="text-sm text-muted-foreground">{t("security.recoveryLeft", { count: status.recovery_codes_left })}</span>
            ) : null}
          </Card>
          {status.enabled && status.recovery_codes_left <= 3 ? (
            <Callout tone="warning" role="status" icon={<TriangleAlert className="size-4" />}>
              {t("security.recoveryLow")}
            </Callout>
          ) : null}
          {status.enabled ? (
            <>
              <CodeAction
                id="regenerate-code"
                title={t("security.regenerateTitle")}
                body={t("security.regenerateBody")}
                action={t("security.regenerate")}
                busyLabel={t("security.regenerating")}
                onSubmit={async (code) => setCodes(await call((c, token) => c.regenerateRecoveryCodes(token, code)))}
              />
              <CodeAction
                id="disable-code"
                title={t("security.disableTitle")}
                body={t("security.disableBody")}
                action={t("security.disable")}
                busyLabel={t("security.disabling")}
                danger
                onSubmit={async (code) => {
                  await call((c, token) => c.disableTotp(token, code));
                  // The token loses the second factor; the gate sends us to enrollment.
                  await auth.store?.reload();
                  recheck();
                }}
              />
            </>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
