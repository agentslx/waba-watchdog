"use client";

// Channels page body (ticket 25): `/alerts/channels`. Where Alerts are delivered: the
// Workspace owner's email (always there; only its Alert types and language change) and
// added Channels (Slack and Discord by incoming webhook URL, Telegram by linking a chat to
// the product bot, email recipients). Per Channel: Alert types (all, also future ones, or a
// chosen list; none = paused), a language override, edit, remove and "Send test". Webhook
// URLs are secrets: entered once, shown masked (`target`). Flags `alerts` and
// `alert_channels`: `=== false` or a backend 403 `feature_disabled` shows "not available".
// Advisory only: we only send messages, never act on the customer's WhatsApp account.
// Action Webhook (ticket 26, flag `action_webhook`, hidden only when `=== false`): any
// public HTTPS URL; its signing secret is shown once after adding it or after "New signing
// secret" (`SigningSecret`), never again; the form, card and guide say it is advisory.
import { CopyButton } from "@waba/auth/two-step";
import { APP_LOCALES, LOCALE_INFO } from "@waba/i18n";
import { Badge, Button, Callout, Card, describedBy, Field, Input, Select, Spinner } from "@waba/ui";
import { ArrowLeft, BookOpen, CircleAlert, CircleCheck, ExternalLink, KeyRound, Plus, Send } from "lucide-react";
import { useTranslations } from "next-intl";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { Link } from "@/i18n/navigation";
import {
  ALERT_TYPES,
  type AlertErrorCode,
  type AlertType,
  authorizedAlerts,
  CHANNEL_KINDS,
  type Channel,
  type ChannelKind,
  type ChannelList,
  type ChannelPatch,
  type ChannelTest,
  checkTelegramLink,
  createChannel,
  listChannels,
  removeChannel,
  rotateSigningSecret,
  startTelegramLink,
  type TelegramLink,
  testChannel,
  updateChannel,
} from "@/lib/alerts-api";
import { useAuth } from "@/lib/auth/context";
import { useFeature } from "@/lib/features";
import { alertCodeOf } from "./alert-list";

const linkClass = "inline-flex items-center gap-1 text-sm font-medium text-primary underline-offset-2 hover:underline";

/** How often the Telegram link is checked while waiting for the user's message. */
export const TELEGRAM_POLL_MS = 3000;

export const CHANNELS_PATH = "/alerts/channels";
/** Customer guide of the Action Webhook (payload, signature, n8n and Make recipes). */
export const ACTION_WEBHOOK_GUIDE_PATH = "/alerts/channels/action-webhook";

/** "Manage Channels" on the Alerts page header (no nav item: shell rule). */
export function ChannelsLink() {
  const t = useTranslations("alertChannels");
  const on = useFeature("alert_channels");
  if (on === false) return null;
  return (
    <Link href={CHANNELS_PATH} className={linkClass}>
      {t("open")}
    </Link>
  );
}

export function ChannelsDisabled() {
  const t = useTranslations("alertChannels");
  return (
    <Callout tone="info" icon={<CircleAlert className="size-5" />} title={t("disabledTitle")} role="status">
      {t("disabledBody")}
    </Callout>
  );
}

export function AlertChannels({ pollMs = TELEGRAM_POLL_MS }: { pollMs?: number }) {
  const alertsOn = useFeature("alerts");
  const channelsOn = useFeature("alert_channels");
  const [refused, setRefused] = useState(false);
  const t = useTranslations("alertChannels");
  const back = (
    <Link href="/alerts" className={linkClass}>
      <ArrowLeft aria-hidden="true" className="size-4 rtl:-scale-x-100" />
      {t("back")}
    </Link>
  );
  return (
    <div className="space-y-4">
      {back}
      {alertsOn === false || channelsOn === false || refused ? (
        <ChannelsDisabled />
      ) : (
        <ChannelsView pollMs={pollMs} onDisabled={() => setRefused(true)} />
      )}
    </div>
  );
}

