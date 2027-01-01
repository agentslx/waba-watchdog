"use client";

// Daily Budgets (ticket 32), a card on the settings page: a Workspace Budget
// and one optional Budget per WABA, in the Workspace Currency. `GET /spend/budgets`
// lists them; `PUT /spend/budgets` sets or clears one (`amount_micros: null`).
// Only the Workspace owner may change them (`can_edit`).
import { formatCurrency } from "@waba/i18n";
import { Badge, Button, Callout, Field, Input, SettingsSection, Spinner } from "@waba/ui";
import { CircleAlert, CircleCheck, Lock, Trash2 } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { type FormEvent, useCallback, useEffect, useId, useState } from "react";
import { useAuth } from "@/lib/auth/context";
import {
  authorizedSpend,
  getSpendBudgets,
  microsToAmount,
  SpendApiError,
  setSpendBudget,
  type SpendBudgets,
  type SpendErrorCode,
} from "@/lib/spend-api";

const codeOf = (e: unknown): SpendErrorCode => (e instanceof SpendApiError ? e.code : "generic");

/** Plain major-unit text for the amount input (`123.45`), from integer micros. */
function amountInput(micros: number | null): string {
  if (micros === null) return "";
  const whole = Math.floor(micros / 1_000_000);
  const frac = String(micros % 1_000_000).padStart(6, "0").replace(/0+$/, "");
  return frac ? `${whole}.${frac}` : String(whole);
}

/** Parses a positive decimal amount into integer micros, or null when invalid. */
function parseAmount(text: string): number | null {
  const s = text.trim();
  if (!/^\d+(\.\d{1,6})?$/.test(s)) return null;
  const [whole, frac = ""] = s.split(".");
  const micros = Number(whole) * 1_000_000 + Number((frac + "000000").slice(0, 6));
  if (!Number.isSafeInteger(micros) || micros <= 0) return null;
  return micros;
}

export function BudgetSettings() {
  const t = useTranslations("budgetSettings");
  const te = useTranslations("errors");
  const auth = useAuth();
  const [budgets, setBudgets] = useState<SpendBudgets | null>(null);
  const [error, setError] = useState<SpendErrorCode | null>(null);
  const [disabled, setDisabled] = useState(false);
  const [attempt, setAttempt] = useState(0);

  const load = useCallback(async () => {
    try {
      setBudgets(await authorizedSpend(auth, getSpendBudgets));
      setError(null);
    } catch (e) {
      const code = codeOf(e);
      if (code === "feature_disabled") setDisabled(true);
      else setError(code);
    }
  }, [auth]);

  useEffect(() => {
    if (auth.status !== "signedIn") return;
    void load();
  }, [auth.status, load, attempt]);

  let body;
  if (disabled)
    body = (
      <Callout tone="info" role="status" icon={<CircleAlert className="size-5" />}>
        {t("disabled")}
      </Callout>
    );
  else if (error)
    body = (
      <div className="space-y-3">
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("loadFailed")}>
          {te(error)}
        </Callout>
        <Button variant="secondary" onClick={() => setAttempt((n) => n + 1)}>
          {t("retry")}
        </Button>
      </div>
    );
  else if (!budgets) body = <Spinner label={t("loading")} />;
  else
    body = (
      <div className="space-y-5">
        {budgets.can_edit ? null : (
          <Callout tone="info" role="status" icon={<Lock className="size-5" />}>
            {t("readOnly")}
          </Callout>
        )}
        <ul className="divide-y divide-border">
          <li className="pb-5">
            <BudgetRow
              scope="workspace"
              label={t("workspaceLabel")}
              hint={t("workspaceHint")}
              amountMicros={budgets.workspace_budget_micros}
              currency={budgets.currency}
              canEdit={budgets.can_edit}
              onSaved={(next) => setBudgets(next)}
            />
          </li>
          {budgets.wabas.map((w) => (
            <li key={w.waba_id} className="py-5 last:pb-0">
              <BudgetRow
                scope="waba"
                wabaId={w.waba_id}
                label={t("wabaLabel", { waba: w.name ?? t("wabaFallback", { waba: w.waba_id }) })}
                hint={t("wabaHint")}
                amountMicros={w.budget_micros}
                currency={budgets.currency}
                canEdit={budgets.can_edit}
                onSaved={(next) => setBudgets(next)}
              />
            </li>
          ))}
        </ul>
      </div>
    );

  return (
    <SettingsSection id="budgets" title={t("title")} description={t("description")}>
      {body}
    </SettingsSection>
  );
}

