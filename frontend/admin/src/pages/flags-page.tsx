import { Badge, Button, Callout, Card, Field, Input, PageHeader, Select, Spinner } from "@waba/ui";
import { CircleCheck, CircleOff } from "lucide-react";
import { type FormEvent, type RefObject, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Mono } from "@/components/format";
import { ErrorCallout, Td, Th } from "@/components/list-parts";
import { type Flag, type FlagChange, listFlags, setFlag } from "@/lib/api";
import { useAction, useLoad } from "@/lib/use-load";

function State({ enabled }: { enabled: boolean | null }) {
  const { t } = useTranslation();
  if (enabled === null) return <span className="text-muted-foreground">{t("flags.notSet")}</span>;
  return enabled ? (
    <Badge tone="success">
      <CircleCheck aria-hidden="true" className="size-3.5" />
      {t("flags.on")}
    </Badge>
  ) : (
    <Badge tone="neutral">
      <CircleOff aria-hidden="true" className="size-3.5" />
      {t("flags.off")}
    </Badge>
  );
}

/** The catalog description; the bare name for a flag without one. */
function Description({ name }: { name: string }) {
  const { t, i18n } = useTranslation();
  const key = `flags.catalog.${name}`;
  if (!i18n.exists(key)) return null;
  return <p className="text-muted-foreground">{t(key as "flags.title")}</p>;
}

type Value = "on" | "off" | "clear";

interface FormProps {
  flags: Flag[];
  busy: boolean;
  selected: string;
  onSelect(name: string): void;
  onSave(name: string, change: FlagChange): Promise<boolean>;
}

function FlagForm({ flags, busy, selected, onSelect, onSave }: FormProps) {
  const { t } = useTranslation();
  const id = useId();
  const [scope, setScope] = useState<"global" | "workspace">("global");
  const [workspace, setWorkspace] = useState("");
  const [value, setValue] = useState<Value>("on");
  const [reason, setReason] = useState("");
  const [touched, setTouched] = useState(false);

  const flag = flags.find((f) => f.name === selected) ?? flags[0];
  const globalOnly = flag?.scope === "global";
  const effectiveScope = globalOnly ? "global" : scope;
  const wsError = touched && effectiveScope === "workspace" && !workspace.trim() ? t("flags.workspaceRequired") : undefined;
  const reasonError = touched && !reason.trim() ? t("flags.reasonRequired") : undefined;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setTouched(true);
    if (!flag || !reason.trim() || (effectiveScope === "workspace" && !workspace.trim())) return;
    const ok = await onSave(flag.name, {
      enabled: value === "clear" ? null : value === "on",
      ...(effectiveScope === "workspace" ? { workspace_id: workspace.trim() } : {}),
      reason: reason.trim(),
    });
    if (ok) {
      setTouched(false);
      setReason("");
    }
  };

  return (
    <Card className="p-4">
      <h2 className="mb-3 text-base font-semibold">{t("flags.formTitle")}</h2>
      <form className="grid gap-4 md:grid-cols-2" onSubmit={(e) => void submit(e)} noValidate>
        <Field id={`${id}-flag`} label={t("flags.flagLabel")}>
          <Select id={`${id}-flag`} value={flag?.name ?? ""} onChange={(e) => onSelect(e.target.value)}>
            {flags.map((f) => (
              <option key={f.name} value={f.name}>
                {f.name}
              </option>
            ))}
          </Select>
        </Field>
        <Field
          id={`${id}-scope`}
          label={t("flags.scopeLabel")}
          hint={globalOnly ? t("flags.scopeGlobalOnlyHint") : undefined}
        >
          <Select
            id={`${id}-scope`}
            value={effectiveScope}
            disabled={globalOnly}
            onChange={(e) => setScope(e.target.value as "global" | "workspace")}
          >
            <option value="global">{t("flags.scopeGlobal")}</option>
            <option value="workspace">{t("flags.scopeWorkspace")}</option>
          </Select>
        </Field>
        {effectiveScope === "workspace" ? (
          <Field id={`${id}-ws`} label={t("flags.workspaceLabel")} hint={t("flags.workspaceHint")} error={wsError}>
            <Input
              id={`${id}-ws`}
              value={workspace}
              autoComplete="off"
              spellCheck={false}
              aria-invalid={!!wsError}
              onChange={(e) => setWorkspace(e.target.value)}
            />
          </Field>
        ) : null}
        <Field id={`${id}-value`} label={t("flags.valueLabel")}>
          <Select id={`${id}-value`} value={value} onChange={(e) => setValue(e.target.value as Value)}>
            <option value="on">{t("flags.valueOn")}</option>
            <option value="off">{t("flags.valueOff")}</option>
            <option value="clear">{t("flags.valueClear")}</option>
          </Select>
        </Field>
        <Field id={`${id}-reason`} label={t("flags.reasonLabel")} hint={t("flags.reasonHint")} error={reasonError}>
          <Input
            id={`${id}-reason`}
            value={reason}
            maxLength={500}
            aria-invalid={!!reasonError}
            onChange={(e) => setReason(e.target.value)}
          />
        </Field>
        <div className="flex items-end md:col-span-2">
          <Button type="submit" disabled={busy || !flag}>
            {t("flags.submit")}
          </Button>
        </div>
      </form>
    </Card>
  );
}

