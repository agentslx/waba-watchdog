"use client";

// In-app pricing: monthly/annual toggle, Plans and prices from @waba/plans (Pro highlighted),
// Agency WABA count. Without a live Subscription a Plan opens the Paddle.js overlay checkout;
// with one, it switches the Subscription (prorated, after a confirmation). The Plan changes
// when Paddle reports the payment by webhook, so after a checkout the billing state is
// re-read a few times. A Discount Code (validated by the backend) or, on annual Plans, the
// founding-member discount goes to Paddle with the checkout. Prices follow the Workspace's
// Regional Band from GET /billing (`price_band`, decided by the backend from the monitored
// Phone Numbers' countries); a Plan the band sells annual-only (no monthly price under $15)
// shows and orders its annual price on the monthly toggle too.
import { type AppLocale, formatCurrency, formatNumber, formatPercent } from "@waba/i18n";
import {
  agencyPrice,
  agencyTiers,
  BILLING_CYCLES,
  type BillingCycle,
  cycleOffered,
  DEFAULT_BAND,
  getPlan,
  type Plan,
  type PlanId,
  planPrice,
  REGIONAL_BANDS,
  type RegionalBandId,
} from "@waba/plans";
import { Button, Callout, Card, cn, Field, Input } from "@waba/ui";
import { Check, CircleAlert, CircleCheck, Globe, Info } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useId, useRef, useState } from "react";
import { ApiError, type ApiErrorCode, authorized, type Billing, changePlan, createCheckout, type PlanOrder } from "@/lib/api";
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

/** Paddle code rule: letters and digits, at most 32. */
const CODE_PATTERN = /^[A-Za-z0-9]{1,32}$/;

/** The band the backend reports; anything unknown pays list prices. */
const bandOf = (billing: Billing | null): RegionalBandId =>
  REGIONAL_BANDS.find((b) => b.id === billing?.price_band)?.id ?? DEFAULT_BAND;

type CodeError = "format" | Extract<ApiErrorCode, `discount_code_${string}`>;

const isCodeError = (code: ApiErrorCode): code is Extract<ApiErrorCode, `discount_code_${string}`> =>
  code.startsWith("discount_code_");