function ChannelsView({ pollMs, onDisabled }: { pollMs: number; onDisabled(): void }) {
  const t = useTranslations("alertChannels");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [data, setData] = useState<ChannelList | null>(null);
  const [error, setError] = useState<AlertErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [editing, setEditing] = useState<string | "new" | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  /** A just-made Action Webhook signing secret (shown once, under its Channel). */
  const [secret, setSecret] = useState<{ channelId: string; value: string } | null>(null);

  const load = useCallback(async () => {
    try {
      setData(await authorizedAlerts(auth, listChannels));
      setError(null);
    } catch (e) {
      const code = alertCodeOf(e);
      if (code === "feature_disabled") onDisabled();
      else setError(code);
    }
  }, [auth, onDisabled]);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    void load();
  }, [auth.status, load, attempt]);

  if (error)
    return (
      <div className="space-y-3">
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("loadFailed")}>
          {te(error)}
        </Callout>
        <Button variant="secondary" onClick={() => setAttempt((n) => n + 1)}>
          {t("retry")}
        </Button>
      </div>
    );
  if (!data) return <Spinner label={t("loading")} />;

  const replace = (c: Channel) =>
    setData((d) => {
      if (!d) return d;
      const exists = d.channels.some((x) => x.id === c.id);
      return { ...d, channels: exists ? d.channels.map((x) => (x.id === c.id ? c : x)) : [...d.channels, c] };
    });
  const full = data.channels.length >= data.max;

  return (
    <div className="space-y-4">
      {notice ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />}>
          {notice}
        </Callout>
      ) : null}
      <ul className="space-y-3" aria-label={t("listLabel")}>
        {data.channels.map((c) => (
          <li key={c.id}>
            {editing === c.id ? (
              <ChannelForm
                channel={c}
                telegramAvailable={data.telegram.available}
                pollMs={pollMs}
                onCancel={() => setEditing(null)}
                onSaved={(next) => {
                  replace(next);
                  setEditing(null);
                  setNotice(t("saved"));
                }}
              />
            ) : (
              <ChannelCard
                channel={c}
                secret={secret?.channelId === c.id ? secret.value : null}
                onSecret={(value) => {
                  setNotice(null);
                  setSecret(value ? { channelId: c.id, value } : null);
                }}
                onEdit={() => {
                  setNotice(null);
                  setEditing(c.id);
                }}
                onRemoved={() => {
                  setData((d) => (d ? { ...d, channels: d.channels.filter((x) => x.id !== c.id) } : d));
                  setNotice(t("removed"));
                }}
              />
            )}
          </li>
        ))}
      </ul>
      {editing === "new" ? (
        <ChannelForm
          channel={null}
          telegramAvailable={data.telegram.available}
          pollMs={pollMs}
          onCancel={() => setEditing(null)}
          onSaved={(next, signingSecret) => {
            replace(next);
            setEditing(null);
            setNotice(t("saved"));
            setSecret(signingSecret ? { channelId: next.id, value: signingSecret } : null);
          }}
        />
      ) : (
        <div className="flex flex-wrap items-center gap-3">
          <Button
            disabled={full}
            onClick={() => {
              setNotice(null);
              setEditing("new");
            }}
          >
            <Plus aria-hidden="true" className="size-4" />
            {t("add")}
          </Button>
          <span className="text-sm text-muted-foreground">{t("limit", { count: data.channels.length, max: data.max })}</span>
        </div>
      )}
      <p className="text-xs text-muted-foreground">{t("advisory")}</p>
    </div>
  );
}

function useTypeLabel() {
  const ta = useTranslations("alerts.types");
  return (k: AlertType) => ta(k);
}

