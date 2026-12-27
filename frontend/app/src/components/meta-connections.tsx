"use client";

import { Badge, Button, Callout, describedBy, Field, Input, SettingsSection, Spinner } from "@waba/ui";
import { CircleAlert, CircleCheck, TriangleAlert } from "lucide-react";
import { useTranslations } from "next-intl";
import { type FormEvent, useCallback, useEffect, useState } from "react";
import {
  ApiError,
  type ApiErrorCode,
  authorized,
  listConnections,
  type MetaConnection,
  removeConnection,
  rotateConnectionToken,
} from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { READ_ONLY_SCOPE } from "@/lib/data-mode";
import { useFeature } from "@/lib/features";
import { ConnectWabaForm } from "./connect-waba";
import { TechProviderSubscriptions } from "./tech-provider-connect";
import { WabaSummary } from "./waba-summary";
import { WebhookDetails, WebhookSetupForm } from "./webhook-setup";

const codeOf = (e: unknown): ApiErrorCode => (e instanceof ApiError ? e.code : "generic");

/** Workspace settings: list, add, rotate the token of, and remove Meta App Connections. */
export function MetaConnections() {
  const t = useTranslations("connections");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [connections, setConnections] = useState<MetaConnection[] | null>(null);
  const [loadError, setLoadError] = useState<ApiErrorCode | null>(null);
  const [adding, setAdding] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  const load = useCallback(async () => {
    try {
      setConnections(await authorized(auth, listConnections));
      setLoadError(null);
    } catch (e) {
      setLoadError(codeOf(e));
    }
  }, [auth]);

  useEffect(() => {
    void load();
  }, [load, attempt]);

  const replace = (next: MetaConnection) =>
    setConnections((list) => (list ?? []).map((c) => (c.id === next.id ? next : c)));

  let body;
  if (loadError) {
    body = (
      <div className="space-y-3">
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("loadFailed")}>
          {te(loadError)}
        </Callout>
        <Button variant="secondary" onClick={() => setAttempt((n) => n + 1)}>
          {t("retry")}
        </Button>
      </div>
    );
  } else if (!connections) {
    body = <Spinner label={t("loading")} />;
  } else {
    body = (
      <div className="space-y-4">
        {notice ? (
          <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />}>
            {notice}
          </Callout>
        ) : null}
        {connections.length === 0 && !adding ? <p className="text-sm text-muted-foreground">{t("empty")}</p> : null}
        <ul className="space-y-4">
          {connections.map((c) => (
            <ConnectionCard
              key={c.id}
              connection={c}
              onRotated={(next) => {
                replace(next);
                setNotice(t("rotated"));
              }}
              onChanged={(next, message) => {
                replace(next);
                setNotice(message);
              }}
              onRemoved={() => {
                setConnections((list) => (list ?? []).filter((x) => x.id !== c.id));
                setNotice(t("removed"));
              }}
            />
          ))}
        </ul>
        {adding ? (
          <div className="rounded-md border border-border p-4">
            <ConnectWabaForm
              onConnected={(connection) => {
                setConnections((list) => [...(list ?? []), connection]);
              }}
            />
            <div className="mt-4 flex justify-end">
              <Button variant="ghost" onClick={() => setAdding(false)}>
                {t("cancel")}
              </Button>
            </div>
          </div>
        ) : (
          <Button
            variant="secondary"
            onClick={() => {
              setNotice(null);
              setAdding(true);
            }}
          >
            {t("add")}
          </Button>
        )}
      </div>
    );
  }

  return (
    <SettingsSection id="meta-connections" title={t("sectionTitle")} description={t("sectionDescription")}>
      {body}
    </SettingsSection>
  );
}

