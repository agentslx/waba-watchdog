"use client";

// Gate for every signed-in page: signed out -> sign-in; first call provisions
// the Workspace (GET /workspace); onboarding pending -> onboarding; saved UI
// language differs from the URL -> switch locale. Blocking API errors
// (disposable email, unverified email) get a translated screen.
import type { AppLocale } from "@waba/i18n";
import { Button, Callout, Spinner } from "@waba/ui";
import { CircleAlert } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { AccountProvider } from "@/lib/account";
import { analytics, trackSignUpCompleted } from "@/lib/analytics";
import { type Account, ApiError, type ApiErrorCode, getAccount } from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { usePathname, useRouter } from "@/i18n/navigation";
import { CenteredLayout } from "./centered-layout";

const BLOCKING: ApiErrorCode[] = ["disposable_email", "email_not_verified", "forbidden"];

export function FullPageSpinner() {
  const t = useTranslations("auth");
  return (
    <div className="flex min-h-dvh items-center justify-center">
      <Spinner label={t("loading")} />
    </div>
  );
}

export function WorkspaceGate({ mode, children }: { mode: "app" | "onboarding"; children: ReactNode }) {
  const auth = useAuth();
  const t = useTranslations();
  const locale = useLocale();
  const router = useRouter();
  const pathname = usePathname();
  const [account, setAccount] = useState<Account | null>(null);
  const [error, setError] = useState<ApiErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    if (auth.status === "signedOut") router.replace("/sign-in");
  }, [auth.status, router]);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    let cancelled = false;
    (async () => {
      try {
        const token = await auth.getToken();
        if (!token) throw new ApiError(401, "unauthorized");
        const next = await getAccount(token);
        if (!cancelled) setAccount(next);
      } catch (e) {
        if (cancelled) return;
        const code = e instanceof ApiError ? e.code : "generic";
        if (code === "unauthorized") {
          await auth.signOut();
          router.replace("/sign-in");
        } else {
          setError(code);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
    // `auth` changes identity on every token refresh; re-fetch only on status/attempt.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auth.status, attempt]);

  const language = account?.user.language;
  const onboarded = account?.workspace.onboarding_completed;
  const redirect: { path: string; locale?: AppLocale } | null = !account
    ? null
    : language && language !== locale
      ? { path: pathname, locale: language }
      : mode === "app" && !onboarded
        ? { path: "/onboarding" }
        : mode === "onboarding" && onboarded
          ? { path: "/" }
          : null;

  // Analytics: opaque user id only; a not-yet-onboarded Workspace on the onboarding
  // screen is a completed sign-up.
  const userId = account?.user.id;
  useEffect(() => {
    if (!userId) return;
    analytics().identify(userId);
    if (mode === "onboarding" && onboarded === false) trackSignUpCompleted(userId, locale);
  }, [userId]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (redirect) router.replace(redirect.path, redirect.locale ? { locale: redirect.locale } : undefined);
  }, [redirect?.path, redirect?.locale]); // eslint-disable-line react-hooks/exhaustive-deps

  const signOut = useCallback(async () => {
    await auth.signOut();
    router.replace("/sign-in");
  }, [auth, router]);

  if (error) {
    const blocking = BLOCKING.includes(error);
    return (
      <CenteredLayout title={blocking ? t("errors.blockedTitle") : t("errors.loadFailedTitle")}>
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
          {t(`errors.${error}`)}
        </Callout>
        <div className="mt-6 flex flex-wrap gap-3">
          {blocking ? null : (
            <Button
              onClick={() => {
                setError(null);
                setAttempt((n) => n + 1);
              }}
            >
              {t("errors.retry")}
            </Button>
          )}
          <Button variant="secondary" onClick={signOut}>
            {t("auth.signOut")}
          </Button>
        </div>
      </CenteredLayout>
    );
  }

  if (!account || redirect) return <FullPageSpinner />;
  return <AccountProvider initial={account}>{children}</AccountProvider>;
}
