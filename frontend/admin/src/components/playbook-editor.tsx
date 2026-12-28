// Playbook editor (drawer body on the Alert settings page): the texts of one
// variant per content locale. Every field shows the built-in text of that
// locale as its placeholder; an empty field keeps the built-in text. Preview
// renders the unsaved texts for a sample Template; Save sends `base_version`
// (409 `playbook_conflict` when someone saved in between: reload).
import { Badge, Button, Callout, Field, Input, Select, Spinner } from "@waba/ui";
import { CircleCheck, Eye, TriangleAlert } from "lucide-react";
import { type FormEvent, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getPlaybook,
  type PlaybookContent,
  type PlaybookDetail,
  type PlaybookPreview,
  previewPlaybook,
  savePlaybook,
} from "@/lib/api";
import { useLocale } from "@/lib/locale";
import { useAction, useLoad } from "@/lib/use-load";
import { LocaleName, localeAutonym, useCatalogText } from "./alert-settings-parts";
import { DateTime, Mono } from "./format";
import { ErrorCallout } from "./list-parts";

const REASON_MAX = 500;
/** Backend limit per text (`playbook_text_too_long`). */
const TEXT_MAX = 1000;

interface LocaleTexts {
  what: string;
  why: string;
  steps: Record<string, string>;
}

type Draft = Record<string, LocaleTexts>;

const textareaClass =
  "block w-full min-w-0 rounded-md border border-border-strong bg-surface px-3 py-2 text-base text-foreground placeholder:text-muted-foreground sm:text-sm";

const placeholderToken = (name: string) => `{${name}}`;

function draftOf(detail: PlaybookDetail): Draft {
  return Object.fromEntries(
    detail.locales.map((l) => {
      const c = detail.content[l];
      return [
        l,
        {
          what: c?.what ?? "",
          why: c?.why ?? "",
          steps: Object.fromEntries(detail.steps.map((s) => [s, c?.steps?.[s] ?? ""])),
        },
      ];
    }),
  );
}

/** Only the custom texts (empty = built-in, so left out). */
function contentOf(draft: Draft): PlaybookContent {
  const out: PlaybookContent = {};
  for (const [locale, texts] of Object.entries(draft)) {
    const steps = Object.fromEntries(Object.entries(texts.steps).filter(([, v]) => v.trim()));
    const entry = {
      ...(texts.what.trim() ? { what: texts.what } : {}),
      ...(texts.why.trim() ? { why: texts.why } : {}),
      ...(Object.keys(steps).length ? { steps } : {}),
    };
    if (Object.keys(entry).length) out[locale] = entry;
  }
  return out;
}

const isCustomized = (texts: LocaleTexts | undefined) =>
  !!texts && (!!texts.what.trim() || !!texts.why.trim() || Object.values(texts.steps).some((v) => v.trim()));

function TextField({
  id,
  label,
  value,
  builtIn,
  lang,
  onChange,
}: {
  id: string;
  label: string;
  value: string;
  builtIn: string;
  lang: string;
  onChange(value: string): void;
}) {
  const { t } = useTranslation();
  return (
    <Field id={id} label={label} hint={value.trim() ? t("alertSettings.playbooks.customHint") : t("alertSettings.playbooks.builtInHint")}>
      <textarea
        id={id}
        rows={3}
        maxLength={TEXT_MAX}
        value={value}
        lang={lang}
        placeholder={builtIn}
        className={textareaClass}
        onChange={(e) => onChange(e.target.value)}
      />
    </Field>
  );
}