function ChannelCard({
  channel: c,
  secret,
  onSecret,
  onEdit,
  onRemoved,
}: {
  channel: Channel;
  secret: string | null;
  onSecret(value: string | null): void;
  onEdit(): void;
  onRemoved(): void;
}) {
  const t = useTranslations("alertChannels");
  const te = useTranslations("errors");
  const typeLabel = useTypeLabel();
  const auth = useAuth();
  const [test, setTest] = useState<ChannelTest | AlertErrorCode | "busy" | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [removeError, setRemoveError] = useState<AlertErrorCode | null>(null);
  const [removing, setRemoving] = useState(false);
  const name = c.owner ? t("ownerName") : c.name;

  const sendTest = async () => {
    setTest("busy");
    try {
      setTest(await authorizedAlerts(auth, (token) => testChannel(token, c.id)));
    } catch (e) {
      setTest(alertCodeOf(e));
    }
  };

  const remove = async () => {
    setRemoving(true);
    setRemoveError(null);
    try {
      await authorizedAlerts(auth, (token) => removeChannel(token, c.id));
      onRemoved();
    } catch (e) {
      setRemoveError(alertCodeOf(e));
      setRemoving(false);
    }
  };

  const routing =
    c.alert_types === null ? t("routingAll") : c.alert_types.length === 0 ? t("routingSome", { count: 0 }) : c.alert_types.map(typeLabel).join(", ");
  const language = c.locale && c.locale in LOCALE_INFO ? LOCALE_INFO[c.locale as keyof typeof LOCALE_INFO].autonym : t("languageDefault");

  return (
    <Card className="space-y-3">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 space-y-1">
          <h2 className="flex flex-wrap items-center gap-2 text-base font-semibold text-foreground">
            <bdi>{name}</bdi>
            <Badge>{t(`kinds.${c.kind}`)}</Badge>
            {c.kind === "action_webhook" ? <Badge tone="info">{t("actionWebhook.badge")}</Badge> : null}
          </h2>
          {c.owner ? <p className="text-xs text-muted-foreground">{t("ownerHint")}</p> : null}
          {c.kind === "action_webhook" ? <p className="text-xs text-muted-foreground">{t("actionWebhook.cardHint")}</p> : null}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            variant="secondary"
            disabled={test === "busy"}
            aria-label={`${test === "busy" ? t("testing") : t("test")} ${name}`}
            onClick={() => void sendTest()}
          >
            <Send aria-hidden="true" className="size-4 rtl:-scale-x-100" />
            {test === "busy" ? t("testing") : t("test")}
          </Button>
          <Button variant="secondary" aria-label={`${t("edit")} ${name}`} onClick={onEdit}>
            {t("edit")}
          </Button>
          {c.owner ? null : (
            <Button variant="ghost" aria-label={`${t("remove")} ${name}`} onClick={() => setConfirming(true)}>
              {t("remove")}
            </Button>
          )}
        </div>
      </div>
      <dl className="grid gap-3 text-sm sm:grid-cols-3">
        <div>
          <dt className="text-xs font-medium text-muted-foreground">{t("target")}</dt>
          <dd className="break-all text-foreground">
            <bdi>{c.target}</bdi>
          </dd>
        </div>
        <div>
          <dt className="text-xs font-medium text-muted-foreground">{t("routing")}</dt>
          <dd className="text-foreground">{routing}</dd>
        </div>
        <div>
          <dt className="text-xs font-medium text-muted-foreground">{t("language")}</dt>
          <dd className="text-foreground">{language}</dd>
        </div>
      </dl>
      {test && test !== "busy" ? <TestResult result={test} /> : null}
      {c.kind === "action_webhook" ? <SigningSecret channel={c} secret={secret} onSecret={onSecret} /> : null}
      {confirming ? (
        <div className="space-y-2 rounded-md border border-border p-3">
          <p className="text-sm text-foreground">{t("removeConfirm", { name: c.name })}</p>
          <div className="flex flex-wrap gap-2">
            <Button disabled={removing} onClick={() => void remove()}>
              {t("removeYes")}
            </Button>
            <Button variant="secondary" onClick={() => setConfirming(false)}>
              {t("cancel")}
            </Button>
          </div>
        </div>
      ) : null}
      {removeError ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("removeFailed")}>
          {te(removeError)}
        </Callout>
      ) : null}
    </Card>
  );
}

function TestResult({ result }: { result: ChannelTest | AlertErrorCode }) {
  const t = useTranslations("alertChannels");
  const te = useTranslations("errors");
  if (typeof result === "string")
    return (
      <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("testFailed")}>
        {te(result)}
      </Callout>
    );
  if (result.status === "delivered")
    return (
      <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />}>
        {t("testDelivered")}
      </Callout>
    );
  return (
    <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("testFailed")}>
      {result.retryable ? <p>{t("testRetryable")}</p> : null}
      {result.reason ? (
        <p className="break-all">
          {t("testReason", { reason: result.reason })}
        </p>
      ) : null}
    </Callout>
  );
}

