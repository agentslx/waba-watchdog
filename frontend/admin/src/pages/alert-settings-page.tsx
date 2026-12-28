// Alert settings (`alerts` admin routes, ticket 40): the admin defaults of the
// Alert thresholds (Workspaces override them in the app) and the Playbook
// texts per content locale. `?threshold=<key>` changes a threshold,
// `?open=<variant>` edits a Playbook. Keys, rule groups, variants and steps the
// catalog does not know yet are shown as raw data, never as a crash.
import { formatNumber, formatPercent } from "@waba/i18n";
import { Badge, Button, Callout, Field, Input, PageHeader, Select, Spinner } from "@waba/ui";
import { CircleCheck } from "lucide-react";
import { type FormEvent, type ReactNode, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { DateTime, Mono } from "@/components/format";
import { Drawer, ErrorCallout, RowButton, Td, Th } from "@/components/list-parts";
import { PlaybookEditor } from "@/components/playbook-editor";
import { listPlaybooks, listThresholds, setThreshold, type Threshold, type ThresholdValue } from "@/lib/api";
import { useLocale } from "@/lib/locale";
import { useRouter } from "@/lib/router";
import { useAction, useLoad } from "@/lib/use-load";
import { LocaleName, useCatalogText } from "@/components/alert-settings-parts";

const REASON_MAX = 500;
const UNITS_WITH_TEXT = ["minutes", "hours"] as const;

/** Catalog label of a threshold, or its raw key. */
function ThresholdName({ thresholdKey }: { thresholdKey: string }) {
  const text = useCatalogText();
  return <>{text(`alertSettings.thresholds.catalog.${thresholdKey}.label`) ?? <Mono>{thresholdKey}</Mono>}</>;
}

/** Plain-text name (for aria-labels and messages). */
function useThresholdLabel() {
  const text = useCatalogText();
  return (key: string) => text(`alertSettings.thresholds.catalog.${key}.label`) ?? key;
}

/** A number with its unit, formatted for the UI locale. */
function useUnitFormat() {
  const { t } = useTranslation();
  const { locale } = useLocale();
  return (value: number, unit: string | undefined) => {
    if (unit === "percent") return formatPercent(locale, value / 100);
    if (UNITS_WITH_TEXT.some((u) => u === unit)) {
      return t(`alertSettings.thresholds.units.${unit as (typeof UNITS_WITH_TEXT)[number]}`, { count: value });
    }
    return formatNumber(locale, value);
  };
}

function ValueText({ threshold, value }: { threshold: Threshold; value: ThresholdValue }) {
  const { t } = useTranslation();
  const text = useCatalogText();
  const unitFormat = useUnitFormat();
  if (threshold.kind === "bool" && typeof value === "boolean") {
    return <>{value ? t("alertSettings.thresholds.on") : t("alertSettings.thresholds.off")}</>;
  }
  if (threshold.kind === "choice" && typeof value === "string") {
    return <>{text(`alertSettings.thresholds.options.${threshold.key}.${value}`) ?? <Mono>{value}</Mono>}</>;
  }
  if (threshold.kind === "int" && typeof value === "number") {
    return <span className="tabular-nums">{unitFormat(value, threshold.unit)}</span>;
  }
  return <Mono>{JSON.stringify(value)}</Mono>;
}

const EDITABLE_KINDS = ["bool", "int", "choice"];

function ThresholdForm({ threshold, onSaved }: { threshold: Threshold; onSaved(t: Threshold, cleared: boolean): void }) {
  const { t } = useTranslation();
  const id = useId();
  const text = useCatalogText();
  const unitFormat = useUnitFormat();
  const action = useAction();
  const [boolValue, setBoolValue] = useState(threshold.value === true);
  const [choice, setChoice] = useState(String(threshold.value));
  const [number, setNumber] = useState(typeof threshold.value === "number" ? String(threshold.value) : "");
  const [reason, setReason] = useState("");
  const [touched, setTouched] = useState(false);

  const min = threshold.min ?? 0;
  const max = threshold.max ?? Number.MAX_SAFE_INTEGER;
  const parsed = /^-?\d+$/.test(number.trim()) ? Number(number.trim()) : NaN;
  const numberError =
    threshold.kind === "int" && !(parsed >= min && parsed <= max)
      ? t("alertSettings.thresholds.invalidNumber", { min: unitFormat(min, threshold.unit), max: unitFormat(max, threshold.unit) })
      : undefined;
  const reasonError = !reason.trim() ? t("alertSettings.thresholds.reasonRequired") : undefined;

  const send = async (value: ThresholdValue | null) => {
    setTouched(true);
    if (reasonError || (value !== null && numberError)) return;
    const result = await action.run((token) => setThreshold(token, threshold.key, value, reason.trim()));
    if (result) onSaved(result.threshold, value === null);
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    void send(threshold.kind === "bool" ? boolValue : threshold.kind === "int" ? parsed : choice);
  };

  const description = text(`alertSettings.thresholds.catalog.${threshold.key}.description`);
  const label = text(`alertSettings.thresholds.catalog.${threshold.key}.label`) ?? threshold.key;

  return (
    <form className="space-y-4" onSubmit={submit} noValidate>
      {action.error ? <ErrorCallout code={action.error} /> : null}
      <div className="space-y-1 text-sm">
        <p className="font-medium">
          <ThresholdName thresholdKey={threshold.key} />
        </p>
        {description ? <p className="text-muted-foreground">{description}</p> : null}
        <p className="flex flex-wrap gap-1 text-muted-foreground">
          <span>{t("alertSettings.thresholds.builtInLabel")}</span>
          <ValueText threshold={threshold} value={threshold.code_default} />
        </p>
      </div>
      {threshold.kind === "bool" ? (
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" className="size-4" checked={boolValue} onChange={(e) => setBoolValue(e.target.checked)} />
          {t("alertSettings.thresholds.boolLabel", { name: label })}
        </label>
      ) : null}
      {threshold.kind === "choice" ? (
        <Field id={`${id}-choice`} label={t("alertSettings.thresholds.valueLabel")}>
          <Select id={`${id}-choice`} value={choice} onChange={(e) => setChoice(e.target.value)}>
            {(threshold.options ?? []).map((o) => (
              <option key={o} value={o}>
                {text(`alertSettings.thresholds.options.${threshold.key}.${o}`) ?? o}
              </option>
            ))}
          </Select>
        </Field>
      ) : null}
      {threshold.kind === "int" ? (
        <Field
          id={`${id}-number`}
          label={t("alertSettings.thresholds.valueLabel")}
          hint={t("alertSettings.thresholds.range", { min: unitFormat(min, threshold.unit), max: unitFormat(max, threshold.unit) })}
          error={touched ? numberError : undefined}
        >
          <Input
            id={`${id}-number`}
            type="number"
            inputMode="numeric"
            min={threshold.min}
            max={threshold.max}
            step={1}
            value={number}
            aria-invalid={touched && !!numberError}
            onChange={(e) => setNumber(e.target.value)}
          />
        </Field>
      ) : null}
      <Field
        id={`${id}-reason`}
        label={t("alertSettings.thresholds.reasonLabel")}
        hint={t("alertSettings.thresholds.reasonHint")}
        error={touched ? reasonError : undefined}
      >
        <Input
          id={`${id}-reason`}
          value={reason}
          maxLength={REASON_MAX}
          aria-invalid={touched && !!reasonError}
          onChange={(e) => setReason(e.target.value)}
        />
      </Field>
      <div className="flex flex-wrap items-center gap-3">
        <Button type="submit" disabled={action.busy}>
          {t("alertSettings.thresholds.save")}
        </Button>
        {threshold.admin ? (
          <Button variant="secondary" disabled={action.busy} onClick={() => void send(null)}>
            {t("alertSettings.thresholds.clear")}
          </Button>
        ) : null}
      </div>
      {threshold.admin ? <p className="text-xs text-muted-foreground">{t("alertSettings.thresholds.clearHint")}</p> : null}
    </form>
  );
}

function SetBy({ email, seconds }: { email: string; seconds: number }) {
  return (
    <span className="flex flex-col text-xs text-muted-foreground">
      <bdi>{email}</bdi>
      <DateTime seconds={seconds} />
    </span>
  );
}

function ThresholdRow({ threshold, onChange }: { threshold: Threshold; onChange(): void }) {
  const { t } = useTranslation();
  const text = useCatalogText();
  const labelOf = useThresholdLabel();
  const description = text(`alertSettings.thresholds.catalog.${threshold.key}.description`);
  return (
    <tr className="align-top hover:bg-surface-muted">
      <Td>
        <div className="max-w-sm space-y-1 py-2">
          <p className="font-medium">
            <ThresholdName thresholdKey={threshold.key} />
          </p>
          {description ? <p className="text-muted-foreground">{description}</p> : null}
        </div>
      </Td>
      <Td>{text(`alertSettings.thresholds.rules.${threshold.rule}`) ?? <Mono>{threshold.rule}</Mono>}</Td>
      <Td>
        <ValueText threshold={threshold} value={threshold.code_default} />
      </Td>
      <Td>
        {threshold.admin ? (
          <div className="space-y-1 py-2">
            <ValueText threshold={threshold} value={threshold.admin.value} />
            <SetBy email={threshold.admin.updated_by.email} seconds={threshold.admin.updated_at} />
          </div>
        ) : (
          <span className="text-muted-foreground">{t("alertSettings.thresholds.notSet")}</span>
        )}
      </Td>
      <Td>
        <span className="flex flex-wrap items-center gap-2 py-2">
          <ValueText threshold={threshold} value={threshold.value} />
          <Badge tone={threshold.source === "admin" ? "info" : "neutral"}>
            {threshold.source === "admin" ? t("alertSettings.thresholds.sourceAdmin") : t("alertSettings.thresholds.sourceCode")}
          </Badge>
        </span>
      </Td>
      <Td>
        {EDITABLE_KINDS.includes(threshold.kind) ? (
          <Button
            variant="secondary"
            className="min-h-8 px-3"
            aria-label={t("alertSettings.thresholds.changeLabel", { name: labelOf(threshold.key) })}
            onClick={onChange}
          >
            {t("alertSettings.thresholds.change")}
          </Button>
        ) : null}
      </Td>
    </tr>
  );
}

function Section({ id, title, description, children }: { id: string; title: string; description: string; children: ReactNode }) {
  return (
    <section aria-labelledby={id} className="space-y-3">
      <div>
        <h2 id={id} className="text-base font-semibold">
          {title}
        </h2>
        <p className="text-sm text-muted-foreground">{description}</p>
      </div>
      {children}
    </section>
  );
}

function ThresholdsSection() {
  const { t } = useTranslation();
  const headingId = useId();
  const labelOf = useThresholdLabel();
  const { route, navigate } = useRouter();
  const open = route.params.get("threshold");
  const thresholds = useLoad(listThresholds, "alert-thresholds");
  const [updated, setUpdated] = useState<Record<string, Threshold>>({});
  const [notice, setNotice] = useState<string | null>(null);

  const go = (threshold: string | null) => navigate("alert-settings", { threshold });
  const items = thresholds.kind === "ok" ? thresholds.data.items.map((x) => updated[x.key] ?? x) : [];
  const openItem = open ? items.find((x) => x.key === open && EDITABLE_KINDS.includes(x.kind)) : undefined;

  return (
    <Section id={headingId} title={t("alertSettings.thresholds.title")} description={t("alertSettings.thresholds.description")}>
      {notice ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-4" />}>
          {notice}
        </Callout>
      ) : null}
      {thresholds.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
      {thresholds.kind === "failed" ? <ErrorCallout code={thresholds.code} onRetry={thresholds.reload} /> : null}
      {thresholds.kind === "ok" ? (
        <div className="overflow-x-auto rounded-lg border border-border bg-surface shadow-card">
          <table aria-label={t("alertSettings.thresholds.tableLabel")} className="w-full text-sm">
            <thead className="border-b border-border bg-surface-muted text-xs font-medium text-muted-foreground">
              <tr>
                <Th>{t("alertSettings.thresholds.columns.threshold")}</Th>
                <Th>{t("alertSettings.thresholds.columns.rule")}</Th>
                <Th>{t("alertSettings.thresholds.columns.codeDefault")}</Th>
                <Th>{t("alertSettings.thresholds.columns.adminDefault")}</Th>
                <Th>{t("alertSettings.thresholds.columns.value")}</Th>
                {/* `relative`: the sr-only text stays inside the scroll box (no page overflow). */}
                <Th className="relative">
                  <span className="sr-only">{t("alertSettings.thresholds.change")}</span>
                </Th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {items.map((x) => (
                <ThresholdRow
                  key={x.key}
                  threshold={x}
                  onChange={() => {
                    setNotice(null);
                    go(x.key);
                  }}
                />
              ))}
            </tbody>
          </table>
        </div>
      ) : null}
      <Drawer title={t("alertSettings.thresholds.drawerTitle")} open={!!openItem} onClose={() => go(null)}>
        {openItem ? (
          <ThresholdForm
            key={`${openItem.key}-${openItem.admin?.updated_at ?? 0}`}
            threshold={openItem}
            onSaved={(saved, cleared) => {
              setUpdated((u) => ({ ...u, [saved.key]: saved }));
              const name = labelOf(saved.key);
              setNotice(cleared ? t("alertSettings.thresholds.cleared", { name }) : t("alertSettings.thresholds.saved", { name }));
              go(null);
            }}
          />
        ) : null}
      </Drawer>
    </Section>
  );
}

function PlaybooksSection() {
  const { t } = useTranslation();
  const headingId = useId();
  const text = useCatalogText();
  const { route, navigate } = useRouter();
  const open = route.params.get("open");
  const [version, setVersion] = useState(0);
  const playbooks = useLoad(listPlaybooks, `alert-playbooks:${version}`);

  const go = (variant: string | null) => navigate("alert-settings", { open: variant });
  const variantName = (v: string) => text(`alertSettings.playbooks.variants.${v}`) ?? v;

  return (
    <Section id={headingId} title={t("alertSettings.playbooks.title")} description={t("alertSettings.playbooks.description")}>
      {playbooks.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
      {playbooks.kind === "failed" ? <ErrorCallout code={playbooks.code} onRetry={playbooks.reload} /> : null}
      {playbooks.kind === "ok" ? (
        <div className="overflow-x-auto rounded-lg border border-border bg-surface shadow-card">
          <table aria-label={t("alertSettings.playbooks.tableLabel")} className="w-full text-sm">
            <thead className="border-b border-border bg-surface-muted text-xs font-medium text-muted-foreground">
              <tr>
                <Th>{t("alertSettings.playbooks.columns.variant")}</Th>
                <Th>{t("alertSettings.playbooks.columns.alertType")}</Th>
                <Th>{t("alertSettings.playbooks.columns.version")}</Th>
                <Th>{t("alertSettings.playbooks.columns.customized")}</Th>
                <Th>{t("alertSettings.playbooks.columns.updated")}</Th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {[...playbooks.data.items]
                .sort((a, b) => a.alert_type.localeCompare(b.alert_type))
                .map((p) => (
                  <tr key={p.variant} className="align-top hover:bg-surface-muted">
                    <Td>
                      <RowButton label={t("alertSettings.playbooks.openLabel", { name: variantName(p.variant) })} onClick={() => go(p.variant)}>
                        {text(`alertSettings.playbooks.variants.${p.variant}`) ?? <Mono>{p.variant}</Mono>}
                      </RowButton>
                    </Td>
                    <Td>{text(`alertSettings.playbooks.alertTypes.${p.alert_type}`) ?? <Mono>{p.alert_type}</Mono>}</Td>
                    <Td className="tabular-nums">
                      {p.version === null ? (
                        <span className="text-muted-foreground">{t("alertSettings.playbooks.builtIn")}</span>
                      ) : (
                        t("alertSettings.playbooks.version", { version: p.version })
                      )}
                    </Td>
                    <Td>
                      {p.customized_locales.length === 0 ? (
                        <span className="text-muted-foreground">{t("alertSettings.playbooks.noneCustomized")}</span>
                      ) : (
                        <ul className="flex flex-wrap gap-1 py-2">
                          {p.customized_locales.map((l) => (
                            <li key={l}>
                              <Badge tone="info">
                                <LocaleName tag={l} />
                              </Badge>
                            </li>
                          ))}
                        </ul>
                      )}
                    </Td>
                    <Td>
                      {p.updated_by && p.updated_at ? (
                        <SetBy email={p.updated_by.email} seconds={p.updated_at} />
                      ) : (
                        <span className="text-muted-foreground">{t("alertSettings.playbooks.neverEdited")}</span>
                      )}
                    </Td>
                  </tr>
                ))}
            </tbody>
          </table>
        </div>
      ) : null}
      <Drawer
        title={open ? t("alertSettings.playbooks.drawerTitle", { name: variantName(open) }) : ""}
        open={!!open}
        onClose={() => go(null)}
      >
        {open ? <PlaybookEditor key={open} variant={open} onSaved={() => setVersion((v) => v + 1)} /> : null}
      </Drawer>
    </Section>
  );
}

export function AlertSettingsPage() {
  const { t } = useTranslation();
  return (
    <>
      <PageHeader title={t("alertSettings.title")} description={t("alertSettings.description")} />
      <div className="space-y-10">
        <ThresholdsSection />
        <PlaybooksSection />
      </div>
    </>
  );
}
