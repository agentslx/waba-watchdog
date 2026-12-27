// Workspace drawer: Plan, Entitlements and admin overrides (billing admin
// routes), plus the Workspace's recent audit entries.
import { formatNumber } from "@saas-template/i18n";
import { Badge, Button, Callout, Field, Input, Select, Spinner } from "@saas-template/ui";
import { CircleCheck, CircleMinus, PenLine } from "lucide-react";
import { type FormEvent, useCallback, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  FEATURE_IDS,
  getPlan,
  LIMIT_NAMES,
  type LimitName,
  type LimitValue,
  listAudit,
  type Override,
  type OverrideChange,
  PLAN_IDS,
  type PlanId,
  type PlanView,
  setOverride,
} from "@/lib/api";
import { useLocale } from "@/lib/locale";
import { useAction, useLoad } from "@/lib/use-load";
import { ActionName, ActorName, AuditChange } from "./audit-parts";
import { DateTime, Mono, useUtcDateTime } from "./format";
import { DetailList, ErrorCallout } from "./list-parts";

function PlanName({ plan }: { plan: PlanId }) {
  const { t } = useTranslation();
  return <>{t(`plan.names.${plan}`)}</>;
}

function useLimitText() {
  const { t } = useTranslation();
  const { locale } = useLocale();
  return (v: LimitValue) => (v === "unlimited" ? t("plan.unlimited") : v === "custom" ? t("plan.custom") : formatNumber(locale, v));
}

function OverrideBadge() {
  const { t } = useTranslation();
  return (
    <Badge tone="info">
      <PenLine aria-hidden="true" className="size-3.5" />
      {t("plan.overridden")}
    </Badge>
  );
}

function TargetName({ target }: { target: string }) {
  const { t } = useTranslation();
  if (target === "plan") return <>{t("plan.targetPlan")}</>;
  const limit = target.startsWith("limit.") ? (target.slice(6) as LimitName) : null;
  if (limit && (LIMIT_NAMES as readonly string[]).includes(limit)) return <>{t(`plan.limits.${limit}`)}</>;
  return <Mono>{target.replace(/^feature\./, "")}</Mono>;
}

function OverrideValueText({ o }: { o: Override }) {
  const { t } = useTranslation();
  const limitText = useLimitText();
  if (o.target === "plan") return <PlanName plan={o.value as PlanId} />;
  if (typeof o.value === "boolean") return <>{o.value ? t("plan.featureOn") : t("plan.featureOff")}</>;
  return <>{limitText(o.value as LimitValue)}</>;
}