function ChannelForm({
  channel,
  telegramAvailable,
  pollMs,
  onCancel,
  onSaved,
}: {
  channel: Channel | null;
  telegramAvailable: boolean;
  pollMs: number;
  onCancel(): void;
  onSaved(c: Channel, signingSecret?: string): void;
}) {
  const t = useTranslations("alertChannels");
  const te = useTranslations("errors");
  const typeLabel = useTypeLabel();
  const auth = useAuth();
  const actionWebhookOn = useFeature("action_webhook");
  const kinds = CHANNEL_KINDS.filter((k) => k !== "action_webhook" || actionWebhookOn !== false);
  const prefix = channel ? `channel-${channel.id}` : "channel-new";
  const owner = channel?.owner ?? false;
  const [kind, setKind] = useState<ChannelKind>(channel?.kind ?? "slack");
  const [name, setName] = useState(channel?.name ?? "");
  const [email, setEmail] = useState(channel && !owner && channel.kind === "email" ? (channel.target ?? "") : "");
  const [webhook, setWebhook] = useState("");
  const [telegramCode, setTelegramCode] = useState<string | null>(null);
  const [locale, setLocale] = useState(channel?.locale ?? "");
  const [allTypes, setAllTypes] = useState(channel ? channel.alert_types === null : true);
  const [types, setTypes] = useState<AlertType[]>(channel?.alert_types ?? [...ALERT_TYPES]);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<AlertErrorCode | "telegram_required" | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    const alert_types = allTypes ? null : ALERT_TYPES.filter((k) => types.includes(k));
    const target: ChannelPatch = {};
    if (!owner) {
      if (kind === "email" && (!channel || email !== channel.target)) target.email = email;
      if ((kind === "slack" || kind === "discord" || kind === "action_webhook") && (!channel || webhook)) target.webhook_url = webhook;
      if (kind === "telegram") {
        if (telegramCode) target.telegram_link = telegramCode;
        else if (!channel) return setError("telegram_required");
      }
    }
    setSaving(true);
    try {
      const saved = await authorizedAlerts(auth, (token) =>
        channel
          ? updateChannel(token, channel.id, {
              ...(owner ? {} : { name }),
              locale: locale || null,
              alert_types,
              ...target,
            })
          : createChannel(token, { kind, name, locale: locale || null, alert_types, ...target }),
      );
      onSaved(saved.channel, saved.signing_secret);
    } catch (err) {
      setError(alertCodeOf(err));
      setSaving(false);
    }
  };

  const fieldError = error === "telegram_required" ? t("telegram.required") : error ? te(error) : undefined;
  const help = kind === "slack" ? t("slackHelp") : kind === "discord" ? t("discordHelp") : t("actionWebhook.urlHelp");
  const webhookHint = `${help} ${t("webhookSecret")}${channel ? ` ${t("webhookKeep")}` : ""}`;
  const title = channel ? `${t("editTitle")}: ${owner ? t("ownerName") : channel.name}` : t("addTitle");

  return (
    <Card>
      <form className="space-y-4" onSubmit={(e) => void submit(e)} aria-label={title}>
        <h2 className="text-base font-semibold text-foreground">
          <bdi>{title}</bdi>
        </h2>
        {channel ? null : (
          <Field id={`${prefix}-kind`} label={t("kind")}>
            <Select id={`${prefix}-kind`} value={kind} onChange={(e) => setKind(e.target.value as ChannelKind)}>
              {kinds.map((k) => (
                <option key={k} value={k}>
                  {t(`kinds.${k}`)}
                </option>
              ))}
            </Select>
          </Field>
        )}
        {kind === "telegram" && !telegramAvailable && !channel ? (
          <Callout tone="info" role="status" icon={<CircleAlert className="size-5" />}>
            {t("telegram.unavailable")}
          </Callout>
        ) : (
          <>
            {owner ? null : (
              <Field id={`${prefix}-name`} label={t("name")} hint={t("nameHint")}>
                <Input
                  id={`${prefix}-name`}
                  value={name}
                  maxLength={60}
                  required
                  aria-describedby={describedBy(`${prefix}-name`, t("nameHint"))}
                  onChange={(e) => setName(e.target.value)}
                />
              </Field>
            )}
            {!owner && kind === "email" ? (
              <Field id={`${prefix}-email`} label={t("email")}>
                <Input
                  id={`${prefix}-email`}
                  type="email"
                  autoComplete="off"
                  required
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                />
              </Field>
            ) : null}
            {!owner && kind === "action_webhook" ? <ActionWebhookNotice /> : null}
            {!owner && (kind === "slack" || kind === "discord" || kind === "action_webhook") ? (
              <Field id={`${prefix}-webhook`} label={kind === "action_webhook" ? t("actionWebhook.url") : t("webhookUrl")} hint={webhookHint}>
                <Input
                  id={`${prefix}-webhook`}
                  type="password"
                  autoComplete="off"
                  spellCheck={false}
                  required={!channel}
                  value={webhook}
                  aria-describedby={describedBy(`${prefix}-webhook`, webhookHint)}
                  onChange={(e) => setWebhook(e.target.value)}
                />
              </Field>
            ) : null}
            {!owner && kind === "telegram" && telegramAvailable ? (
              <TelegramLinker
                key={channel?.id ?? "new"}
                relink={!!channel}
                pollMs={pollMs}
                onLinked={(code) => setTelegramCode(code)}
              />
            ) : null}
            <Field id={`${prefix}-locale`} label={t("language")}>
              <Select id={`${prefix}-locale`} value={locale} onChange={(e) => setLocale(e.target.value)}>
                <option value="">{t("languageDefault")}</option>
                {APP_LOCALES.map((l) => (
                  <option key={l} value={l} lang={l}>
                    {LOCALE_INFO[l].autonym}
                  </option>
                ))}
              </Select>
            </Field>
            <fieldset className="space-y-2">
              <legend className="text-sm font-medium text-foreground">{t("routing")}</legend>
              <label className="flex items-center gap-2 text-sm text-foreground">
                <input type="checkbox" checked={allTypes} onChange={(e) => setAllTypes(e.target.checked)} />
                {t("allTypes")}
              </label>
              {allTypes
                ? null
                : ALERT_TYPES.map((k) => (
                    <label key={k} className="flex items-center gap-2 ps-6 text-sm text-foreground">
                      <input
                        type="checkbox"
                        checked={types.includes(k)}
                        onChange={(e) => setTypes((ts) => (e.target.checked ? [...ts, k] : ts.filter((x) => x !== k)))}
                      />
                      {typeLabel(k)}
                    </label>
                  ))}
            </fieldset>
            {fieldError ? (
              <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("saveFailed")}>
                {fieldError}
              </Callout>
            ) : null}
          </>
        )}
        <div className="flex flex-wrap gap-2">
          {kind === "telegram" && !telegramAvailable && !channel ? null : (
            <Button type="submit" disabled={saving}>
              {saving ? t("saving") : t("save")}
            </Button>
          )}
          <Button variant="secondary" onClick={onCancel}>
            {t("cancel")}
          </Button>
        </div>
      </form>
    </Card>
  );
}