function BudgetRow({
  scope,
  wabaId,
  label,
  hint,
  amountMicros,
  currency,
  canEdit,
  onSaved,
}: {
  scope: "workspace" | "waba";
  wabaId?: string;
  label: string;
  hint: string;
  amountMicros: number | null;
  currency: string;
  canEdit: boolean;
  onSaved(next: SpendBudgets): void;
}) {
  const t = useTranslations("budgetSettings");
  const te = useTranslations("errors");
  const locale = useLocale();
  const auth = useAuth();
  const id = useId();
  const [draft, setDraft] = useState(() => amountInput(amountMicros));
  const [busy, setBusy] = useState<"save" | "clear" | null>(null);
  const [status, setStatus] = useState<"saved" | "cleared" | null>(null);
  const [error, setError] = useState<SpendErrorCode | "invalid_amount" | null>(null);

  useEffect(() => {
    setDraft(amountInput(amountMicros));
  }, [amountMicros]);

  const send = async (amount: number | null, kind: "save" | "clear") => {
    setBusy(kind);
    setStatus(null);
    setError(null);
    try {
      const next = await authorizedSpend(auth, (token) =>
        setSpendBudget(token, {
          scope,
          ...(scope === "waba" ? { waba_id: wabaId ?? null } : {}),
          amount_micros: amount,
        }),
      );
      onSaved(next);
      setStatus(kind === "save" ? "saved" : "cleared");
    } catch (e) {
      setError(codeOf(e));
    } finally {
      setBusy(null);
    }
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const amount = parseAmount(draft);
    if (amount === null) {
      setStatus(null);
      setError("invalid_amount");
      return;
    }
    void send(amount, "save");
  };

  const hintId = `${id}-hint`;
  const current =
    amountMicros === null
      ? t("placeholder")
      : formatCurrency(locale, microsToAmount(amountMicros), currency);
  const errorText =
    error === "invalid_amount" ? te("invalid_budget_amount") : error ? te(error) : undefined;
  const readOnly = !canEdit || busy !== null;
  const hintText = `${hint} ${t("amountHint", { currency })}`;

  return (
    <form onSubmit={submit} noValidate aria-label={label} className="space-y-3">
      <Field
        id={id}
        label={label}
        hint={hintText}
        error={errorText}
      >
        <div className="flex flex-wrap items-center gap-2">
          <Input
            id={id}
            type="text"
            inputMode="decimal"
            value={draft}
            placeholder={t("placeholder")}
            disabled={readOnly}
            aria-describedby={hintId}
            className="max-w-48"
            onChange={(e) => {
              setDraft(e.target.value);
              setStatus(null);
              setError(null);
            }}
          />
          <span className="text-sm text-muted-foreground">{currency}</span>
        </div>
      </Field>
      <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <Badge tone={amountMicros === null ? "neutral" : "info"}>{current}</Badge>
        {amountMicros !== null ? (
          <span>{t("current", { amount: formatCurrency(locale, microsToAmount(amountMicros), currency) })}</span>
        ) : null}
      </div>
      {errorText ? (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />} title={t("saveFailed")}>
          {errorText}
        </Callout>
      ) : null}
      {status ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />}>
          {status === "saved" ? t("saved") : t("cleared")}
        </Callout>
      ) : null}
      {canEdit ? (
        <div className="flex flex-wrap gap-2">
          <Button type="submit" disabled={busy !== null} className="w-full sm:w-auto">
            {busy === "save" ? t("saving") : t("save")}
          </Button>
          {amountMicros !== null ? (
            <Button
              variant="secondary"
              disabled={busy !== null}
              className="w-full sm:w-auto"
              onClick={() => void send(null, "clear")}
            >
              <Trash2 aria-hidden="true" className="size-4" />
              {busy === "clear" ? t("clearing") : t("clear")}
            </Button>
          ) : null}
        </div>
      ) : null}
    </form>
  );
}
