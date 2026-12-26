"use client";

// In-app pricing: monthly/annual toggle, Plans and prices from @waba/plans (Pro highlighted),
// Agency WABA count. Without a live Subscription a Plan opens the Paddle.js overlay checkout;
// with one, it switches the Subscription (prorated, after a confirmation). The Plan changes
// when Paddle reports the payment by webhook, so after a checkout the billing state is
// re-read a few times.
import { type AppLocale, formatCurrency, formatNumber } from "@waba/i18n";
import {
  agencyPrice,
  BILLING_CYCLES,
  type BillingCycle,
  getPlan,
  type Plan,
  type PlanId,
  planPrice,
} from "@waba/plans";
import { Button, Callout, Card, cn, Field, Input } from "@waba/ui";
import { Check, CircleAlert, CircleCheck, Info } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useId, useRef, useState } from "react";
import { ApiError, type ApiErrorCode, type Billing, changePlan, createCheckout, type PlanOrder } from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { useBilling } from "@/lib/billing";
import { CheckoutUnavailable, openCheckout } from "@/lib/paddle";
import { contactUrl } from "@/lib/plan-links";
import { ManageBillingButton } from "./manage-billing";

const PAID_PLANS: readonly PlanId[] = ["starter", "pro", "agency"];
const CARD_PLANS: readonly PlanId[] = ["free", ...PAID_PLANS];
/** Re-reads of GET /billing after a payment while the webhook arrives. */
const REFRESH_TRIES = 10;
const REFRESH_EVERY_MS = 2000;

const AGENCY = getPlan("agency");
const TIERS = AGENCY.pricing.kind === "fixed" ? AGENCY.pricing.extraWaba! : null;

type Notice =
  | { kind: "completed" }
  | { kind: "closed" }
  | { kind: "switched"; plan: PlanId }
  | { kind: "error"; code: ApiErrorCode };

const liveSubscription = (billing: Billing | null) =>
  billing?.subscription && ["trialing", "active", "past_due"].includes(billing.subscription.status)
    ? billing.subscription
    : null;

function useMoney() {
  const locale = useLocale();
  // Whole dollars stay whole ($49); monthly equivalents of annual prices keep cents ($40.83).
  return (amount: number) =>
    formatCurrency(locale, amount, "USD", Number.isInteger(amount) ? { maximumFractionDigits: 0 } : undefined);
}

function limitLines(plan: Plan, t: ReturnType<typeof useTranslations<"pricing">>, money: (n: number) => string, wabas: number) {
  const { limits } = plan;
  const lines: string[] = [];
  if (plan.id === "agency") lines.push(t("limitWabas", { count: wabas }));
  else if (typeof limits.wabas === "number") lines.push(t("limitWabas", { count: limits.wabas }));
  if (limits.phoneNumbers === "unlimited") lines.push(t("limitUnlimitedNumbers"));
  else if (typeof limits.phoneNumbers === "number") lines.push(t("limitPhoneNumbers", { count: limits.phoneNumbers }));
  if (typeof limits.monitoredSpendUsd === "number") lines.push(t("limitSpend", { amount: money(limits.monitoredSpendUsd) }));
  if (typeof limits.historyDays === "number") lines.push(t("limitHistoryDays", { count: limits.historyDays }));
  if (typeof limits.llmLintsPerMonth === "number" && limits.llmLintsPerMonth > 0)
    lines.push(t("limitLlmLints", { count: limits.llmLintsPerMonth }));
  if (typeof limits.members === "number") lines.push(t("limitMembers", { count: limits.members }));
  return lines;
}

