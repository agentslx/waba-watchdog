"use client";

import { Button, Callout, describedBy, Field, Input } from "@waba/ui";
import { CircleAlert, CircleCheck, ExternalLink, Info, TriangleAlert } from "lucide-react";
import { useTranslations } from "next-intl";
import { type FormEvent, useState } from "react";
import { ApiError, type ApiErrorCode, authorized, createConnection, type MetaConnection } from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import {
  MESSAGING_SETUPS,
  META_SYSTEM_USERS_URL,
  type MessagingSetup,
  READ_ONLY_SCOPE,
  recommendDataMode,
} from "@/lib/data-mode";
import { TechProviderConnect, useTechProviderAvailable } from "./tech-provider-connect";
import { WabaSummary } from "./waba-summary";

/** Errors shown next to the WABA ID field (and that make it appear). */
const WABA_ID_ERRORS: ApiErrorCode[] = ["waba_id_required", "too_many_wabas"];
const TOKEN_ERRORS: ApiErrorCode[] = ["token_invalid", "token_missing_scope"];

/**
 * Connects a WABA in Polling mode: one question picks the Data Mode, then
 * step-by-step guidance for a read-only system user token and the token field.
 * Meta checks the token before anything is saved; the result lists the
 * discovered WABAs, Phone Numbers and Templates. With the `tech_provider` flag on
 * (and the app's Meta app configured), Meta's one-click signup comes first.
 */
export function ConnectWabaForm({ onConnected }: { onConnected?: (connection: MetaConnection) => void }) {
  const t = useTranslations("connections");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [setup, setSetup] = useState<MessagingSetup | null>(null);
  const [token, setToken] = useState("");
  const [wabaId, setWabaId] = useState("");
  const [askWabaId, setAskWabaId] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);
  const [result, setResult] = useState<{ connection: MetaConnection; readOnly: boolean } | null>(null);
  const techProvider = useTechProviderAvailable();

  const advice = setup ? recommendDataMode(setup) : null;
  const tokenError = error && TOKEN_ERRORS.includes(error) ? te(error) : undefined;
  const wabaIdError = error && askWabaId && (WABA_ID_ERRORS.includes(error) || error === "waba_not_accessible") ? te(error) : undefined;
  const formError = error && !tokenError && !wabaIdError ? te(error) : undefined;

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const body = { system_user_token: token, ...(askWabaId && wabaId.trim() ? { waba_id: wabaId.trim() } : {}) };
      const connected = await authorized(auth, (t) => createConnection(t, body));
      setResult({ connection: connected.connection, readOnly: connected.read_only });
      setToken("");
      onConnected?.(connected.connection);
    } catch (e) {
      const code = e instanceof ApiError ? e.code : "generic";
      if (WABA_ID_ERRORS.includes(code)) setAskWabaId(true);
      setError(code);
    } finally {
      setBusy(false);
    }
  }

  if (result) {
    return (
      <div className="space-y-4">
        <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />} title={t("connectedTitle")}>
          {t("connectedBody", { count: result.connection.wabas.length })}
        </Callout>
        {result.readOnly ? null : (
          <Callout tone="warning" icon={<TriangleAlert className="size-5" />} title={t("notReadOnlyTitle")}>
            {t("notReadOnlyBody", { scope: READ_ONLY_SCOPE })}
          </Callout>
        )}
        <ul className="space-y-3">
          {result.connection.wabas.map((w) => (
            <WabaSummary key={w.id} waba={w} />
          ))}
        </ul>
      </div>
    );
  }

  const hints = { token: t("tokenHint"), wabaId: t("wabaIdHint") };

  return (
    <div className="space-y-6">
      {techProvider ? (
        <>
          <TechProviderConnect
            onConnected={(connection) => {
              setResult({ connection, readOnly: true });
              onConnected?.(connection);
            }}
          />
          <p className="text-sm font-medium text-muted-foreground">{t("orToken")}</p>
        </>
      ) : null}
      <fieldset className="space-y-2">
        <legend className="text-sm font-medium text-foreground">{t("setupQuestion")}</legend>
        <p className="text-xs text-muted-foreground">{t("setupHint")}</p>
        {MESSAGING_SETUPS.map((option) => (
          <label key={option} className="flex cursor-pointer items-start gap-2 text-sm text-foreground">
            <input
              type="radio"
              name="messaging-setup"
              value={option}
              checked={setup === option}
              onChange={() => setSetup(option)}
              className="mt-1"
            />
            <span>{t(`setup.${option}`)}</span>
          </label>
        ))}
      </fieldset>

      {advice ? (
        <>
          <Callout tone="info" icon={<Info className="size-5" />} title={t("adviceTitle")}>
            <p>{t("adviceBody")}</p>
            {advice.webhookLater ? <p className="mt-1">{t("adviceWebhookLater")}</p> : null}
          </Callout>

          <section aria-labelledby="token-guide-title" className="space-y-3">
            <h3 id="token-guide-title" className="text-sm font-semibold text-foreground">
              {t("guideTitle")}
            </h3>
            <p className="text-sm text-muted-foreground">{t("guideIntro")}</p>
            <ol className="list-decimal space-y-1.5 ps-5 text-sm text-foreground">
              <li>{t("guideStep1")}</li>
              <li>{t("guideStep2")}</li>
              <li>{t("guideStep3")}</li>
              <li>
                {t("guideStep4", { scope: READ_ONLY_SCOPE })}
              </li>
              <li>{t("guideStep5")}</li>
            </ol>
            <a
              href={META_SYSTEM_USERS_URL}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1 text-sm font-medium text-primary underline-offset-2 hover:underline"
            >
              {t("guideLink")}
              <ExternalLink aria-hidden="true" className="size-4 rtl:-scale-x-100" />
            </a>
            <p className="text-xs text-muted-foreground">{t("guideReadOnly")}</p>
          </section>

          <form onSubmit={submit} noValidate className="space-y-4">
            {formError ? (
              <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
                {formError}
              </Callout>
            ) : null}
            <Field id="system-user-token" label={t("tokenLabel")} hint={hints.token} error={tokenError}>
              <Input
                id="system-user-token"
                name="system-user-token"
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={token}
                onChange={(e) => setToken(e.target.value)}
                aria-invalid={tokenError ? true : undefined}
                aria-describedby={describedBy("system-user-token", hints.token, tokenError)}
              />
            </Field>
            {askWabaId ? (
              <Field id="waba-id" label={t("wabaIdLabel")} hint={hints.wabaId} error={wabaIdError}>
                <Input
                  id="waba-id"
                  name="waba-id"
                  inputMode="numeric"
                  autoComplete="off"
                  value={wabaId}
                  onChange={(e) => setWabaId(e.target.value)}
                  aria-invalid={wabaIdError ? true : undefined}
                  aria-describedby={describedBy("waba-id", hints.wabaId, wabaIdError)}
                />
              </Field>
            ) : null}
            <div className="flex justify-end">
              <Button type="submit" disabled={busy || !token.trim()} className="w-full sm:w-auto">
                {busy ? t("connecting") : t("connect")}
              </Button>
            </div>
          </form>
        </>
      ) : null}
    </div>
  );
}
