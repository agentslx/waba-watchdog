// Discount Codes (saved in Paddle, the source of truth; the list is billing's local copy)
// and the founding-member offer counter. Codes are private: this page is the only list.
// `?open=new` opens the create form, `?open=<id>` a code (fresh from Paddle) to edit or expire.
import { formatCurrency, formatNumber, formatPercent } from "@saas-template/i18n";
import { Badge, Button, Callout, Card, Field, Input, PageHeader, Select, Spinner } from "@saas-template/ui";
import { CircleCheck, CircleOff, Plus, TicketPercent } from "lucide-react";
import { type FormEvent, useCallback, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { DateTime, Mono } from "@/components/format";
import { DetailList, Drawer, ErrorCallout, ListFrame, Pager, RowButton, Td, Th } from "@/components/list-parts";
import {
  type ApiErrorCode,
  BILLING_CYCLES,
  createDiscount,
  DISCOUNT_CODE,
  DISCOUNT_PLANS,
  type Discount,
  type DiscountInput,
  type DiscountKind,
  type DiscountStatus,
  expireDiscount,
  getDiscount,
  getFounding,
  listDiscounts,
  type PlanCycle,
  setUpFounding,
  updateDiscount,
} from "@/lib/api";
import { useLocale } from "@/lib/locale";
import { useRouter } from "@/lib/router";
import { useCursorList } from "@/lib/use-cursor-list";
import { useDetail } from "@/lib/use-detail";
import { useAction, useLoad } from "@/lib/use-load";

const NEW = "new";
const DESCRIPTION_MAX = 500;
const REGIONS_MAX = 200;

const utcMidnight = (date: string) => Math.floor(Date.parse(`${date}T00:00:00Z`) / 1000);
const utcDate = (seconds: number) => new Date(seconds * 1000).toISOString().slice(0, 10);
const planKey = (p: PlanCycle) => `${p.plan}_${p.cycle}`;
const ALL_PLAN_CYCLES: PlanCycle[] = DISCOUNT_PLANS.flatMap((plan) => BILLING_CYCLES.map((cycle) => ({ plan, cycle })));
const wholeNumber = (text: string, min: number, max = Number.MAX_SAFE_INTEGER) => {
  const n = Number(text);
  return /^\d+$/.test(text.trim()) && n >= min && n <= max ? n : null;
};
/** USD text ("5", "9.50") to cents, or null. */
const cents = (text: string) => {
  const t = text.trim();
  if (!/^\d+(\.\d{1,2})?$/.test(t)) return null;
  const c = Math.round(Number(t) * 100);
  return c >= 1 ? c : null;
};

/** Server error text: `invalid_code` here means the Discount Code format, not a login code. */
function useErrorText() {
  const { t } = useTranslation();
  return (code: ApiErrorCode) => (code === "invalid_code" ? t("discounts.codeInvalid") : t(`errors.${code}`));
}

function DiscountError({ code }: { code: ApiErrorCode }) {
  const text = useErrorText();
  return (
    <Callout tone="danger" role="alert">
      {text(code)}
    </Callout>
  );
}

function StatusBadge({ status }: { status: DiscountStatus }) {
  const { t } = useTranslation();
  return status === "active" ? (
    <Badge tone="success">
      <CircleCheck aria-hidden="true" className="size-3.5" />
      {t("discounts.status.active")}
    </Badge>
  ) : (
    <Badge tone="neutral">
      <CircleOff aria-hidden="true" className="size-3.5" />
      {t(`discounts.status.${status}`)}
    </Badge>
  );
}

function useDiscountText() {
  const { t } = useTranslation();
  const { locale } = useLocale();
  return {
    value: (d: Discount) =>
      t("discounts.valueOff", {
        value:
          d.kind === "percentage"
            ? formatPercent(locale, (d.percent ?? 0) / 100)
            : formatCurrency(locale, (d.amount_cents ?? 0) / 100, d.currency ?? "USD"),
      }),
    plans: (d: Discount) =>
      d.plans.length === 0
        ? t("discounts.allPlans")
        : d.plans
            .map((p) => t("discounts.planCycle", { plan: t(`plan.names.${p.plan}`), cycle: t(`discounts.cycles.${p.cycle}`) }))
            .join(", "),
    uses: (d: Discount) =>
      d.usage_limit === null
        ? t("discounts.usesNoLimit", { used: formatNumber(locale, d.times_used) })
        : t("discounts.usesOf", { used: formatNumber(locale, d.times_used), limit: formatNumber(locale, d.usage_limit) }),
    duration: (d: Discount) =>
      !d.recur
        ? t("discounts.durationOnce")
        : d.recurring_intervals === null
          ? t("discounts.durationForever")
          : t("discounts.durationCount", { count: d.recurring_intervals }),
  };
}

// ---- Founding-member offer ----

function FoundingCard() {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const offer = useLoad(getFounding, "founding");
  const action = useAction();
  const [done, setDone] = useState(false);
  const titleId = useId();

  const setUp = async () => {
    setDone(false);
    if (await action.run((token) => setUpFounding(token, null))) {
      setDone(true);
      offer.reload();
    }
  };

  return (
    <Card className="p-4" aria-labelledby={titleId} role="region">
      <h2 id={titleId} className="text-base font-semibold">
        {t("founding.title")}
      </h2>
      {offer.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
      {offer.kind === "failed" ? <ErrorCallout code={offer.code} onRetry={offer.reload} /> : null}
      {offer.kind === "ok" ? (
        <div className="mt-2 space-y-3 text-sm">
          <p className="text-muted-foreground">
            {t("founding.body", { percent: formatPercent(locale, offer.data.percent_off / 100), limit: formatNumber(locale, offer.data.limit) })}
          </p>
          {done ? (
            <Callout tone="success" role="status" icon={<CircleCheck className="size-4" />}>
              {t("founding.setUpDone")}
            </Callout>
          ) : null}
          {action.error ? <DiscountError code={action.error} /> : null}
          {offer.data.set_up ? (
            <>
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <span className="font-medium text-foreground" data-testid="founding-claimed">
                  {t("founding.claimed", { claimed: formatNumber(locale, offer.data.claimed), limit: formatNumber(locale, offer.data.limit) })}
                </span>
                <span className="text-muted-foreground" data-testid="founding-remaining">
                  {t("founding.remaining", { count: offer.data.remaining })}
                </span>
              </div>
              <div
                role="meter"
                aria-label={t("founding.meterLabel")}
                aria-valuemin={0}
                aria-valuemax={offer.data.limit}
                aria-valuenow={Math.min(offer.data.claimed, offer.data.limit)}
                className="h-2 overflow-hidden rounded-full bg-surface-muted"
              >
                <div
                  className="h-full rounded-full bg-primary"
                  style={{ width: `${Math.min(100, (offer.data.claimed / Math.max(1, offer.data.limit)) * 100)}%` }}
                />
              </div>
              {offer.data.claimed > offer.data.limit ? (
                <p className="text-warning">{t("founding.over", { count: offer.data.claimed - offer.data.limit })}</p>
              ) : null}
              {offer.data.discount_id ? (
                <p className="text-muted-foreground">
                  {t("founding.discountId")}: <Mono>{offer.data.discount_id}</Mono>
                </p>
              ) : null}
            </>
          ) : (
            <div className="flex flex-wrap items-center gap-3">
              <p className="text-foreground">{t("founding.notSetUp")}</p>
              <Button onClick={() => void setUp()} disabled={action.busy} aria-busy={action.busy}>
                {t("founding.setUp")}
              </Button>
            </div>
          )}
        </div>
      ) : null}
    </Card>
  );
}

// ---- Create / edit form ----

type Duration = "once" | "forever" | "repeat";

interface FormState {
  code: string;
  description: string;
  kind: DiscountKind;
  percent: string;
  amount: string;
  plans: string[];
  duration: Duration;
  intervals: string;
  expires: string;
  usageLimit: string;
  regions: string;
  reason: string;
}

function initialState(d: Discount | null): FormState {
  return {
    code: d?.code ?? "",
    description: d?.description ?? "",
    kind: d?.kind ?? "percentage",
    percent: d?.percent != null ? String(d.percent) : "",
    amount: d?.amount_cents != null ? (d.amount_cents / 100).toFixed(2) : "",
    plans: d?.plans.map(planKey) ?? [],
    duration: !d?.recur ? "once" : d.recurring_intervals === null ? "forever" : "repeat",
    intervals: d?.recurring_intervals != null ? String(d.recurring_intervals) : "",
    expires: d?.expires_at != null ? utcDate(d.expires_at) : "",
    usageLimit: d?.usage_limit != null ? String(d.usage_limit) : "",
    regions: d?.regions_note ?? "",
    reason: "",
  };
}

function DiscountForm({
  discount,
  onSaved,
}: {
  /** null = create. */
  discount: Discount | null;
  onSaved(saved: Discount): void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const action = useAction();
  const [form, setForm] = useState<FormState>(() => initialState(discount));
  const [touched, setTouched] = useState(false);
  const set = <K extends keyof FormState>(key: K, value: FormState[K]) => setForm((f) => ({ ...f, [key]: value }));

  const code = form.code.trim().toUpperCase();
  const percent = wholeNumber(form.percent, 1, 100);
  const amount = cents(form.amount);
  const intervals = wholeNumber(form.intervals, 1);
  const usageLimit = form.usageLimit.trim() ? wholeNumber(form.usageLimit, 1) : null;
  const errors = {
    code: DISCOUNT_CODE.test(code) ? undefined : t("discounts.codeInvalid"),
    description: form.description.length > DESCRIPTION_MAX ? t("discounts.descriptionTooLong") : undefined,
    percent: form.kind === "percentage" && percent === null ? t("discounts.percentInvalid") : undefined,
    amount: form.kind === "flat" && amount === null ? t("discounts.amountInvalid") : undefined,
    intervals: form.duration === "repeat" && intervals === null ? t("discounts.intervalsInvalid") : undefined,
    usageLimit: form.usageLimit.trim() && usageLimit === null ? t("discounts.usageLimitInvalid") : undefined,
    regions: form.regions.length > REGIONS_MAX ? t("discounts.regionsTooLong") : undefined,
  };
  const shown = (e: string | undefined) => (touched ? e : undefined);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setTouched(true);
    if (Object.values(errors).some(Boolean)) return;
    const input: DiscountInput = {
      code,
      description: form.description.trim() || null,
      kind: form.kind,
      ...(form.kind === "percentage" ? { percent: percent! } : { amount_cents: amount! }),
      plans: ALL_PLAN_CYCLES.filter((p) => form.plans.includes(planKey(p))),
      expires_at: form.expires ? utcMidnight(form.expires) : null,
      usage_limit: usageLimit,
      recur: form.duration !== "once",
      recurring_intervals: form.duration === "repeat" ? intervals : null,
      regions_note: form.regions.trim() || null,
      reason: form.reason.trim() || null,
    };
    const saved = await action.run((token) => (discount ? updateDiscount(token, discount.id, input) : createDiscount(token, input)));
    if (saved) onSaved(saved);
  };

  const togglePlan = (key: string, on: boolean) =>
    set("plans", on ? [...form.plans, key] : form.plans.filter((p) => p !== key));

  return (
    <form className="space-y-4" onSubmit={(e) => void submit(e)} noValidate>
      {action.error ? <DiscountError code={action.error} /> : null}
      <Field id={`${id}-code`} label={t("discounts.codeLabel")} hint={t("discounts.codeHint")} error={shown(errors.code)}>
        <Input
          id={`${id}-code`}
          value={form.code}
          maxLength={32}
          autoComplete="off"
          spellCheck={false}
          aria-invalid={!!shown(errors.code)}
          onChange={(e) => set("code", e.target.value)}
        />
      </Field>
      <Field id={`${id}-desc`} label={t("discounts.descriptionLabel")} hint={t("discounts.descriptionHint")} error={shown(errors.description)}>
        <Input
          id={`${id}-desc`}
          value={form.description}
          aria-invalid={!!shown(errors.description)}
          onChange={(e) => set("description", e.target.value)}
        />
      </Field>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field id={`${id}-kind`} label={t("discounts.kindLabel")}>
          <Select id={`${id}-kind`} value={form.kind} onChange={(e) => set("kind", e.target.value as DiscountKind)}>
            <option value="percentage">{t("discounts.kindPercentage")}</option>
            <option value="flat">{t("discounts.kindFlat")}</option>
          </Select>
        </Field>
        {form.kind === "percentage" ? (
          <Field id={`${id}-value`} label={t("discounts.percentLabel")} error={shown(errors.percent)}>
            <Input
              id={`${id}-value`}
              inputMode="numeric"
              value={form.percent}
              aria-invalid={!!shown(errors.percent)}
              onChange={(e) => set("percent", e.target.value)}
            />
          </Field>
        ) : (
          <Field id={`${id}-value`} label={t("discounts.amountLabel")} error={shown(errors.amount)}>
            <Input
              id={`${id}-value`}
              inputMode="decimal"
              value={form.amount}
              aria-invalid={!!shown(errors.amount)}
              onChange={(e) => set("amount", e.target.value)}
            />
          </Field>
        )}
      </div>
      <fieldset className="space-y-2">
        <legend className="text-sm font-medium text-foreground">{t("discounts.plansLegend")}</legend>
        <div className="grid gap-2 sm:grid-cols-2">
          {ALL_PLAN_CYCLES.map((p) => {
            const key = planKey(p);
            return (
              <label key={key} className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  className="size-4"
                  checked={form.plans.includes(key)}
                  onChange={(e) => togglePlan(key, e.target.checked)}
                />
                {t("discounts.planCycle", { plan: t(`plan.names.${p.plan}`), cycle: t(`discounts.cycles.${p.cycle}`) })}
              </label>
            );
          })}
        </div>
        <p className="text-xs text-muted-foreground">{t("discounts.plansHint")}</p>
      </fieldset>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field id={`${id}-duration`} label={t("discounts.durationLabel")}>
          <Select id={`${id}-duration`} value={form.duration} onChange={(e) => set("duration", e.target.value as Duration)}>
            <option value="once">{t("discounts.durationOnce")}</option>
            <option value="forever">{t("discounts.durationForever")}</option>
            <option value="repeat">{t("discounts.durationRepeat")}</option>
          </Select>
        </Field>
        {form.duration === "repeat" ? (
          <Field id={`${id}-intervals`} label={t("discounts.intervalsLabel")} error={shown(errors.intervals)}>
            <Input
              id={`${id}-intervals`}
              inputMode="numeric"
              value={form.intervals}
              aria-invalid={!!shown(errors.intervals)}
              onChange={(e) => set("intervals", e.target.value)}
            />
          </Field>
        ) : null}
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field id={`${id}-expires`} label={t("discounts.expiresLabel")} hint={t("discounts.expiresHint")}>
          <Input id={`${id}-expires`} type="date" value={form.expires} onChange={(e) => set("expires", e.target.value)} />
        </Field>
        <Field
          id={`${id}-limit`}
          label={t("discounts.usageLimitLabel")}
          hint={t("discounts.usageLimitHint")}
          error={shown(errors.usageLimit)}
        >
          <Input
            id={`${id}-limit`}
            inputMode="numeric"
            value={form.usageLimit}
            aria-invalid={!!shown(errors.usageLimit)}
            onChange={(e) => set("usageLimit", e.target.value)}
          />
        </Field>
      </div>
      <Field id={`${id}-regions`} label={t("discounts.regionsLabel")} hint={t("discounts.regionsHint")} error={shown(errors.regions)}>
        <Input
          id={`${id}-regions`}
          value={form.regions}
          aria-invalid={!!shown(errors.regions)}
          onChange={(e) => set("regions", e.target.value)}
        />
      </Field>
      <Field id={`${id}-reason`} label={t("discounts.reasonLabel")} hint={t("discounts.reasonHint")}>
        <Input id={`${id}-reason`} value={form.reason} maxLength={500} onChange={(e) => set("reason", e.target.value)} />
      </Field>
      <Button type="submit" disabled={action.busy} aria-busy={action.busy}>
        {discount ? t("discounts.save") : t("discounts.create")}
      </Button>
    </form>
  );
}

// ---- Drawer: one code ----

function ExpireSection({ discount, onExpired }: { discount: Discount; onExpired(d: Discount): void }) {
  const { t } = useTranslation();
  const id = useId();
  const action = useAction();
  const [confirming, setConfirming] = useState(false);
  const [reason, setReason] = useState("");

  const expire = async () => {
    const result = await action.run((token) => expireDiscount(token, discount.id, reason.trim() || null));
    setConfirming(false);
    if (result) onExpired(result);
  };

  return (
    <section aria-labelledby={`${id}-title`} className="space-y-3 border-t border-border pt-4">
      <h3 id={`${id}-title`} className="text-sm font-semibold text-foreground">
        {t("discounts.expireTitle")}
      </h3>
      <p className="text-sm text-muted-foreground">{t("discounts.expireBody")}</p>
      {action.error ? <DiscountError code={action.error} /> : null}
      <Field id={`${id}-reason`} label={t("discounts.reasonLabel")} hint={t("discounts.reasonHint")}>
        <Input id={`${id}-reason`} value={reason} maxLength={500} onChange={(e) => setReason(e.target.value)} />
      </Field>
      {confirming ? (
        <div role="group" aria-labelledby={`${id}-confirm`} className="space-y-2 rounded-md border border-danger bg-danger-subtle p-3">
          <p id={`${id}-confirm`} className="text-sm font-medium text-foreground">
            {t("discounts.expireConfirm", { code: discount.code })}
          </p>
          <div className="flex flex-wrap gap-2">
            <Button onClick={() => void expire()} disabled={action.busy} aria-busy={action.busy}>
              {t("discounts.expireConfirmButton")}
            </Button>
            <Button variant="secondary" onClick={() => setConfirming(false)} disabled={action.busy}>
              {t("discounts.cancel")}
            </Button>
          </div>
        </div>
      ) : (
        <Button variant="secondary" onClick={() => setConfirming(true)}>
          {t("discounts.expire")}
        </Button>
      )}
    </section>
  );
}

function DiscountDetails({ discount }: { discount: Discount }) {
  const { t } = useTranslation();
  const text = useDiscountText();
  return (
    <DetailList
      rows={[
        { label: t("discounts.columns.code"), value: <Mono>{discount.code}</Mono> },
        { label: t("discounts.columns.status"), value: <StatusBadge status={discount.status} /> },
        { label: t("discounts.columns.value"), value: text.value(discount) },
        { label: t("discounts.durationLabel"), value: text.duration(discount) },
        { label: t("discounts.columns.plans"), value: text.plans(discount) },
        { label: t("discounts.columns.uses"), value: text.uses(discount) },
        {
          label: t("discounts.columns.expires"),
          value: discount.expires_at ? <DateTime seconds={discount.expires_at} /> : t("discounts.never"),
        },
        { label: t("discounts.detail.id"), value: <Mono>{discount.id}</Mono> },
        ...(discount.created_by ? [{ label: t("discounts.detail.createdBy"), value: <bdi>{discount.created_by.email}</bdi> }] : []),
        { label: t("discounts.detail.createdAt"), value: <DateTime seconds={discount.created_at} /> },
        { label: t("discounts.detail.updatedAt"), value: <DateTime seconds={discount.updated_at} /> },
      ]}
    />
  );
}

type Saved = { kind: "created" | "saved" | "expired"; code: string } | null;

function DiscountDrawerBody({ id, saved, onChanged }: { id: string; saved: Saved; onChanged(d: Discount, kind: "saved" | "expired"): void }) {
  const { t } = useTranslation();
  const detail = useDetail(getDiscount, id);
  if (detail.kind === "loading") return <Spinner label={t("common.loading")} />;
  if (detail.kind === "failed") return <ErrorCallout code={detail.code} />;
  const d = detail.data;
  return (
    <div className="space-y-6">
      {saved ? (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-4" />}>
          {saved.kind === "created"
            ? t("discounts.created", { code: saved.code })
            : saved.kind === "saved"
              ? t("discounts.saved", { code: saved.code })
              : t("discounts.expiredNotice", { code: saved.code })}
        </Callout>
      ) : null}
      <DiscountDetails discount={d} />
      {d.status === "active" ? (
        <>
          <section className="space-y-3 border-t border-border pt-4">
            <h3 className="text-sm font-semibold text-foreground">{t("discounts.editTitle")}</h3>
            {/* Remount on each saved version so the form shows what Paddle stored. */}
            <DiscountForm key={d.updated_at} discount={d} onSaved={(next) => onChanged(next, "saved")} />
          </section>
          <ExpireSection discount={d} onExpired={(next) => onChanged(next, "expired")} />
        </>
      ) : (
        <p className="text-sm text-muted-foreground">{t("discounts.notActive")}</p>
      )}
    </div>
  );
}

export function DiscountsPage() {
  const { t } = useTranslation();
  const { route, navigate } = useRouter();
  const text = useDiscountText();
  const open = route.params.get("open");
  // Bumped after every write: reloads the list and the open code.
  const [version, setVersion] = useState(0);
  const [saved, setSaved] = useState<Saved>(null);

  const load = useCallback((token: string | null, cursor: string | null) => listDiscounts(token, cursor), []);
  const list = useCursorList(load, `discounts-${version}`);

  const openCode = (next: string | null, notice: Saved = null) => {
    setSaved(notice);
    navigate("discounts", { open: next });
  };
  const changed = (d: Discount, kind: "created" | "saved" | "expired") => {
    setVersion((v) => v + 1);
    openCode(d.id, { kind, code: d.code });
  };

  return (
    <>
      <PageHeader
        title={t("discounts.title")}
        description={t("discounts.description")}
        actions={
          <Button onClick={() => openCode(NEW)}>
            <Plus aria-hidden="true" className="size-4" />
            {t("discounts.new")}
          </Button>
        }
      />
      <div className="space-y-6">
        <FoundingCard />
        <div className="flex justify-end">
          <Pager list={list} />
        </div>
        <ListFrame
          list={list}
          label={t("discounts.tableLabel")}
          empty={{ title: t("discounts.emptyTitle"), body: t("discounts.emptyBody"), searching: false }}
          head={
            <tr>
              <Th>{t("discounts.columns.code")}</Th>
              <Th>{t("discounts.columns.value")}</Th>
              <Th className="hidden md:table-cell">{t("discounts.columns.plans")}</Th>
              <Th>{t("discounts.columns.uses")}</Th>
              <Th className="hidden md:table-cell">{t("discounts.columns.expires")}</Th>
              <Th>{t("discounts.columns.status")}</Th>
            </tr>
          }
        >
          {list.items.map((d) => (
            <tr key={d.id} className="hover:bg-surface-muted">
              <Td>
                <RowButton label={t("discounts.openDetail", { code: d.code })} onClick={() => openCode(d.id)}>
                  <span className="inline-flex items-center gap-2">
                    <TicketPercent aria-hidden="true" className="size-4 shrink-0" />
                    <Mono>{d.code}</Mono>
                  </span>
                </RowButton>
              </Td>
              <Td className="whitespace-nowrap">{text.value(d)}</Td>
              <Td className="hidden max-w-72 md:table-cell">{text.plans(d)}</Td>
              <Td className="whitespace-nowrap tabular-nums">{text.uses(d)}</Td>
              <Td className="hidden text-muted-foreground md:table-cell">
                {d.expires_at ? <DateTime seconds={d.expires_at} /> : t("discounts.never")}
              </Td>
              <Td>
                <StatusBadge status={d.status} />
              </Td>
            </tr>
          ))}
        </ListFrame>
        {list.items.length > 0 ? (
          <p className="flex flex-wrap justify-between gap-2 text-xs text-muted-foreground">
            <span>{t("discounts.shown", { count: list.items.length })}</span>
            <span>{t("common.timesInUtc")}</span>
          </p>
        ) : null}
      </div>
      <Drawer
        title={open === NEW ? t("discounts.newTitle") : t("discounts.detailTitle")}
        open={!!open}
        onClose={() => openCode(null)}
      >
        {open === NEW ? (
          <DiscountForm discount={null} onSaved={(d) => changed(d, "created")} />
        ) : open ? (
          <DiscountDrawerBody key={`${open}-${version}`} id={open} saved={saved} onChanged={changed} />
        ) : null}
      </Drawer>
    </>
  );
}
