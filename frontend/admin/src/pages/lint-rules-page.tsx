// Lint rules per language (`templates` admin routes): the phrases, patterns
// and heuristics that flag Marketing-sounding wording in Template drafts, each
// with a Utility-safe rewrite. Changes apply to the next Lint, no deploy.
// `?language=<tag>` picks the language, `?open=<id>` edits a rule, `?open=new` adds one.
import { LOCALE_INFO } from "@waba/i18n";
import { Badge, Button, Callout, Field, Input, PageHeader, Select, Spinner, type Tone } from "@waba/ui";
import { CircleCheck, CircleOff, Plus, SpellCheck } from "lucide-react";
import { type FormEvent, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { DateTime, Mono } from "@/components/format";
import { Drawer, ErrorCallout, RowButton, Td, Th } from "@/components/list-parts";
import {
  deleteLintRule,
  KINDS_WITH_TERMS,
  LINT_LANGUAGES,
  type LintLanguage,
  type LintRule,
  listLintRules,
  RULE_ID,
  RULE_KINDS,
  RULE_SEVERITIES,
  RULE_SIGNALS,
  type RuleKind,
  type RuleSeverity,
  type RuleSignal,
  saveLintRule,
} from "@/lib/api";
import { useRouter } from "@/lib/router";
import { useAction, useLoad } from "@/lib/use-load";

const NEW = "new";
const MAX_THRESHOLD = 20;
const REWRITE_MAX = 500;
const NOTE_MAX = 500;

const SEVERITY_TONE: Record<RuleSeverity, Tone> = { high: "danger", medium: "warning", low: "neutral" };

const isLanguage = (tag: string | null): tag is LintLanguage => LINT_LANGUAGES.some((l) => l === tag);
const autonym = (tag: LintLanguage) => LOCALE_INFO[tag].autonym;

const textareaClass =
  "block w-full min-w-0 rounded-md border bg-surface px-3 py-2 text-base text-foreground placeholder:text-muted-foreground sm:text-sm";

function SeverityBadge({ severity }: { severity: RuleSeverity }) {
  const { t } = useTranslation();
  return <Badge tone={SEVERITY_TONE[severity]}>{t(`lintRules.severities.${severity}`)}</Badge>;
}

function EnabledBadge({ enabled }: { enabled: boolean }) {
  const { t } = useTranslation();
  return enabled ? (
    <Badge tone="success">
      <CircleCheck aria-hidden="true" className="size-3.5" />
      {t("lintRules.enabled")}
    </Badge>
  ) : (
    <Badge tone="neutral">
      <CircleOff aria-hidden="true" className="size-3.5" />
      {t("lintRules.disabled")}
    </Badge>
  );
}

interface FormState {
  id: string;
  kind: RuleKind;
  signal: RuleSignal;
  severity: RuleSeverity;
  enabled: boolean;
  terms: string;
  threshold: string;
  rewrite: string;
  note: string;
  reason: string;
}

const formOf = (rule: LintRule | null): FormState => ({
  id: rule?.id ?? "",
  kind: rule?.kind ?? "phrase",
  signal: rule?.signal ?? "promotion",
  severity: rule?.severity ?? "medium",
  enabled: rule?.enabled ?? true,
  terms: rule?.terms.join("\n") ?? "",
  threshold: String(rule?.threshold ?? 0),
  rewrite: rule?.rewrite ?? "",
  note: rule?.note ?? "",
  reason: "",
});

const termsOf = (text: string) =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

function RuleForm({
  language,
  rule,
  onSaved,
  onDeleted,
}: {
  language: LintLanguage;
  /** null: a new rule. */
  rule: LintRule | null;
  onSaved(rule: LintRule): void;
  onDeleted(id: string): void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const action = useAction();
  const [form, setForm] = useState<FormState>(() => formOf(rule));
  const [touched, setTouched] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const set = <K extends keyof FormState>(key: K, value: FormState[K]) => setForm((f) => ({ ...f, [key]: value }));

  const terms = termsOf(form.terms);
  const needsTerms = KINDS_WITH_TERMS.includes(form.kind);
  const threshold = /^\d+$/.test(form.threshold.trim()) ? Number(form.threshold) : NaN;
  const errors = {
    id: rule === null && !RULE_ID.test(form.id) ? t("lintRules.idInvalid") : undefined,
    terms: needsTerms && terms.length === 0 ? t("lintRules.termsRequired") : undefined,
    threshold:
      form.kind === "emoji" && !(threshold >= 0 && threshold <= MAX_THRESHOLD) ? t("lintRules.thresholdInvalid") : undefined,
    rewrite: !form.rewrite.trim() ? t("lintRules.rewriteRequired") : undefined,
  };
  const shown = (e: string | undefined) => (touched ? e : undefined);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setTouched(true);
    if (Object.values(errors).some(Boolean)) return;
    const saved = await action.run((token) =>
      saveLintRule(token, language, rule?.id ?? form.id, {
        kind: form.kind,
        signal: form.signal,
        severity: form.severity,
        enabled: form.enabled,
        terms: needsTerms ? terms : [],
        threshold: form.kind === "emoji" ? threshold : 0,
        rewrite: form.rewrite.trim(),
        note: form.note.trim() || null,
        reason: form.reason.trim() || null,
      }),
    );
    if (saved) onSaved(saved);
  };

  const remove = async () => {
    if (!rule) return;
    const done = await action.run(async (token) => {
      await deleteLintRule(token, language, rule.id, form.reason.trim() || null);
      return true;
    });
    if (done) onDeleted(rule.id);
  };

  return (
    <form className="space-y-4" onSubmit={(e) => void submit(e)} noValidate>
      {action.error ? <ErrorCallout code={action.error} /> : null}
      {rule === null ? (
        <Field id={`${id}-id`} label={t("lintRules.idLabel")} hint={t("lintRules.idHint")} error={shown(errors.id)}>
          <Input
            id={`${id}-id`}
            value={form.id}
            autoComplete="off"
            spellCheck={false}
            aria-invalid={!!shown(errors.id)}
            onChange={(e) => set("id", e.target.value.trim())}
          />
        </Field>
      ) : (
        <p className="text-sm">
          <Mono>{rule.id}</Mono>
        </p>
      )}
      <div className="grid gap-4 sm:grid-cols-3">
        <Field id={`${id}-kind`} label={t("lintRules.kindLabel")}>
          <Select id={`${id}-kind`} value={form.kind} onChange={(e) => set("kind", e.target.value as RuleKind)}>
            {RULE_KINDS.map((k) => (
              <option key={k} value={k}>
                {t(`lintRules.kinds.${k}`)}
              </option>
            ))}
          </Select>
        </Field>
        <Field id={`${id}-signal`} label={t("lintRules.signalLabel")}>
          <Select id={`${id}-signal`} value={form.signal} onChange={(e) => set("signal", e.target.value as RuleSignal)}>
            {RULE_SIGNALS.map((s) => (
              <option key={s} value={s}>
                {t(`lintRules.signals.${s}`)}
              </option>
            ))}
          </Select>
        </Field>
        <Field id={`${id}-severity`} label={t("lintRules.severityLabel")}>
          <Select id={`${id}-severity`} value={form.severity} onChange={(e) => set("severity", e.target.value as RuleSeverity)}>
            {RULE_SEVERITIES.map((s) => (
              <option key={s} value={s}>
                {t(`lintRules.severities.${s}`)}
              </option>
            ))}
          </Select>
        </Field>
      </div>
      <p className="text-xs text-muted-foreground">{t(`lintRules.kindHints.${form.kind}`)}</p>
      <label className="flex items-center gap-2 text-sm">
        <input type="checkbox" className="size-4" checked={form.enabled} onChange={(e) => set("enabled", e.target.checked)} />
        {t("lintRules.enabledLabel")}
      </label>
      {needsTerms ? (
        <Field id={`${id}-terms`} label={t("lintRules.termsLabel")} hint={t("lintRules.termsHint")} error={shown(errors.terms)}>
          <textarea
            id={`${id}-terms`}
            rows={8}
            value={form.terms}
            spellCheck={false}
            lang={language}
            aria-invalid={!!shown(errors.terms)}
            className={`${textareaClass} ${shown(errors.terms) ? "border-danger" : "border-border-strong"}`}
            onChange={(e) => set("terms", e.target.value)}
          />
        </Field>
      ) : null}
      {form.kind === "emoji" ? (
        <Field id={`${id}-threshold`} label={t("lintRules.thresholdLabel")} hint={t("lintRules.thresholdHint")} error={shown(errors.threshold)}>
          <Input
            id={`${id}-threshold`}
            inputMode="numeric"
            value={form.threshold}
            aria-invalid={!!shown(errors.threshold)}
            onChange={(e) => set("threshold", e.target.value)}
          />
        </Field>
      ) : null}
      <Field id={`${id}-rewrite`} label={t("lintRules.rewriteLabel")} hint={t("lintRules.rewriteHint")} error={shown(errors.rewrite)}>
        <textarea
          id={`${id}-rewrite`}
          rows={4}
          maxLength={REWRITE_MAX}
          value={form.rewrite}
          lang={language}
          aria-invalid={!!shown(errors.rewrite)}
          className={`${textareaClass} ${shown(errors.rewrite) ? "border-danger" : "border-border-strong"}`}
          onChange={(e) => set("rewrite", e.target.value)}
        />
      </Field>
      <Field id={`${id}-note`} label={t("lintRules.noteLabel")} hint={t("lintRules.noteHint")}>
        <textarea
          id={`${id}-note`}
          rows={2}
          maxLength={NOTE_MAX}
          value={form.note}
          lang={language}
          className={`${textareaClass} border-border-strong`}
          onChange={(e) => set("note", e.target.value)}
        />
      </Field>
      <Field id={`${id}-reason`} label={t("lintRules.reasonLabel")} hint={t("lintRules.reasonHint")}>
        <Input id={`${id}-reason`} value={form.reason} maxLength={500} onChange={(e) => set("reason", e.target.value)} />
      </Field>
      <div className="flex flex-wrap items-center gap-3">
        <Button type="submit" disabled={action.busy}>
          {rule === null ? t("lintRules.create") : t("lintRules.save")}
        </Button>
        {rule !== null && !confirming ? (
          <Button variant="secondary" disabled={action.busy} onClick={() => setConfirming(true)}>
            {t("lintRules.delete")}
          </Button>
        ) : null}
      </div>
      {rule !== null && confirming ? (
        <Callout tone="warning" role="alert">
          <div className="space-y-3">
            <p>{t("lintRules.deleteConfirm", { id: rule.id })}</p>
            <div className="flex flex-wrap gap-3">
              <Button disabled={action.busy} onClick={() => void remove()}>
                {t("lintRules.deleteConfirmButton")}
              </Button>
              <Button variant="secondary" disabled={action.busy} onClick={() => setConfirming(false)}>
                {t("lintRules.cancel")}
              </Button>
            </div>
          </div>
        </Callout>
      ) : null}
    </form>
  );
}

type Notice = { kind: "saved" | "deleted"; id: string } | null;

export function LintRulesPage() {
  const { t } = useTranslation();
  const selectId = useId();
  const { route, navigate } = useRouter();
  const param = route.params.get("language");
  const language: LintLanguage = isLanguage(param) ? param : "en";
  const open = route.params.get("open");
  const [version, setVersion] = useState(0);
  const [notice, setNotice] = useState<Notice>(null);
  const rules = useLoad((token) => listLintRules(token, language), `lint-rules:${language}:${version}`);

  const go = (params: { language?: LintLanguage; open?: string | null }) =>
    navigate("lint-rules", { language: params.language ?? language, open: params.open ?? null });

  const openRule = rules.kind === "ok" && open && open !== NEW ? rules.data.items.find((r) => r.id === open) : undefined;
  const changed = (kind: "saved" | "deleted", id: string) => {
    setNotice({ kind, id });
    setVersion((v) => v + 1);
    go({ open: null });
  };

  return (
    <>
      <PageHeader
        title={t("lintRules.title")}
        description={t("lintRules.description")}
        actions={
          <Button
            onClick={() => {
              setNotice(null);
              go({ open: NEW });
            }}
          >
            <Plus aria-hidden="true" className="size-4" />
            {t("lintRules.new")}
          </Button>
        }
      />
      <div className="space-y-6">
        <div className="max-w-xs">
          <Field id={selectId} label={t("lintRules.languageLabel")}>
            <Select
              id={selectId}
              value={language}
              onChange={(e) => {
                setNotice(null);
                go({ language: e.target.value as LintLanguage });
              }}
            >
              {LINT_LANGUAGES.map((l) => (
                <option key={l} value={l} lang={l}>
                  {autonym(l)}
                </option>
              ))}
            </Select>
          </Field>
        </div>
        {notice ? (
          <Callout tone="success" role="status" icon={<CircleCheck className="size-4" />}>
            {notice.kind === "saved" ? t("lintRules.saved", { id: notice.id }) : t("lintRules.deleted", { id: notice.id })}
          </Callout>
        ) : null}
        {rules.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
        {rules.kind === "failed" ? <ErrorCallout code={rules.code} onRetry={rules.reload} /> : null}
        {rules.kind === "ok" && rules.data.items.length === 0 ? (
          <Callout tone="info" icon={<SpellCheck className="size-4" />}>
            {t("lintRules.empty")}
          </Callout>
        ) : null}
        {rules.kind === "ok" && rules.data.items.length > 0 ? (
          <div className="overflow-x-auto rounded-lg border border-border bg-surface shadow-card">
            <table aria-label={t("lintRules.tableLabel", { language: autonym(language) })} className="w-full text-sm">
              <thead className="border-b border-border bg-surface-muted text-xs font-medium text-muted-foreground">
                <tr>
                  <Th>{t("lintRules.columns.id")}</Th>
                  <Th>{t("lintRules.columns.kind")}</Th>
                  <Th>{t("lintRules.columns.signal")}</Th>
                  <Th>{t("lintRules.columns.severity")}</Th>
                  <Th>{t("lintRules.columns.state")}</Th>
                  <Th>{t("lintRules.columns.terms")}</Th>
                  <Th>{t("lintRules.columns.updated")}</Th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {rules.data.items.map((r) => (
                  <tr key={r.id} className="hover:bg-surface-muted">
                    <Td>
                      <RowButton label={t("lintRules.openRule", { id: r.id })} onClick={() => go({ open: r.id })}>
                        <Mono>{r.id}</Mono>
                      </RowButton>
                    </Td>
                    <Td>{t(`lintRules.kinds.${r.kind}`)}</Td>
                    <Td>{t(`lintRules.signals.${r.signal}`)}</Td>
                    <Td>
                      <SeverityBadge severity={r.severity} />
                    </Td>
                    <Td>
                      <EnabledBadge enabled={r.enabled} />
                    </Td>
                    <Td className="tabular-nums">{KINDS_WITH_TERMS.includes(r.kind) ? r.terms.length : t("lintRules.noTerms")}</Td>
                    <Td>
                      {r.updated_by ? (
                        <span className="flex flex-col">
                          <DateTime seconds={r.updated_at} />
                          <bdi className="text-xs text-muted-foreground">{r.updated_by}</bdi>
                        </span>
                      ) : (
                        <span className="text-muted-foreground">{t("lintRules.defaultRule")}</span>
                      )}
                    </Td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : null}
      </div>
      <Drawer
        title={open === NEW ? t("lintRules.newTitle", { language: autonym(language) }) : t("lintRules.editTitle")}
        open={open === NEW || !!openRule}
        onClose={() => go({ open: null })}
      >
        {open === NEW ? (
          <RuleForm key={`new-${language}`} language={language} rule={null} onSaved={(r) => changed("saved", r.id)} onDeleted={() => {}} />
        ) : openRule ? (
          <RuleForm
            key={`${language}-${openRule.id}-${openRule.updated_at}`}
            language={language}
            rule={openRule}
            onSaved={(r) => changed("saved", r.id)}
            onDeleted={(id) => changed("deleted", id)}
          />
        ) : null}
      </Drawer>
    </>
  );
}
