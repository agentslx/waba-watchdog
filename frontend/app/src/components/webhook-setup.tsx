"use client";

import { CopyButton } from "@waba/auth/two-step";
import { Button, Callout, describedBy, Field, Input } from "@waba/ui";
import { CircleAlert, CircleCheck, ExternalLink, Info, TriangleAlert } from "lucide-react";
import { useTranslations } from "next-intl";
import { type FormEvent, useState } from "react";
import {
  ApiError,
  type ApiErrorCode,
  authorized,
  disableWebhook,
  enableWebhook,
  type MetaConnection,
  newWebhookVerifyToken,
  retryWebhookSubscription,
  WEBHOOK_SUBSCRIPTION_STATUSES,
  type WebhookSubscriptionStatus,
  webhookUrl,
} from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { META_APP_DASHBOARD_URL, WEBHOOK_FIELDS } from "@/lib/data-mode";

const codeOf = (e: unknown): ApiErrorCode => (e instanceof ApiError ? e.code : "generic");
const knownStatus = (s: string): WebhookSubscriptionStatus | undefined => WEBHOOK_SUBSCRIPTION_STATUSES.find((k) => k === s);

/**
 * Switches a Polling connection to Webhook mode: guidance to find the App ID
 * and App Secret of the user's own Meta app, both fields, then the backend checks
 * the secret with Meta, subscribes the app and returns the verify token (once).
 */
export function WebhookSetupForm({
  connection,
  onEnabled,
  onCancel,
}: {
  connection: MetaConnection;
  onEnabled: (connection: MetaConnection, verifyToken: string) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("webhook");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [appId, setAppId] = useState(connection.webhook?.app_id ?? "");
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);
  const appIdField = `webhook-app-id-${connection.id}`;
  const secretField = `webhook-app-secret-${connection.id}`;
  const appIdError = error === "app_id_invalid" ? te(error) : undefined;
  const secretError = error === "app_secret_invalid" ? te(error) : undefined;
  const formError = error && !appIdError && !secretError ? te(error) : undefined;

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const body = { app_id: appId.trim(), app_secret: secret };
      const enabled = await authorized(auth, (tk) => enableWebhook(tk, connection.id, body));
      setSecret("");
      onEnabled(enabled.connection, enabled.verify_token);
    } catch (e) {
      setError(codeOf(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} noValidate className="space-y-4 rounded-md border border-border p-4">
      <div>
        <p className="font-medium text-foreground">{t("introTitle")}</p>
        <p className="mt-1 text-sm text-muted-foreground">{t("intro")}</p>
      </div>
      <div>
        <p className="text-sm font-medium text-foreground">{t("appStepsTitle")}</p>
        <ol className="mt-2 list-decimal space-y-1 ps-5 text-sm text-foreground">
          <li>{t("appStep1")}</li>
          <li>{t("appStep2")}</li>
          <li>{t("appStep3")}</li>
        </ol>
        <a
          href={META_APP_DASHBOARD_URL}
          target="_blank"
          rel="noopener noreferrer"
          className="mt-2 inline-flex items-center gap-1 text-sm font-medium text-primary underline-offset-4 hover:underline"
        >
          {t("dashboardLink")}
          <ExternalLink aria-hidden="true" className="size-4 rtl:-scale-x-100" />
        </a>
      </div>
      <Field id={appIdField} label={t("appIdLabel")} hint={t("appIdHint")} error={appIdError}>
        <Input
          id={appIdField}
          inputMode="numeric"
          autoComplete="off"
          spellCheck={false}
          value={appId}
          onChange={(e) => setAppId(e.target.value)}
          aria-invalid={appIdError ? true : undefined}
          aria-describedby={describedBy(appIdField, t("appIdHint"), appIdError)}
        />
      </Field>
      <Field id={secretField} label={t("appSecretLabel")} hint={t("appSecretHint")} error={secretError}>
        <Input
          id={secretField}
          type="password"
          autoComplete="off"
          spellCheck={false}
          value={secret}
          onChange={(e) => setSecret(e.target.value)}
          aria-invalid={secretError ? true : undefined}
          aria-describedby={describedBy(secretField, t("appSecretHint"), secretError)}
        />
      </Field>
      {formError ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
          {formError}
        </Callout>
      ) : null}
      <div className="flex flex-wrap justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          {t("cancel")}
        </Button>
        <Button type="submit" disabled={busy || !appId.trim() || !secret.trim()}>
          {busy ? t("saving") : t("save")}
        </Button>
      </div>
    </form>
  );
}

/** A read-only value with a copy button (callback URL, verify token). */
function CopyField({ id, label, value }: { id: string; label: string; value: string }) {
  const t = useTranslations("webhook");
  return (
    <div className="space-y-1">
      <label htmlFor={id} className="text-sm font-medium text-foreground">
        {label}
      </label>
      <div className="flex flex-wrap items-center gap-2">
        <Input id={id} readOnly value={value} className="min-w-0 flex-1 font-mono text-xs" onFocus={(e) => e.target.select()} />
        <CopyButton text={value} label={t("copy")} copiedLabel={t("copied")} />
      </div>
    </div>
  );
}

