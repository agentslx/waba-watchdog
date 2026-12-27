// Signed out -> sign-in screen (or sign-in step 2 when a second factor is
// pending). Signed in -> asks the backend (`GET /admin/me`) whether the account
// has the admin role and a two-step verified session; 403 `forbidden` ->
// refusal screen, `mfa_enrollment_required` -> TOTP enrollment first,
// `mfa_required` -> sign in again. The backend is the authority: the UI never
// decides on the role or the second factor from the token itself.
import { Button, Callout, Spinner } from "@waba/ui";
import { ShieldAlert, ShieldCheck, TriangleAlert } from "lucide-react";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, type ApiErrorCode, authorized, getMe, type Me } from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { CenteredCard } from "./centered-card";
import { SignInPanel } from "./sign-in-panel";
import { MfaChallengePanel, TotpEnrollmentPanel } from "./two-factor";

const MeContext = createContext<Me | null>(null);
const RecheckContext = createContext<() => void>(() => {});

/** Asks the backend again (e.g. after turning two-step verification off). */
export const useRecheckAccess = () => useContext(RecheckContext);

/** The signed-in admin (inside `AdminGate`). */
export function useMe(): Me {
  const me = useContext(MeContext);
  if (!me) throw new Error("useMe must be used inside <AdminGate>");
  return me;
}

type State =
  | { kind: "checking" }
  | { kind: "ok"; me: Me }
  | { kind: "forbidden" }
  | { kind: "enroll" }
  | { kind: "mfaRequired" }
  | { kind: "failed"; code: ApiErrorCode };

const STATE_OF_CODE: Partial<Record<ApiErrorCode, State>> = {
  forbidden: { kind: "forbidden" },
  mfa_enrollment_required: { kind: "enroll" },
  mfa_required: { kind: "mfaRequired" },
};

export function AdminGate({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  const auth = useAuth();
  const [state, setState] = useState<State>({ kind: "checking" });

  const check = useCallback(async () => {
    setState({ kind: "checking" });
    try {
      const me = await authorized(auth, getMe);
      setState({ kind: "ok", me });
    } catch (e) {
      const code = e instanceof ApiError ? e.code : "generic";
      setState(STATE_OF_CODE[code] ?? { kind: "failed", code });
    }
  }, [auth]);

  useEffect(() => {
    if (auth.status === "signedIn") void check();
  }, [auth.status, check]);

  if (auth.status === "loading") return <CenteredCard><Spinner label={t("common.loading")} /></CenteredCard>;
  if (auth.status === "signedOut") return auth.mfaPending ? <MfaChallengePanel /> : <SignInPanel />;

  switch (state.kind) {
    case "checking":
      return (
        <CenteredCard>
          <div className="flex items-center gap-3 text-sm text-muted-foreground">
            <Spinner label={t("auth.checking")} />
            <span aria-hidden="true">{t("auth.checking")}</span>
          </div>
        </CenteredCard>
      );
    case "forbidden":
      return (
        <CenteredCard>
          <div className="space-y-4">
            <div className="flex items-center gap-3">
              <ShieldAlert aria-hidden="true" className="size-6 shrink-0 text-danger" />
              <h1 className="text-lg font-semibold text-foreground">{t("auth.forbiddenTitle")}</h1>
            </div>
            <p className="text-sm text-muted-foreground">{t("auth.forbiddenBody", { email: auth.email ?? "" })}</p>
            <Button variant="secondary" onClick={() => void auth.signOut()}>
              {t("auth.signInAsOther")}
            </Button>
          </div>
        </CenteredCard>
      );
    case "enroll":
      return <TotpEnrollmentPanel onEnabled={() => void check()} />;
    case "mfaRequired":
      return (
        <CenteredCard>
          <div className="space-y-4">
            <div className="flex items-center gap-3">
              <ShieldCheck aria-hidden="true" className="size-6 shrink-0 text-primary" />
              <h1 className="text-lg font-semibold text-foreground">{t("mfa.requiredTitle")}</h1>
            </div>
            <p className="text-sm text-muted-foreground">{t("mfa.requiredBody")}</p>
            <Button onClick={() => void auth.signOut()}>{t("mfa.signInAgain")}</Button>
          </div>
        </CenteredCard>
      );
    case "failed":
      if (state.code === "unauthorized") {
        return <SignInPanel notice={t("errors.unauthorized")} />;
      }
      return (
        <CenteredCard>
          <div className="space-y-4">
            <Callout tone="danger" role="alert" title={t("auth.loadFailedTitle")} icon={<TriangleAlert className="size-4" />}>
              {t(`errors.${state.code}`)}
            </Callout>
            <div className="flex gap-2">
              <Button onClick={() => void check()}>{t("common.retry")}</Button>
              <Button variant="ghost" onClick={() => void auth.signOut()}>
                {t("auth.signOut")}
              </Button>
            </div>
          </div>
        </CenteredCard>
      );
    case "ok":
      return (
        <RecheckContext.Provider value={() => void check()}>
          <MeContext.Provider value={state.me}>{children}</MeContext.Provider>
        </RecheckContext.Provider>
      );
  }
}