function Preview({ preview }: { preview: PlaybookPreview }) {
  const { t } = useTranslation();
  return (
    <section
      aria-label={t("alertSettings.playbooks.previewTitle", { language: localeAutonym(preview.locale) })}
      lang={preview.locale}
      className="space-y-3 rounded-md border border-border bg-surface-muted p-4 text-sm"
    >
      <p className="font-semibold">{preview.title}</p>
      <p>{preview.summary}</p>
      <div>
        <p className="font-medium">{preview.labels.what}</p>
        <p>{preview.what}</p>
      </div>
      <div>
        <p className="font-medium">{preview.labels.why}</p>
        <p>{preview.why}</p>
      </div>
      <div>
        <p className="font-medium">{preview.labels.next_steps}</p>
        <ol className="list-decimal space-y-1 ps-5">
          {preview.steps.map((s, i) => (
            <li key={i}>
              <span>{s.text}</span>
              {s.link ? (
                <span className="ms-2 inline-flex flex-wrap items-center gap-1">
                  <span className="font-medium text-primary underline">{s.link.label}</span>
                  <Mono>{s.link.path}</Mono>
                </span>
              ) : null}
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}

function History({ detail }: { detail: PlaybookDetail }) {
  const { t } = useTranslation();
  const headingId = useId();
  return (
    <section aria-labelledby={headingId} className="space-y-2">
      <h3 id={headingId} className="text-sm font-semibold">
        {t("alertSettings.playbooks.historyTitle")}
      </h3>
      {detail.history.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t("alertSettings.playbooks.historyEmpty")}</p>
      ) : (
        <ol className="space-y-2 text-sm">
          {detail.history.map((h) => (
            <li key={h.version} className="space-y-1 rounded-md border border-border p-3">
              <p className="flex flex-wrap items-center gap-2">
                <span className="font-medium tabular-nums">{t("alertSettings.playbooks.version", { version: h.version })}</span>
                <DateTime seconds={h.at} />
                <bdi className="text-muted-foreground">{h.by.email}</bdi>
              </p>
              <p className={h.reason ? "" : "text-muted-foreground"}>{h.reason ?? t("alertSettings.playbooks.noReason")}</p>
              {h.customized_locales.length ? (
                <ul className="flex flex-wrap gap-1">
                  {h.customized_locales.map((l) => (
                    <li key={l}>
                      <Badge tone="info">
                        <LocaleName tag={l} />
                      </Badge>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="text-xs text-muted-foreground">{t("alertSettings.playbooks.noneCustomized")}</p>
              )}
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

function EditorForm({ detail, onSaved, onReload }: { detail: PlaybookDetail; onSaved(d: PlaybookDetail): void; onReload(): void }) {
  const { t } = useTranslation();
  const { locale: uiLocale } = useLocale();
  const id = useId();
  const text = useCatalogText();
  const action = useAction();
  const previewAction = useAction();
  const [draft, setDraft] = useState<Draft>(() => draftOf(detail));
  const [locale, setLocale] = useState(() => (detail.locales.includes(uiLocale) ? uiLocale : (detail.locales[0] ?? "en")));
  const [reason, setReason] = useState("");
  const [touched, setTouched] = useState(false);
  const [preview, setPreview] = useState<PlaybookPreview | null>(null);

  const texts = draft[locale] ?? { what: "", why: "", steps: {} };
  const builtIn = detail.built_in[locale] ?? { what: "", why: "", steps: {} };
  const reasonError = touched && !reason.trim() ? t("alertSettings.playbooks.reasonRequired") : undefined;

  const change = (patch: Partial<LocaleTexts>) => {
    setPreview(null);
    setDraft((d) => ({ ...d, [locale]: { ...texts, ...patch } }));
  };

  const runPreview = async () => {
    const result = await previewAction.run((token) => previewPlaybook(token, detail.variant, contentOf(draft), locale));
    setPreview(result);
  };

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setTouched(true);
    if (!reason.trim()) return;
    const saved = await action.run((token) => savePlaybook(token, detail.variant, contentOf(draft), reason.trim(), detail.version));
    if (saved) onSaved(saved);
  };

  const stepName = (s: string) => text(`alertSettings.playbooks.steps.${s}`) ?? s;

  return (
    <form className="space-y-4" onSubmit={(e) => void submit(e)} noValidate>
      {action.error === "playbook_conflict" ? (
        <Callout tone="warning" role="alert" icon={<TriangleAlert className="size-4" />}>
          <div className="space-y-2">
            <p>{t("errors.playbook_conflict")}</p>
            <Button variant="secondary" className="min-h-8 px-3" onClick={onReload}>
              {t("alertSettings.playbooks.reload")}
            </Button>
          </div>
        </Callout>
      ) : action.error ? (
        <ErrorCallout code={action.error} />
      ) : null}
      <Field id={`${id}-locale`} label={t("alertSettings.playbooks.localeLabel")} hint={t("alertSettings.playbooks.localeHint")}>
        <Select
          id={`${id}-locale`}
          value={locale}
          onChange={(e) => {
            setPreview(null);
            setLocale(e.target.value);
          }}
        >
          {detail.locales.map((l) => (
            <option key={l} value={l} lang={l}>
              {isCustomized(draft[l])
                ? t("alertSettings.playbooks.localeCustomized", { language: localeAutonym(l) })
                : localeAutonym(l)}
            </option>
          ))}
        </Select>
      </Field>
      <div className="space-y-1 text-sm">
        <p className="font-medium">{t("alertSettings.playbooks.placeholdersTitle")}</p>
        <p className="text-xs text-muted-foreground">{t("alertSettings.playbooks.placeholdersHint")}</p>
        <ul aria-label={t("alertSettings.playbooks.placeholdersTitle")} className="flex flex-wrap gap-2">
          {detail.placeholders.map((p) => (
            <li key={p}>
              <code className="rounded-sm bg-surface-muted px-1.5 py-0.5 font-mono text-xs">{placeholderToken(p)}</code>
            </li>
          ))}
        </ul>
      </div>
      <TextField
        id={`${id}-what`}
        label={t("alertSettings.playbooks.whatLabel")}
        value={texts.what}
        builtIn={builtIn.what}
        lang={locale}
        onChange={(what) => change({ what })}
      />
      <TextField
        id={`${id}-why`}
        label={t("alertSettings.playbooks.whyLabel")}
        value={texts.why}
        builtIn={builtIn.why}
        lang={locale}
        onChange={(why) => change({ why })}
      />
      <fieldset className="space-y-4">
        <legend className="text-sm font-semibold">{t("alertSettings.playbooks.stepsTitle")}</legend>
        {detail.steps.map((s) => (
          <TextField
            key={`${locale}-${s}`}
            id={`${id}-step-${s}`}
            label={t("alertSettings.playbooks.stepLabel", { name: stepName(s) })}
            value={texts.steps[s] ?? ""}
            builtIn={builtIn.steps[s] ?? ""}
            lang={locale}
            onChange={(v) => change({ steps: { ...texts.steps, [s]: v } })}
          />
        ))}
      </fieldset>
      <div className="space-y-3">
        <Button variant="secondary" disabled={previewAction.busy} onClick={() => void runPreview()}>
          <Eye aria-hidden="true" className="size-4" />
          {t("alertSettings.playbooks.preview")}
        </Button>
        {previewAction.error ? <ErrorCallout code={previewAction.error} /> : null}
        {previewAction.busy ? <Spinner label={t("common.loading")} /> : null}
        {preview ? <Preview preview={preview} /> : null}
      </div>
      <Field
        id={`${id}-reason`}
        label={t("alertSettings.playbooks.reasonLabel")}
        hint={t("alertSettings.playbooks.reasonHint")}
        error={reasonError}
      >
        <Input
          id={`${id}-reason`}
          value={reason}
          maxLength={REASON_MAX}
          aria-invalid={!!reasonError}
          onChange={(e) => setReason(e.target.value)}
        />
      </Field>
      <Button type="submit" disabled={action.busy}>
        {t("alertSettings.playbooks.save")}
      </Button>
    </form>
  );
}

export function PlaybookEditor({ variant, onSaved }: { variant: string; onSaved(): void }) {
  const { t } = useTranslation();
  const [attempt, setAttempt] = useState(0);
  const [saved, setSaved] = useState<PlaybookDetail | null>(null);
  const loaded = useLoad((token) => getPlaybook(token, variant), `playbook:${variant}:${attempt}`);

  if (loaded.kind === "loading") return <Spinner label={t("common.loading")} />;
  if (loaded.kind === "failed") return <ErrorCallout code={loaded.code} onRetry={loaded.reload} />;
  const detail = saved ?? loaded.data;

  return (
    <div className="space-y-6">
      {saved && saved.version !== null ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-4" />}>
          {t("alertSettings.playbooks.saved", { version: saved.version })}
        </Callout>
      ) : null}
      <EditorForm
        key={`${detail.variant}-${detail.version ?? 0}`}
        detail={detail}
        onSaved={(d) => {
          setSaved(d);
          onSaved();
        }}
        onReload={() => {
          setSaved(null);
          setAttempt((a) => a + 1);
        }}
      />
      <History detail={detail} />
    </div>
  );
}
