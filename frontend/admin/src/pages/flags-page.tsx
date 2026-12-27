import { Badge, Button, Callout, Card, EmptyState, Field, Input, PageHeader, Select, Spinner } from "@saas-template/ui";
import { CircleCheck, CircleOff, X } from "lucide-react";
import { type FormEvent, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Mono } from "@/components/format";
import { ErrorCallout, Td, Th } from "@/components/list-parts";
import { FLAG_NAME, type Flag, type FlagChange, listFlags, setFlag } from "@/lib/api";
import { useAction, useLoad } from "@/lib/use-load";

function State({ enabled }: { enabled: boolean | null }) {
  const { t } = useTranslation();
  if (enabled === null) return <span className="text-muted-foreground">{t("flags.unset")}</span>;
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

function IconButton({ label, onClick, disabled }: { label: string; onClick(): void; disabled: boolean }) {
  return (
    <button
      type="button"
      aria-label={label}
      disabled={disabled}
      onClick={onClick}
      className="inline-flex size-8 cursor-pointer items-center justify-center rounded-md text-muted-foreground hover:bg-surface-muted hover:text-foreground disabled:opacity-50"
    >
      <X aria-hidden="true" className="size-4" />
    </button>
  );
}

function FlagForm({ busy, onSave }: { busy: boolean; onSave(name: string, change: FlagChange): Promise<boolean> }) {
  const { t } = useTranslation();
  const id = useId();
  const [name, setName] = useState("");
  const [scope, setScope] = useState<"global" | "workspace">("global");
  const [workspace, setWorkspace] = useState("");
  const [value, setValue] = useState<"on" | "off">("on");
  const [reason, setReason] = useState("");
  const [touched, setTouched] = useState(false);

  const nameError = touched && !FLAG_NAME.test(name) ? t("flags.nameInvalid") : undefined;
  const wsError = touched && scope === "workspace" && !workspace.trim() ? t("flags.workspaceRequired") : undefined;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setTouched(true);
    if (!FLAG_NAME.test(name) || (scope === "workspace" && !workspace.trim())) return;
    const ok = await onSave(name, {
      enabled: value === "on",
      ...(scope === "workspace" ? { workspace_id: workspace.trim() } : {}),
      ...(reason.trim() ? { reason: reason.trim() } : {}),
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
        <Field id={`${id}-name`} label={t("flags.nameLabel")} hint={t("flags.nameHint")} error={nameError}>
          <Input
            id={`${id}-name`}
            value={name}
            autoComplete="off"
            spellCheck={false}
            aria-invalid={!!nameError}
            onChange={(e) => setName(e.target.value.trim())}
          />
        </Field>
        <Field id={`${id}-scope`} label={t("flags.scopeLabel")}>
          <Select id={`${id}-scope`} value={scope} onChange={(e) => setScope(e.target.value as "global" | "workspace")}>
            <option value="global">{t("flags.scopeGlobal")}</option>
            <option value="workspace">{t("flags.scopeWorkspace")}</option>
          </Select>
        </Field>
        {scope === "workspace" ? (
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
          <Select id={`${id}-value`} value={value} onChange={(e) => setValue(e.target.value as "on" | "off")}>
            <option value="on">{t("flags.valueOn")}</option>
            <option value="off">{t("flags.valueOff")}</option>
          </Select>
        </Field>
        <Field id={`${id}-reason`} label={t("flags.reasonLabel")} hint={t("flags.reasonHint")}>
          <Input id={`${id}-reason`} value={reason} maxLength={500} onChange={(e) => setReason(e.target.value)} />
        </Field>
        <div className="flex items-end md:col-span-2">
          <Button type="submit" disabled={busy}>
            {t("flags.submit")}
          </Button>
        </div>
      </form>
    </Card>
  );
}

function FlagRow({ flag, busy, change }: { flag: Flag; busy: boolean; change(name: string, c: FlagChange): void }) {
  const { t } = useTranslation();
  const global = flag.global?.enabled ?? null;
  return (
    <tr className="align-top hover:bg-surface-muted">
      <Td>
        <Mono>{flag.name}</Mono>
      </Td>
      <Td>
        <span className="flex flex-wrap items-center gap-2">
          <State enabled={global} />
          <Button
            variant="secondary"
            className="min-h-8 px-3"
            disabled={busy}
            aria-label={global ? t("flags.turnOffLabel", { name: flag.name }) : t("flags.turnOnLabel", { name: flag.name })}
            onClick={() => change(flag.name, { enabled: !global })}
          >
            {global ? t("flags.turnOff") : t("flags.turnOn")}
          </Button>
          {global !== null ? (
            <IconButton
              label={t("flags.clearGlobalLabel", { name: flag.name })}
              disabled={busy}
              onClick={() => change(flag.name, { enabled: null })}
            />
          ) : null}
        </span>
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
                <IconButton
                  label={t("flags.removeWorkspaceLabel", { name: flag.name, workspace: w.workspace_id })}
                  disabled={busy}
                  onClick={() => change(flag.name, { workspace_id: w.workspace_id, enabled: null })}
                />
              </li>
            ))}
          </ul>
        )}
      </Td>
    </tr>
  );
}

export function FlagsPage() {
  const { t } = useTranslation();
  const flags = useLoad(listFlags, "flags");
  const action = useAction();
  const [saved, setSaved] = useState<string | null>(null);

  const change = async (name: string, c: FlagChange) => {
    setSaved(null);
    const result = await action.run((token) => setFlag(token, name, c));
    if (!result) return false;
    setSaved(name);
    flags.reload();
    return true;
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
        {flags.kind === "ok" && flags.data.items.length === 0 ? (
          <EmptyState title={t("flags.emptyTitle")} body={t("flags.emptyBody")} />
        ) : null}
        {flags.kind === "ok" && flags.data.items.length > 0 ? (
          <div className="overflow-x-auto rounded-lg border border-border bg-surface shadow-card">
            <table aria-label={t("flags.tableLabel")} className="w-full text-sm">
              <thead className="border-b border-border bg-surface-muted text-xs font-medium text-muted-foreground">
                <tr>
                  <Th>{t("flags.columns.name")}</Th>
                  <Th>{t("flags.columns.global")}</Th>
                  <Th>{t("flags.columns.workspaces")}</Th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {flags.data.items.map((f) => (
                  <FlagRow key={f.name} flag={f} busy={action.busy} change={(n, c) => void change(n, c)} />
                ))}
              </tbody>
            </table>
          </div>
        ) : null}
        <FlagForm busy={action.busy} onSave={change} />
      </div>
    </>
  );
}