function ConnectionCard({
  connection,
  onRotated,
  onChanged,
  onRemoved,
}: {
  connection: MetaConnection;
  onRotated: (next: MetaConnection) => void;
  /** Webhook mode changed; `message` is a notice to show (or null). */
  onChanged: (next: MetaConnection, message: string | null) => void;
  onRemoved: () => void;
}) {
  const t = useTranslations("connections");
  const tw = useTranslations("webhook");
  const webhookFeature = useFeature("webhook_mode");
  const [settingUpWebhook, setSettingUpWebhook] = useState(false);
  const [verifyToken, setVerifyToken] = useState<string | null>(null);
  const setUpLabel = tw("setUp");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [mode, setMode] = useState<"idle" | "rotate" | "remove">("idle");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiErrorCode | null>(null);
  const [readOnlyWarning, setReadOnlyWarning] = useState(false);
  // Embedded Signup owns the token and the product's app the webhooks: no rotate, no Webhook mode.
  const techProvider = connection.data_mode === "tech_provider";
  const fieldId = `new-token-${connection.id}`;
  const titleId = `connection-${connection.id}-title`;

  function open(next: "rotate" | "remove" | "idle") {
    setMode(next);
    setError(null);
    setToken("");
  }

  async function rotate(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const next = await authorized(auth, (tk) => rotateConnectionToken(tk, connection.id, token));
      setReadOnlyWarning(!next.read_only);
      open("idle");
      onRotated(next.connection);
    } catch (e) {
      setError(codeOf(e));
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    setBusy(true);
    setError(null);
    try {
      await authorized(auth, (tk) => removeConnection(tk, connection.id));
      onRemoved();
    } catch (e) {
      setError(codeOf(e));
      setBusy(false);
    }
  }

  const hint = t("rotateHint");
  const fieldError = mode === "rotate" && error ? te(error) : undefined;

  return (
    <li aria-labelledby={titleId} className="space-y-3 rounded-md border border-border p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <p id={titleId} className="font-medium text-foreground">
            {t("connectionTitle")}
          </p>
          {connection.token_last4 ? (
            <p className="text-xs text-muted-foreground">
              <bdi>{t("tokenEnding", { last4: connection.token_last4 })}</bdi>
            </p>
          ) : null}
        </div>
        <Badge tone="info">{t(`dataMode.${connection.data_mode}`)}</Badge>
      </div>

      {readOnlyWarning ? (
        <Callout tone="warning" icon={<TriangleAlert className="size-5" />} title={t("notReadOnlyTitle")}>
          {t("notReadOnlyBody", { scope: READ_ONLY_SCOPE })}
        </Callout>
      ) : null}

      {connection.wabas.length ? (
        <ul className="space-y-3">
          {connection.wabas.map((w) => (
            <WabaSummary key={w.id} waba={w} dataMode={connection.data_mode} />
          ))}
        </ul>
      ) : null}

      {techProvider ? (
        <TechProviderSubscriptions connection={connection} onChanged={(next) => onChanged(next, null)} />
      ) : null}

      {connection.webhook && webhookFeature !== false ? (
        <WebhookDetails
          connection={connection}
          verifyToken={verifyToken}
          onChanged={(next, token) => {
            setVerifyToken(token ?? null);
            onChanged(next, next.webhook ? null : tw("turnedOff"));
          }}
        />
      ) : settingUpWebhook ? (
        <WebhookSetupForm
          connection={connection}
          onCancel={() => setSettingUpWebhook(false)}
          onEnabled={(next, token) => {
            setSettingUpWebhook(false);
            setVerifyToken(token);
            onChanged(next, tw("enabled"));
          }}
        />
      ) : null}

      {mode === "rotate" ? (
        <form onSubmit={rotate} noValidate className="space-y-3">
          <Field id={fieldId} label={t("newTokenLabel")} hint={hint} error={fieldError}>
            <Input
              id={fieldId}
              type="password"
              autoComplete="off"
              spellCheck={false}
              value={token}
              onChange={(e) => setToken(e.target.value)}
              aria-invalid={fieldError ? true : undefined}
              aria-describedby={describedBy(fieldId, hint, fieldError)}
            />
          </Field>
          <div className="flex flex-wrap justify-end gap-2">
            <Button variant="ghost" onClick={() => open("idle")}>
              {t("cancel")}
            </Button>
            <Button type="submit" disabled={busy || !token.trim()}>
              {busy ? t("saving") : t("saveToken")}
            </Button>
          </div>
        </form>
      ) : mode === "remove" ? (
        <div className="space-y-3">
          <Callout tone="warning" icon={<TriangleAlert className="size-5" />} title={t("removeConfirmTitle")}>
            {t("removeConfirmBody")}
          </Callout>
          {error ? (
            <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
              {te(error)}
            </Callout>
          ) : null}
          <div className="flex flex-wrap justify-end gap-2">
            <Button variant="ghost" onClick={() => open("idle")}>
              {t("cancel")}
            </Button>
            <Button onClick={remove} disabled={busy}>
              {busy ? t("removing") : t("removeConfirm")}
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex flex-wrap justify-end gap-2">
          {!techProvider && !connection.webhook && !settingUpWebhook && webhookFeature !== false ? (
            <Button variant="secondary" onClick={() => setSettingUpWebhook(true)}>
              {setUpLabel}
            </Button>
          ) : null}
          {techProvider ? null : (
            <Button variant="secondary" onClick={() => open("rotate")}>
              {t("rotate")}
            </Button>
          )}
          <Button variant="ghost" onClick={() => open("remove")}>
            {t("remove")}
          </Button>
        </div>
      )}
    </li>
  );
}