/**
 * Webhook mode of a connection: callback URL and verify token (only right after
 * setup or a new token) with copy buttons, the Meta App Dashboard guide with the
 * fields to subscribe, the subscription result per WABA, and switch back to Polling.
 */
export function WebhookDetails({
  connection,
  verifyToken,
  onChanged,
}: {
  connection: MetaConnection;
  /** Shown only once, right after it was created. */
  verifyToken: string | null;
  onChanged: (connection: MetaConnection, verifyToken?: string) => void;
}) {
  const t = useTranslations("webhook");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [busy, setBusy] = useState<null | "token" | "subscribe" | "off">(null);
  const [confirmOff, setConfirmOff] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);
  const webhook = connection.webhook;
  if (!webhook) return null;

  async function run(kind: "token" | "subscribe" | "off") {
    setBusy(kind);
    setError(null);
    try {
      if (kind === "token") {
        const next = await authorized(auth, (tk) => newWebhookVerifyToken(tk, connection.id));
        onChanged(next.connection, next.verify_token);
      } else if (kind === "subscribe") {
        onChanged(await authorized(auth, (tk) => retryWebhookSubscription(tk, connection.id)));
      } else {
        onChanged(await authorized(auth, (tk) => disableWebhook(tk, connection.id)));
      }
    } catch (e) {
      setError(codeOf(e));
    } finally {
      setBusy(null);
    }
  }

  const statuses = connection.wabas.map((w) => ({
    waba: w,
    status: w.health.subscription ? knownStatus(w.health.subscription.status) : undefined,
  }));
  const needsRetry = statuses.some((s) => s.status && s.status !== "subscribed");

  return (
    <div className="space-y-4 rounded-md border border-border p-4">
      <CopyField id={`webhook-url-${connection.id}`} label={t("urlLabel")} value={webhookUrl(webhook)} />
      {verifyToken ? (
        <div className="space-y-2">
          <CopyField id={`webhook-token-${connection.id}`} label={t("verifyTokenLabel")} value={verifyToken} />
          <Callout tone="warning" icon={<TriangleAlert className="size-5" />}>
            {t("verifyTokenOnce")}
          </Callout>
        </div>
      ) : (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-sm text-muted-foreground">{t("verifyTokenHidden")}</p>
          <Button variant="secondary" disabled={busy !== null} onClick={() => void run("token")}>
            {busy === "token" ? t("creatingToken") : t("newVerifyToken")}
          </Button>
        </div>
      )}

      <div>
        <p className="text-sm font-medium text-foreground">{t("metaStepsTitle")}</p>
        <ol className="mt-2 list-decimal space-y-1 ps-5 text-sm text-foreground">
          <li>{t("metaStep1")}</li>
          <li>{t("metaStep2")}</li>
          <li>
            {t("metaStep3")}
            <ul className="mt-1 flex flex-wrap gap-2">
              {WEBHOOK_FIELDS.map((field) => (
                <li key={field}>
                  <code className="rounded-sm bg-surface-muted px-1.5 py-0.5 text-xs">{field}</code>
                </li>
              ))}
            </ul>
          </li>
          <li>{t("metaStep4")}</li>
        </ol>
      </div>

      {statuses.map(({ waba, status }) =>
        status ? (
          <Callout
            key={waba.id}
            tone={status === "subscribed" ? "success" : "warning"}
            icon={status === "subscribed" ? <CircleCheck className="size-5" /> : <Info className="size-5" />}
            title={t(`subscription.${status}.title`, { waba: waba.name ?? waba.id })}
          >
            {t(`subscription.${status}.body`, { appId: webhook.app_id ?? "", wabaId: waba.id })}
          </Callout>
        ) : null,
      )}

      {error ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
          {te(error)}
        </Callout>
      ) : null}

      {confirmOff ? (
        <div className="space-y-3">
          <Callout tone="warning" icon={<TriangleAlert className="size-5" />} title={t("turnOffConfirmTitle")}>
            {t("turnOffConfirmBody")}
          </Callout>
          <div className="flex flex-wrap justify-end gap-2">
            <Button variant="ghost" onClick={() => setConfirmOff(false)}>
              {t("cancel")}
            </Button>
            <Button disabled={busy !== null} onClick={() => void run("off")}>
              {busy === "off" ? t("turningOff") : t("turnOffConfirm")}
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex flex-wrap justify-end gap-2">
          {needsRetry ? (
            <Button variant="secondary" disabled={busy !== null} onClick={() => void run("subscribe")}>
              {busy === "subscribe" ? t("retrying") : t("retrySubscription")}
            </Button>
          ) : null}
          <Button variant="ghost" onClick={() => setConfirmOff(true)}>
            {t("turnOff")}
          </Button>
        </div>
      )}
    </div>
  );
}