function Entitlements({ view }: { view: PlanView }) {
  const { t } = useTranslation();
  const limitText = useLimitText();
  const overridden = new Set(view.overrides.map((o) => o.target));
  const features = new Set(view.entitlements.features);
  const planFeatures = new Set(view.plan_entitlements.features);
  return (
    <div className="grid gap-4 sm:grid-cols-2">
      <div className="space-y-2">
        <h4 className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">{t("plan.limitsTitle")}</h4>
        <ul className="space-y-1 text-sm">
          {LIMIT_NAMES.map((l) => (
            <li key={l} className="flex flex-wrap items-center justify-between gap-2">
              <span>{t(`plan.limits.${l}`)}</span>
              <span className="flex items-center gap-2 tabular-nums">
                {overridden.has(`limit.${l}`) ? <OverrideBadge /> : null}
                <span className="font-medium">{limitText(view.entitlements.limits[l])}</span>
              </span>
            </li>
          ))}
        </ul>
      </div>
      <div className="space-y-2">
        <h4 className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">{t("plan.featuresTitle")}</h4>
        <ul className="space-y-1 text-sm">
          {FEATURE_IDS.map((f) => (
            <li key={f} className="flex flex-wrap items-center justify-between gap-2">
              <Mono>{f}</Mono>
              <span className="flex items-center gap-2">
                {overridden.has(`feature.${f}`) || features.has(f) !== planFeatures.has(f) ? <OverrideBadge /> : null}
                {features.has(f) ? (
                  <span className="inline-flex items-center gap-1 text-success">
                    <CircleCheck aria-hidden="true" className="size-3.5" />
                    {t("plan.included")}
                  </span>
                ) : (
                  <span className="inline-flex items-center gap-1 text-muted-foreground">
                    <CircleMinus aria-hidden="true" className="size-3.5" />
                    {t("plan.notIncluded")}
                  </span>
                )}
              </span>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

type Kind = "plan" | "limit" | "feature";
const kindOf = (target: string): Kind => (target === "plan" ? "plan" : target.startsWith("limit.") ? "limit" : "feature");

/** `YYYY-MM-DD` (date input) -> Unix seconds at 00:00 UTC. */
const utcMidnight = (date: string) => Math.floor(Date.parse(`${date}T00:00:00Z`) / 1000);

function OverrideForm({
  busy,
  reason,
  setReason,
  onApply,
}: {
  busy: boolean;
  reason: string;
  setReason(r: string): void;
  onApply(change: OverrideChange): Promise<boolean>;
}) {
  const { t } = useTranslation();
  const id = useId();
  const [target, setTarget] = useState("plan");
  const [plan, setPlan] = useState<PlanId>("pro");
  const [limit, setLimit] = useState("");
  const [unlimited, setUnlimited] = useState(false);
  const [feature, setFeature] = useState<"on" | "off">("on");
  const [expires, setExpires] = useState("");
  const [touched, setTouched] = useState(false);

  const kind = kindOf(target);
  const limitOk = unlimited || /^\d+$/.test(limit.trim());
  const reasonError = touched && !reason.trim() ? t("errors.reason_required") : undefined;
  const limitError = touched && kind === "limit" && !limitOk ? t("plan.valueInvalid") : undefined;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setTouched(true);
    if (!reason.trim() || (kind === "limit" && !limitOk)) return;
    const value = kind === "plan" ? plan : kind === "feature" ? feature === "on" : unlimited ? "unlimited" : Number(limit.trim());
    const ok = await onApply({ target, value, reason: reason.trim(), expires_at: expires ? utcMidnight(expires) : null });
    if (ok) {
      setTouched(false);
      setExpires("");
    }
  };

  return (
    <form className="space-y-4" noValidate onSubmit={(e) => void submit(e)}>
      <h4 className="text-sm font-semibold">{t("plan.formTitle")}</h4>
      <Field id={`${id}-target`} label={t("plan.targetLabel")}>
        <Select id={`${id}-target`} value={target} onChange={(e) => setTarget(e.target.value)}>
          <option value="plan">{t("plan.targetPlan")}</option>
          <optgroup label={t("plan.targetGroupLimits")}>
            {LIMIT_NAMES.map((l) => (
              <option key={l} value={`limit.${l}`}>
                {t(`plan.limits.${l}`)}
              </option>
            ))}
          </optgroup>
          <optgroup label={t("plan.targetGroupFeatures")}>
            {FEATURE_IDS.map((f) => (
              <option key={f} value={`feature.${f}`}>
                {f}
              </option>
            ))}
          </optgroup>
        </Select>
      </Field>
      {kind === "plan" ? (
        <Field id={`${id}-value`} label={t("plan.valueLabel")}>
          <Select id={`${id}-value`} value={plan} onChange={(e) => setPlan(e.target.value as PlanId)}>
            {PLAN_IDS.map((p) => (
              <option key={p} value={p}>
                {t(`plan.names.${p}`)}
              </option>
            ))}
          </Select>
        </Field>
      ) : null}
      {kind === "limit" ? (
        <div className="space-y-2">
          <Field id={`${id}-value`} label={t("plan.valueLabel")} error={limitError}>
            <Input
              id={`${id}-value`}
              inputMode="numeric"
              value={limit}
              disabled={unlimited}
              aria-invalid={!!limitError}
              onChange={(e) => setLimit(e.target.value)}
            />
          </Field>
          <label className="flex items-center gap-2 text-sm">
            <input type="checkbox" className="size-4" checked={unlimited} onChange={(e) => setUnlimited(e.target.checked)} />
            {t("plan.unlimitedLabel")}
          </label>
        </div>
      ) : null}
      {kind === "feature" ? (
        <Field id={`${id}-value`} label={t("plan.valueLabel")}>
          <Select id={`${id}-value`} value={feature} onChange={(e) => setFeature(e.target.value as "on" | "off")}>
            <option value="on">{t("plan.featureOn")}</option>
            <option value="off">{t("plan.featureOff")}</option>
          </Select>
        </Field>
      ) : null}
      <Field id={`${id}-expires`} label={t("plan.expiresLabel")} hint={t("plan.expiresHint")}>
        <Input id={`${id}-expires`} type="date" value={expires} onChange={(e) => setExpires(e.target.value)} />
      </Field>
      <Field id={`${id}-reason`} label={t("plan.reasonLabel")} hint={t("plan.reasonHint")} error={reasonError}>
        <Input
          id={`${id}-reason`}
          value={reason}
          maxLength={500}
          aria-invalid={!!reasonError}
          onChange={(e) => setReason(e.target.value)}
        />
      </Field>
      <Button type="submit" disabled={busy}>
        {t("plan.submit")}
      </Button>
    </form>
  );
}

function History({ workspaceId, version }: { workspaceId: string; version: number }) {
  const { t } = useTranslation();
  const load = useCallback((token: string | null) => listAudit(token, { workspace_id: workspaceId, limit: 10 }), [workspaceId]);
  const history = useLoad(load, `${workspaceId}:${version}`);
  return (
    <section className="space-y-2">
      <h3 className="text-sm font-semibold text-foreground">{t("plan.historyTitle")}</h3>
      {history.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
      {history.kind === "failed" ? <ErrorCallout code={history.code} onRetry={history.reload} /> : null}
      {history.kind === "ok" && history.data.items.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t("plan.historyEmpty")}</p>
      ) : null}
      {history.kind === "ok" && history.data.items.length > 0 ? (
        <ul aria-label={t("plan.historyTitle")} className="divide-y divide-border rounded-md border border-border text-sm">
          {history.data.items.map((e) => (
            <li key={e.id} className="space-y-1 px-3 py-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-medium">
                  <ActionName action={e.action} /> <Mono>{e.target}</Mono>
                </span>
                <span className="text-xs text-muted-foreground">
                  <DateTime seconds={e.at} />
                </span>
              </div>
              <AuditChange entry={e} />
              <p className="text-xs text-muted-foreground">
                <ActorName actor={e.actor} />
                {e.reason ? <> · {e.reason}</> : null}
              </p>
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}

export function PlanSection({ workspaceId }: { workspaceId: string }) {
  const { t } = useTranslation();
  const format = useUtcDateTime();
  const [version, setVersion] = useState(0);
  const load = useCallback((token: string | null) => getPlan(token, workspaceId), [workspaceId]);
  const loaded = useLoad(load, workspaceId);
  const [view, setView] = useState<PlanView | null>(null);
  const action = useAction();
  const [reason, setReason] = useState("");
  const [notice, setNotice] = useState<"saved" | "removed" | "needsReason" | null>(null);

  const current = view?.workspace_id === workspaceId ? view : loaded.kind === "ok" ? loaded.data : null;

  const apply = async (change: OverrideChange, done: "saved" | "removed") => {
    setNotice(null);
    const next = await action.run((token) => setOverride(token, workspaceId, change));
    if (!next) return false;
    setView(next);
    setNotice(done);
    setReason("");
    setVersion((v) => v + 1);
    return true;
  };

  const remove = (o: Override) => {
    if (!reason.trim()) {
      setNotice("needsReason");
      return;
    }
    void apply({ target: o.target, value: null, reason: reason.trim() }, "removed");
  };

  return (
    <>
      <section className="space-y-4">
        <h3 className="text-sm font-semibold text-foreground">{t("plan.title")}</h3>
        {!current && loaded.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
        {!current && loaded.kind === "failed" ? (
          loaded.code === "not_found" ? (
            <p className="text-sm text-muted-foreground">{t("plan.noPlan")}</p>
          ) : (
            <ErrorCallout code={loaded.code} onRetry={loaded.reload} />
          )
        ) : null}
        {current ? (
          <>
            <DetailList
              rows={[
                {
                  label: t("plan.plan"),
                  value: (
                    <span className="inline-flex items-center gap-2">
                      <PlanName plan={current.plan} />
                      {current.overrides.some((o) => o.target === "plan") ? <OverrideBadge /> : null}
                    </span>
                  ),
                },
                { label: t("plan.basePlan"), value: <PlanName plan={current.base_plan} /> },
                {
                  label: t("plan.trial"),
                  value: current.trial
                    ? t("plan.trialRunning", { days: current.trial.days_left, date: format(current.trial.ends_at) })
                    : t("plan.noTrial"),
                },
              ]}
            />
            <Entitlements view={current} />
            <div className="space-y-2">
              <h4 className="text-sm font-semibold">{t("plan.overridesTitle")}</h4>
              {current.overrides.length === 0 ? (
                <p className="text-sm text-muted-foreground">{t("plan.noOverrides")}</p>
              ) : (
                <ul aria-label={t("plan.overridesTitle")} className="divide-y divide-border rounded-md border border-border text-sm">
                  {current.overrides.map((o) => (
                    <li key={o.target} className="flex flex-wrap items-start justify-between gap-2 px-3 py-2">
                      <div className="min-w-0 space-y-0.5">
                        <p className="font-medium">
                          <TargetName target={o.target} />: <OverrideValueText o={o} />
                        </p>
                        <p className="[overflow-wrap:anywhere] text-muted-foreground">{o.reason}</p>
                        <p className="text-xs text-muted-foreground">
                          {t("plan.setBy", { email: o.set_by.email || o.set_by.id, date: format(o.set_at) })}
                          {" · "}
                          {o.expires_at ? t("plan.expires", { date: format(o.expires_at) }) : t("plan.noExpiry")}
                        </p>
                      </div>
                      <Button
                        variant="secondary"
                        className="min-h-8 px-3"
                        disabled={action.busy}
                        aria-label={t("plan.removeLabel", { target: o.target })}
                        onClick={() => remove(o)}
                      >
                        {t("plan.remove")}
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
            {notice === "needsReason" ? <Callout tone="warning" role="alert">{t("plan.removeNeedsReason")}</Callout> : null}
            {notice === "saved" || notice === "removed" ? (
              <Callout tone="success" role="status" icon={<CircleCheck className="size-4" />}>
                {notice === "saved" ? t("plan.saved") : t("plan.removed")}
              </Callout>
            ) : null}
            {action.error ? <ErrorCallout code={action.error} /> : null}
            <OverrideForm busy={action.busy} reason={reason} setReason={setReason} onApply={(c) => apply(c, "saved")} />
          </>
        ) : null}
      </section>
      <History workspaceId={workspaceId} version={version} />
    </>
  );
}