export function PricingPlans() {
  const t = useTranslations("pricing");
  const tp = useTranslations("plan");
  const locale = useLocale() as AppLocale;
  const money = useMoney();
  const auth = useAuth();
  const billingState = useBilling();
  const billing = billingState?.status === "ready" ? billingState.billing : null;
  const live = liveSubscription(billing);

  const [cycle, setCycle] = useState<BillingCycle>(live?.cycle ?? "monthly");
  const [wabasText, setWabasText] = useState(String(live?.plan === "agency" ? live.wabas : (TIERS?.included ?? 10)));
  const [busy, setBusy] = useState<PlanId | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [confirm, setConfirm] = useState<PlanOrder | null>(null);
  const cycleName = useId();
  const wabasId = useId();
  const refreshing = useRef(false);

  // Start from the Subscription's cycle once billing has loaded.
  const liveCycle = live?.cycle;
  useEffect(() => {
    if (liveCycle) setCycle(liveCycle);
  }, [liveCycle]);

  const wabas = Number(wabasText);
  const wabasValid = TIERS !== null && Number.isInteger(wabas) && wabas >= TIERS.included && wabas <= TIERS.max;

  const token = async () => {
    const value = await auth.getToken();
    if (!value) throw new ApiError(401, "unauthorized");
    return value;
  };

  const fail = (e: unknown) =>
    setNotice({
      kind: "error",
      code: e instanceof ApiError ? e.code : e instanceof CheckoutUnavailable ? "checkout_unavailable" : "generic",
    });

  // After a payment, wait for the webhook to switch the Plan.
  const waitForPlan = async () => {
    if (refreshing.current || !billingState) return;
    refreshing.current = true;
    for (let i = 0; i < REFRESH_TRIES; i++) {
      const next = await billingState.refresh();
      if (liveSubscription(next)) break;
      await new Promise((r) => setTimeout(r, REFRESH_EVERY_MS));
    }
    refreshing.current = false;
  };

  const order = (plan: PlanId): PlanOrder => (plan === "agency" ? { plan, cycle, wabas } : { plan, cycle });

  const buy = async (plan: PlanId) => {
    setBusy(plan);
    setNotice(null);
    try {
      const session = await createCheckout(await token(), { ...order(plan), locale });
      await openCheckout(session, (outcome) => {
        if (outcome === "completed") {
          setNotice({ kind: "completed" });
          void waitForPlan();
        } else if (outcome === "closed") setNotice({ kind: "closed" });
        else setNotice({ kind: "error", code: "generic" });
      });
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  const switchPlan = async (next: PlanOrder) => {
    setBusy(next.plan);
    setNotice(null);
    try {
      const updated = await changePlan(await token(), next);
      billingState?.replace(updated);
      setNotice({ kind: "switched", plan: updated.plan });
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
      setConfirm(null);
    }
  };

  const isCurrent = (plan: PlanId) =>
    live
      ? live.plan === plan && live.cycle === cycle && (plan !== "agency" || live.wabas === wabas)
      : plan === "free" && billing?.base_plan === "free";

  const cycleLabel: Record<BillingCycle, string> = { monthly: t("monthly"), annual: t("annual") };

  return (
    <div className="space-y-6">
      {notice ? <NoticeCallout notice={notice} /> : null}

      <fieldset className="flex flex-col items-start gap-2">
        <legend className="sr-only">{t("cycleLegend")}</legend>
        <div className="inline-flex rounded-lg border border-border bg-surface p-1">
          {BILLING_CYCLES.map((c) => (
            <label
              key={c}
              className={cn(
                "relative flex min-h-10 cursor-pointer items-center gap-2 rounded-md px-4 text-sm font-medium transition-colors",
                "has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-ring",
                cycle === c ? "bg-primary text-on-primary" : "text-muted-foreground hover:text-foreground",
              )}
            >
              <input
                type="radio"
                name={cycleName}
                value={c}
                checked={cycle === c}
                onChange={() => setCycle(c)}
                className="sr-only"
              />
              {cycleLabel[c]}
              {c === "annual" ? (
                <span
                  className={cn(
                    "rounded-sm px-1.5 py-0.5 text-xs",
                    cycle === c ? "bg-on-primary text-primary" : "bg-success-subtle text-success",
                  )}
                >
                  {t("annualBadge")}
                </span>
              ) : null}
            </label>
          ))}
        </div>
      </fieldset>

      {confirm ? (
        <section aria-labelledby={`${cycleName}-confirm`} className="rounded-md border border-info bg-info-subtle p-4 text-sm">
          <h2 id={`${cycleName}-confirm`} className="font-semibold text-foreground">
            {t("confirmTitle", { plan: tp(`names.${confirm.plan}`), cycle: cycleLabel[confirm.cycle] })}
          </h2>
          <p className="mt-1 text-foreground">{t("confirmBody")}</p>
          <div className="mt-3 flex flex-wrap gap-2">
            <Button onClick={() => switchPlan(confirm)} disabled={busy !== null} aria-busy={busy !== null}>
              {t("confirm")}
            </Button>
            <Button variant="secondary" onClick={() => setConfirm(null)} disabled={busy !== null}>
              {t("keepCurrent")}
            </Button>
          </div>
        </section>
      ) : null}

      <ul className="grid gap-4 md:grid-cols-2 xl:grid-cols-4">
        {CARD_PLANS.map((id) => {
          const plan = getPlan(id);
          const price = id === "agency" ? agencyPrice(wabasValid ? wabas : (TIERS?.included ?? 10), cycle) : planPrice(id, cycle)!;
          const current = isCurrent(id);
          const name = tp(`names.${id}`);
          const titleId = `${cycleName}-${id}`;
          return (
            <li
              key={id}
              aria-labelledby={titleId}
              data-plan={id}
              className={cn(
                "relative flex flex-col rounded-lg border bg-surface p-6 shadow-card",
                plan.highlighted ? "border-2 border-primary" : "border-border",
              )}
            >
              {plan.highlighted ? (
                <span className="absolute -top-3 start-6 rounded-sm bg-primary px-2 py-0.5 text-xs font-medium text-on-primary">
                  {t("mostPopular")}
                </span>
              ) : null}
              <h2 id={titleId} className="text-lg font-semibold text-foreground">
                {name}
              </h2>
              <p className="mt-4 flex items-baseline gap-2">
                <span className="text-3xl font-semibold tabular-nums text-foreground" data-testid={`price-${id}`}>
                  {money(price.perMonthUsd)}
                </span>
                <span className="text-sm text-muted-foreground">{t("perMonth")}</span>
              </p>
              <p className="mt-1 min-h-5 text-xs text-muted-foreground" data-testid={`billing-${id}`}>
                {price.totalUsd === 0
                  ? t("freeForever")
                  : cycle === "annual"
                    ? t("billedYearly", { amount: money(price.totalUsd) })
                    : t("billedMonthly")}
              </p>

              {id === "agency" && TIERS ? (
                <div className="mt-4">
                  <Field
                    id={wabasId}
                    label={t("agencyWabas")}
                    hint={t("agencyWabasHint", {
                      included: TIERS.included,
                      price: money(TIERS.monthlyUsd),
                      bulkPrice: money(TIERS.bulkMonthlyUsd),
                      bulkFrom: TIERS.bulkFrom,
                    })}
                    error={wabasValid ? undefined : t("agencyWabasInvalid", { min: formatNumber(locale, TIERS.included), max: formatNumber(locale, TIERS.max) })}
                  >
                    <Input
                      id={wabasId}
                      type="number"
                      inputMode="numeric"
                      min={TIERS.included}
                      max={TIERS.max}
                      step={1}
                      value={wabasText}
                      onChange={(e) => setWabasText(e.target.value)}
                      aria-invalid={!wabasValid}
                      aria-describedby={`${wabasId}-hint${wabasValid ? "" : ` ${wabasId}-error`}`}
                    />
                  </Field>
                </div>
              ) : null}

              <ul className="mt-4 flex-1 space-y-2 text-sm text-foreground">
                {[...limitLines(plan, t, money, wabasValid ? wabas : (TIERS?.included ?? 10)), ...plan.features.map((f) => tp(`features.${f}`))].map(
                  (line) => (
                    <li key={line} className="flex items-start gap-2">
                      <Check aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-success" />
                      <span>{line}</span>
                    </li>
                  ),
                )}
              </ul>

              <div className="mt-6">
                {current ? (
                  <Button variant="secondary" className="w-full" disabled>
                    {t("current")}
                  </Button>
                ) : id === "free" ? (
                  live ? (
                    <div className="space-y-2">
                      <p className="text-xs text-muted-foreground">{t("freeViaPortal")}</p>
                      <ManageBillingButton label={t("manageBilling")} />
                    </div>
                  ) : null
                ) : live ? (
                  <Button
                    variant={plan.highlighted ? "primary" : "secondary"}
                    className="w-full"
                    disabled={busy !== null || (id === "agency" && !wabasValid)}
                    onClick={() => setConfirm(order(id))}
                  >
                    {t("switchTo", { plan: name })}
                  </Button>
                ) : (
                  <Button
                    variant={plan.highlighted ? "primary" : "secondary"}
                    className="w-full"
                    disabled={busy !== null || (id === "agency" && !wabasValid)}
                    aria-busy={busy === id}
                    onClick={() => buy(id)}
                  >
                    {busy === id ? t("opening") : t("choose", { plan: name })}
                  </Button>
                )}
              </div>
            </li>
          );
        })}
      </ul>

      <Card className="flex flex-wrap items-center justify-between gap-4 p-6">
        <div className="min-w-0 flex-1 basis-72">
          <h2 className="text-base font-semibold text-foreground">{t("contactTitle")}</h2>
          <p className="mt-1 text-sm text-muted-foreground">{t("contactBody")}</p>
        </div>
        <a
          href={contactUrl(locale)}
          className="inline-flex min-h-10 items-center rounded-md border border-border-strong bg-surface px-4 text-sm font-medium text-foreground hover:bg-surface-muted"
        >
          {t("contactCta")}
        </a>
      </Card>

      <p className="text-xs text-muted-foreground">{t("taxNote")}</p>
    </div>
  );
}

function NoticeCallout({ notice }: { notice: Notice }) {
  const t = useTranslations("pricing");
  const tp = useTranslations("plan");
  const te = useTranslations("errors");
  switch (notice.kind) {
    case "completed":
      return (
        <Callout tone="success" role="status" title={t("completedTitle")} icon={<CircleCheck className="size-5" />}>
          {t("completedBody")}
        </Callout>
      );
    case "closed":
      return (
        <Callout tone="info" role="status" icon={<Info className="size-5" />}>
          {t("closed")}
        </Callout>
      );
    case "switched":
      return (
        <Callout tone="success" role="status" icon={<CircleCheck className="size-5" />}>
          {t("switched", { plan: tp(`names.${notice.plan}`) })}
        </Callout>
      );
    case "error":
      return (
        <Callout tone="danger" role="alert" icon={<CircleAlert className="size-5" />}>
          {te(notice.code)}
        </Callout>
      );
  }
}