/** Advisory notice + guide link in the Action Webhook form. */
function ActionWebhookNotice() {
  const t = useTranslations("alertChannels.actionWebhook");
  return (
    <Callout tone="info" icon={<CircleAlert className="size-5" />} title={t("advisoryTitle")}>
      <p>{t("advisoryBody")}</p>
      <p className="mt-2">
        <GuideLink />
      </p>
    </Callout>
  );
}

function GuideLink() {
  const t = useTranslations("alertChannels.actionWebhook");
  return (
    <Link href={ACTION_WEBHOOK_GUIDE_PATH} className={linkClass}>
      <BookOpen aria-hidden="true" className="size-4" />
      {t("guide")}
    </Link>
  );
}

/** Action Webhook card part: the just-made signing secret (once), new secret, guide link. */
function SigningSecret({ channel, secret, onSecret }: { channel: Channel; secret: string | null; onSecret(value: string | null): void }) {
  const t = useTranslations("alertChannels.actionWebhook");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AlertErrorCode | null>(null);

  const rotate = async () => {
    setBusy(true);
    setError(null);
    try {
      const saved = await authorizedAlerts(auth, (token) => rotateSigningSecret(token, channel.id));
      setConfirming(false);
      onSecret(saved.signing_secret ?? null);
    } catch (e) {
      setError(alertCodeOf(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-3">
      {secret ? (
        <Callout tone="warning" role="status" icon={<KeyRound className="size-5" />} title={t("secretTitle")}>
          <p>{t("secretOnce")}</p>
          <div className="mt-2 flex flex-wrap items-center gap-2">
            <Input
              id={`secret-${channel.id}`}
              aria-label={t("secretLabel")}
              readOnly
              value={secret}
              className="min-w-0 flex-1 font-mono text-xs"
              onFocus={(e) => e.target.select()}
            />
            <CopyButton text={secret} label={t("copy")} copiedLabel={t("copied")} />
          </div>
          <Button variant="secondary" className="mt-2" onClick={() => onSecret(null)}>
            {t("secretDone")}
          </Button>
        </Callout>
      ) : null}
      <div className="flex flex-wrap items-center gap-3">
        <Button variant="secondary" aria-label={`${t("rotate")} ${channel.name}`} onClick={() => setConfirming(true)}>
          <KeyRound aria-hidden="true" className="size-4" />
          {t("rotate")}
        </Button>
        <GuideLink />
      </div>
      {confirming ? (
        <div className="space-y-2 rounded-md border border-border p-3">
          <p className="text-sm text-foreground">{t("rotateConfirm")}</p>
          <div className="flex flex-wrap gap-2">
            <Button disabled={busy} onClick={() => void rotate()}>
              {t("rotateYes")}
            </Button>
            <Button variant="secondary" onClick={() => setConfirming(false)}>
              {t("cancel")}
            </Button>
          </div>
        </div>
      ) : null}
      {error ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("rotateFailed")}>
          {te(error)}
        </Callout>
      ) : null}
    </div>
  );
}

/** Telegram chat linking: a one-time link to the product bot, then wait for the chat. */
function TelegramLinker({ relink, pollMs, onLinked }: { relink: boolean; pollMs: number; onLinked(code: string): void }) {
  const t = useTranslations("alertChannels.telegram");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [link, setLink] = useState<TelegramLink | null>(null);
  const [chat, setChat] = useState<string | null>(null);
  const [error, setError] = useState<AlertErrorCode | null>(null);
  const [busy, setBusy] = useState(false);
  const linked = useRef(onLinked);
  linked.current = onLinked;

  const start = async () => {
    setBusy(true);
    setError(null);
    setChat(null);
    try {
      setLink(await authorizedAlerts(auth, startTelegramLink));
    } catch (e) {
      setError(alertCodeOf(e));
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    if (!link || chat !== null) return;
    let stopped = false;
    const timer = window.setInterval(async () => {
      try {
        const state = await authorizedAlerts(auth, (token) => checkTelegramLink(token, link.code));
        if (!stopped && state.status === "linked") {
          setChat(state.chat_title ?? "");
          linked.current(link.code);
        }
      } catch (e) {
        if (stopped) return;
        const code = alertCodeOf(e);
        if (code === "telegram_link_not_found") {
          setLink(null);
          setError(code);
        }
      }
    }, pollMs);
    return () => {
      stopped = true;
      window.clearInterval(timer);
    };
  }, [auth, link, chat, pollMs]);

  return (
    <div className="space-y-2 rounded-md border border-border p-3">
      {chat !== null ? (
        <p className="flex items-center gap-2 text-sm font-medium text-success">
          <CircleCheck aria-hidden="true" className="size-4" />
          <span className="text-foreground">{t("linked", { chat })}</span>
        </p>
      ) : link ? (
        <>
          <p className="text-sm text-foreground">{t("help")}</p>
          <div className="flex flex-wrap gap-3">
            <a href={link.chat_url} target="_blank" rel="noopener noreferrer" className={linkClass}>
              {t("openChat")}
              <ExternalLink aria-hidden="true" className="size-4" />
            </a>
            <a href={link.group_url} target="_blank" rel="noopener noreferrer" className={linkClass}>
              {t("addGroup")}
              <ExternalLink aria-hidden="true" className="size-4" />
            </a>
          </div>
          <p className="text-xs text-muted-foreground" role="status">
            {t("waiting")}
          </p>
        </>
      ) : (
        <Button variant="secondary" disabled={busy} onClick={() => void start()}>
          {relink ? t("relink") : t("start")}
        </Button>
      )}
      {error ? (
        <p role="alert" className="text-sm font-medium text-danger">
          {te(error)}
        </p>
      ) : null}
    </div>
  );
}