/** Founding-member price: whole cents of the list price less `percentOff`. */
const foundingTotal = (totalUsd: number, percentOff: number) => Math.round(totalUsd * (100 - percentOff)) / 100;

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
  const te = useTranslations("errors");
  const locale = useLocale() as AppLocale;
  const money = useMoney();
  const auth = useAuth();
  const billingState = useBilling();
  const billing = billingState?.status === "ready" ? billingState.billing : null;
  const live = liveSubscription(billing);
  const band = bandOf(billing);
  const tiers = agencyTiers(band);
  const bandPercent = REGIONAL_BANDS.find((b) => b.id === band)!.percentOff;
  /** The cycle a card sells: the toggle's, or annual where the band has no monthly price. */
  const cycleFor = (plan: PlanId): BillingCycle => (plan === "free" || cycleOffered(plan, cycle, band) ? cycle : "annual");

  const [cycle, setCycle] = useState<BillingCycle>(live?.cycle ?? "monthly");
  const [wabasText, setWabasText] = useState(String(live?.plan === "agency" ? live.wabas : tiers.included));
  const [busy, setBusy] = useState<PlanId | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [confirm, setConfirm] = useState<PlanOrder | null>(null);
  const cycleName = useId();
  const wabasId = useId();
  const codeId = useId();
  const [codeOpen, setCodeOpen] = useState(false);
  const [codeText, setCodeText] = useState("");
  const [codeError, setCodeError] = useState<CodeError | null>(null);
  const refreshing = useRef(false);

  // Start from the Subscription's cycle once billing has loaded.
  const liveCycle = live?.cycle;
  useEffect(() => {
    if (liveCycle) setCycle(liveCycle);
  }, [liveCycle]);

  const wabas = Number(wabasText);
  const wabasValid = Number.isInteger(wabas) && wabas >= tiers.included && wabas <= tiers.max;

  const code = codeOpen ? codeText.trim().toUpperCase() : "";
  const founding = billing?.founding_offer;
  // A Discount Code replaces the offer; Plan changes of a live Subscription keep their discount.
  const foundingShown = (c: BillingCycle) => c === "annual" && !live && !code && founding?.available === true;
  const foundingPercent = founding ? formatPercent(locale, founding.percent_off / 100) : "";

  const fail = (e: unknown) => {
    const failure: ApiErrorCode =
      e instanceof ApiError ? e.code : e instanceof CheckoutUnavailable ? "checkout_unavailable" : "generic";
    if (isCodeError(failure)) setCodeError(failure);
    else setNotice({ kind: "error", code: failure });
  };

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

  const order = (plan: PlanId): PlanOrder =>
    plan === "agency" ? { plan, cycle: cycleFor(plan), wabas } : { plan, cycle: cycleFor(plan) };

  const buy = async (plan: PlanId) => {
    setNotice(null);
    if (code && !CODE_PATTERN.test(code)) {
      setCodeError("format");
      return;
    }
    setCodeError(null);
    setBusy(plan);
    try {
      const session = await authorized(auth, (token) =>
        createCheckout(token, { ...order(plan), locale, ...(code ? { discount_code: code } : {}) }),
      );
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
      const updated = await authorized(auth, (token) => changePlan(token, next));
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
      ? live.plan === plan && live.cycle === cycleFor(plan) && (plan !== "agency" || live.wabas === wabas)
      : plan === "free" && billing?.base_plan === "free";

  const cycleLabel: Record<BillingCycle, string> = { monthly: t("monthly"), annual: t("annual") };

  return (
    <div className="space-y-6">
      {notice ? <NoticeCallout notice={notice} /> : null}

      {band !== DEFAULT_BAND ? (
        <div data-testid="regional-band">
          <Callout tone="info" title={t("regionalTitle")} icon={<Globe className="size-5" />}>
            {t("regionalBody", { percent: formatPercent(locale, bandPercent / 100) })}
          </Callout>
        </div>
      ) : null}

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

      {live ? null : (
        <div className="max-w-sm">
          {codeOpen ? (
            <div className="space-y-2">
              <Field
                id={codeId}
                label={t("discountLabel")}
                hint={t("discountHint")}
                error={codeError ? (codeError === "format" ? t("discountFormat") : te(codeError)) : undefined}
              >
                <div className="flex gap-2">
                  <Input
                    id={codeId}
                    value={codeText}
                    autoComplete="off"
                    autoCapitalize="characters"
                    spellCheck={false}
                    maxLength={32}
                    onChange={(e) => {
                      setCodeText(e.target.value);
                      setCodeError(null);
                    }}
                    aria-invalid={codeError !== null}
                    aria-describedby={`${codeId}-hint${codeError ? ` ${codeId}-error` : ""}`}
                  />
                  <Button
                    variant="secondary"
                    onClick={() => {
                      setCodeOpen(false);
                      setCodeText("");
                      setCodeError(null);
                    }}
                  >
                    {t("discountRemove")}
                  </Button>
                </div>
              </Field>
              {founding?.available && CARD_PLANS.some((p) => p !== "free" && cycleFor(p) === "annual") ? (
                <p className="text-xs text-muted-foreground">{t("discountReplacesFounding")}</p>
              ) : null}
            </div>
          ) : (
            <button
              type="button"
              className="text-sm font-medium text-primary underline-offset-4 hover:underline"
              onClick={() => setCodeOpen(true)}
            >
              {t("discountToggle")}
            </button>
          )}
        </div>
      )}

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
          const cardCycle = cycleFor(id);
          const annualOnly = cardCycle !== cycle;
          const price =
            id === "agency" ? agencyPrice(wabasValid ? wabas : tiers.included, cardCycle, band) : planPrice(id, cardCycle, band)!;
          const current = isCurrent(id);
          const discounted =
            foundingShown(cardCycle) && id !== "free" && founding ? foundingTotal(price.totalUsd, founding.percent_off) : null;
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
              {discounted !== null ? (
                <span className="mt-2 self-start rounded-sm bg-success-subtle px-2 py-0.5 text-xs font-medium text-success">
                  {t("foundingBadge")}
                </span>
              ) : null}
              <p className="mt-4 flex flex-wrap items-baseline gap-2">
                <span className="text-3xl font-semibold tabular-nums text-foreground" data-testid={`price-${id}`}>
                  {money(discounted !== null ? Math.round((discounted / 12) * 100) / 100 : price.perMonthUsd)}
                </span>
                {discounted !== null ? (
                  // The billing line below says the regular price in words.
                  <s aria-hidden="true" className="text-base tabular-nums text-muted-foreground" data-testid={`list-price-${id}`}>
                    {money(price.perMonthUsd)}
                  </s>
                ) : null}
                <span className="text-sm text-muted-foreground">{t("perMonth")}</span>
              </p>
              <p className="mt-1 min-h-5 text-xs text-muted-foreground" data-testid={`billing-${id}`}>
                {price.totalUsd === 0
                  ? t("freeForever")
                  : discounted !== null
                    ? t("foundingBilledYearly", { amount: money(discounted), listAmount: money(price.totalUsd) })
                    : cardCycle === "annual"
                      ? t("billedYearly", { amount: money(price.totalUsd) })
                      : t("billedMonthly")}
              </p>
              {annualOnly ? (
                <p className="mt-1 text-xs text-muted-foreground" data-testid={`annual-only-${id}`}>
                  {t("annualOnly")}
                </p>
              ) : null}
              {discounted !== null ? (
                <p className="mt-1 text-xs text-success" data-testid={`founding-${id}`}>
                  {t("foundingNote", { percent: foundingPercent })}
                </p>
              ) : null}

              {id === "agency" ? (
                <div className="mt-4">
                  <Field
                    id={wabasId}
                    label={t("agencyWabas")}
                    hint={t("agencyWabasHint", {
                      included: tiers.included,
                      price: money(tiers.monthlyUsd),
                      bulkPrice: money(tiers.bulkMonthlyUsd),
                      bulkFrom: tiers.bulkFrom,
                    })}
                    error={wabasValid ? undefined : t("agencyWabasInvalid", { min: formatNumber(locale, tiers.included), max: formatNumber(locale, tiers.max) })}
                  >
                    <Input
                      id={wabasId}
                      type="number"
                      inputMode="numeric"
                      min={tiers.included}
                      max={tiers.max}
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
                {[...limitLines(plan, t, money, wabasValid ? wabas : tiers.included), ...plan.features.map((f) => tp(`features.${f}`))].map(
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
