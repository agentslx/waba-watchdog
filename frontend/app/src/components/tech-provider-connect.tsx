"use client";

import { Button, Callout } from "@waba/ui";
import { CircleAlert, Info, TriangleAlert, Zap } from "lucide-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  ApiError,
  type ApiErrorCode,
  authorized,
  connectTechProvider,
  type MetaConnection,
  retryTechProviderSubscription,
} from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { config } from "@/lib/config";
import { runEmbeddedSignup } from "@/lib/embedded-signup";
import { useFeature } from "@/lib/features";

/** Tech Provider is optional: shown only when the flag is known on and the app has a Meta app configured. */
export function useTechProviderAvailable(): boolean {
  return useFeature("tech_provider") === true && config.metaSignup !== undefined;
}

/**
 * Tech Provider connection card part: WABAs the product's Meta app is not subscribed
 * to (no webhooks yet), with guidance and a retry.
 */
export function TechProviderSubscriptions({
  connection,
  onChanged,
}: {
  connection: MetaConnection;
  onChanged: (next: MetaConnection) => void;
}) {
  const t = useTranslations("techProvider");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);
  const missing = connection.wabas.filter((w) => w.health?.subscription && w.health.subscription.status !== "subscribed");
  if (!missing.length) return null;

  async function retry() {
    setBusy(true);
    setError(null);
    try {
      onChanged(await authorized(auth, (tk) => retryTechProviderSubscription(tk, connection.id)));
    } catch (e) {
      setError(e instanceof ApiError ? e.code : "generic");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-3">
      {missing.map((w) => (
        <Callout
          key={w.id}
          tone="warning"
          icon={<TriangleAlert className="size-5" />}
          title={t("notSubscribedTitle", { waba: w.name ?? w.id })}
        >
          {t("notSubscribedBody")}
        </Callout>
      ))}
      {error ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
          {te(error)}
        </Callout>
      ) : null}
      <div className="flex justify-end">
        <Button variant="secondary" onClick={retry} disabled={busy}>
          {busy ? t("retrying") : t("retry")}
        </Button>
      </div>
    </div>
  );
}

type Problem ={ kind: "cancelled" } | { kind: "signup_failed" } | { kind: "api"; code: ApiErrorCode };

/**
 * One-click connect (Tech Provider Data Mode): Meta's Embedded Signup popup, then our
 * backend exchanges the code for a business token and starts monitoring the shared WABA.
 */
export function TechProviderConnect({ onConnected }: { onConnected: (connection: MetaConnection) => void }) {
  const t = useTranslations("techProvider");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [step, setStep] = useState<"idle" | "meta" | "connecting">("idle");
  const [problem, setProblem] = useState<Problem | null>(null);

  async function start() {
    setProblem(null);
    setStep("meta");
    try {
      const outcome = await runEmbeddedSignup();
      if (outcome.status !== "finished") {
        setProblem({ kind: outcome.status === "cancelled" ? "cancelled" : "signup_failed" });
        return;
      }
      setStep("connecting");
      const connection = await authorized(auth, (tk) =>
        connectTechProvider(tk, {
          code: outcome.code,
          waba_id: outcome.wabaId,
          ...(outcome.phoneNumberId ? { phone_number_id: outcome.phoneNumberId } : {}),
        }),
      );
      onConnected(connection);
    } catch (e) {
      setProblem(e instanceof ApiError ? { kind: "api", code: e.code } : { kind: "signup_failed" });
    } finally {
      setStep("idle");
    }
  }

  return (
    <section aria-labelledby="tech-provider-title" className="space-y-3 rounded-md border border-border p-4">
      <h3 id="tech-provider-title" className="flex items-center gap-2 text-sm font-semibold text-foreground">
        <Zap aria-hidden="true" className="size-4 text-primary" />
        {t("title")}
      </h3>
      <p className="text-sm text-muted-foreground">{t("body")}</p>
      <ul className="list-disc space-y-1 ps-5 text-sm text-foreground">
        <li>{t("point1")}</li>
        <li>{t("point2")}</li>
        <li>{t("point3")}</li>
      </ul>
      {problem?.kind === "cancelled" ? (
        <Callout tone="info" role="status" icon={<Info className="size-5" />}>
          {t("cancelled")}
        </Callout>
      ) : problem ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
          {problem.kind === "api" ? te(problem.code) : t("signupFailed")}
        </Callout>
      ) : null}
      <div className="flex justify-end">
        <Button onClick={start} disabled={step !== "idle"} className="w-full sm:w-auto">
          {step === "meta" ? t("waiting") : step === "connecting" ? t("connecting") : t("start")}
        </Button>
      </div>
    </section>
  );
}