function FlagRow({ flag, onChange }: { flag: Flag; onChange(name: string): void }) {
  const { t } = useTranslation();
  return (
    <tr className="align-top hover:bg-surface-muted">
      <Td>
        <div className="space-y-1 py-1">
          <span className="flex flex-wrap items-center gap-2">
            <Mono>{flag.name}</Mono>
            {flag.costly ? (
              <span title={t("flags.costlyHint")}>
                <Badge tone="warning">{t("flags.costlyBadge")}</Badge>
              </span>
            ) : null}
            {flag.scope === "global" ? <Badge tone="neutral">{t("flags.globalOnly")}</Badge> : null}
          </span>
          <Description name={flag.name} />
        </div>
      </Td>
      <Td>
        <State enabled={flag.default} />
      </Td>
      <Td>
        <State enabled={flag.global?.enabled ?? null} />
      </Td>
      <Td>
        {flag.workspaces.length === 0 ? (
          <span className="text-muted-foreground">{t("flags.noWorkspaceValues")}</span>
        ) : (
          <ul className="space-y-1 py-1">
            {flag.workspaces.map((w) => (
              <li key={w.workspace_id} className="flex flex-wrap items-center gap-2">
                <Mono>{w.workspace_id}</Mono>
                <State enabled={w.enabled} />
              </li>
            ))}
          </ul>
        )}
      </Td>
      <Td>
        <State enabled={flag.effective} />
      </Td>
      <Td>
        <Button
          variant="secondary"
          className="min-h-8 px-3"
          aria-label={t("flags.changeLabel", { name: flag.name })}
          onClick={() => onChange(flag.name)}
        >
          {t("flags.change")}
        </Button>
      </Td>
    </tr>
  );
}

export function FlagsPage() {
  const { t } = useTranslation();
  const flags = useLoad(listFlags, "flags");
  const action = useAction();
  const [saved, setSaved] = useState<string | null>(null);
  const [selected, setSelected] = useState("");
  // Flags changed here (the PUT answers with the new state): no reload, so
  // the form keeps its values.
  const [updated, setUpdated] = useState<Record<string, Flag>>({});
  const formRef = useRef<HTMLDivElement>(null);

  const change = async (name: string, c: FlagChange) => {
    setSaved(null);
    const result = await action.run((token) => setFlag(token, name, c));
    if (!result) return false;
    setSaved(name);
    setUpdated((u) => ({ ...u, [result.name]: result }));
    return true;
  };

  const pick = (name: string) => {
    setSelected(name);
    const form = formRef.current;
    form?.scrollIntoView?.({ block: "nearest" });
    form?.querySelector("select")?.focus();
  };

  return (
    <>
      <PageHeader title={t("flags.title")} description={t("flags.description")} />
      <div className="space-y-6">
        {action.error ? <ErrorCallout code={action.error} /> : null}
        {saved ? (
          <Callout tone="success" role="status" icon={<CircleCheck className="size-4" />}>
            {t("flags.saved", { name: saved })}
          </Callout>
        ) : null}
        {flags.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
        {flags.kind === "failed" ? <ErrorCallout code={flags.code} onRetry={flags.reload} /> : null}
        {flags.kind === "ok" ? (
          <FlagList
            items={flags.data.items.map((f) => updated[f.name] ?? f)}
            busy={action.busy}
            selected={selected}
            onSelect={setSelected}
            onPick={pick}
            onSave={change}
            formRef={formRef}
          />
        ) : null}
      </div>
    </>
  );
}

interface ListProps {
  items: Flag[];
  busy: boolean;
  selected: string;
  onSelect(name: string): void;
  onPick(name: string): void;
  onSave(name: string, change: FlagChange): Promise<boolean>;
  formRef: RefObject<HTMLDivElement | null>;
}

function FlagList({ items, busy, selected, onSelect, onPick, onSave, formRef }: ListProps) {
  const { t } = useTranslation();
  return (
    <>
      <div className="overflow-x-auto rounded-lg border border-border bg-surface shadow-card">
        <table aria-label={t("flags.tableLabel")} className="w-full text-sm">
          <thead className="border-b border-border bg-surface-muted text-xs font-medium text-muted-foreground">
            <tr>
              <Th>{t("flags.columns.name")}</Th>
              <Th>{t("flags.columns.default")}</Th>
              <Th>{t("flags.columns.global")}</Th>
              <Th>{t("flags.columns.workspaces")}</Th>
              <Th>{t("flags.columns.effective")}</Th>
              <Th className="relative">
                <span className="sr-only">{t("flags.change")}</span>
              </Th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {items.map((f) => (
              <FlagRow key={f.name} flag={f} onChange={onPick} />
            ))}
          </tbody>
        </table>
      </div>
      <div ref={formRef}>
        <FlagForm flags={items} busy={busy} selected={selected} onSelect={onSelect} onSave={onSave} />
      </div>
    </>
  );
}
