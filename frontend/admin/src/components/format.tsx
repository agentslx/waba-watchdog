import { formatDateTime, LOCALE_INFO } from "@saas-template/i18n";
import { Badge } from "@saas-template/ui";
import { CircleCheck, CircleDashed } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { Onboarding } from "@/lib/api";
import { useLocale } from "@/lib/locale";

/** Operators see every time in UTC (column headers say so). */
export const ADMIN_TIME_ZONE = "UTC";

/** Formatter of Unix seconds as UTC date and time text (for ICU arguments). */
export function useUtcDateTime(): (seconds: number) => string {
  const { locale } = useLocale();
  return (seconds) => formatDateTime(locale, new Date(seconds * 1000), ADMIN_TIME_ZONE);
}

/** Unix seconds as a date and time in UTC. */
export function DateTime({ seconds }: { seconds: number }) {
  const { locale } = useLocale();
  const date = new Date(seconds * 1000);
  return (
    <time dateTime={date.toISOString()} className="tabular-nums whitespace-nowrap">
      {formatDateTime(locale, date, ADMIN_TIME_ZONE)}
    </time>
  );
}

export function OnboardingBadge({ state }: { state: Onboarding }) {
  const { t } = useTranslation();
  return state === "completed" ? (
    <Badge tone="success">
      <CircleCheck aria-hidden="true" className="size-3.5" />
      {t("workspaces.onboarding.completed")}
    </Badge>
  ) : (
    <Badge tone="warning">
      <CircleDashed aria-hidden="true" className="size-3.5" />
      {t("workspaces.onboarding.pending")}
    </Badge>
  );
}

/** Saved UI language of a user: autonym, the raw tag if unknown, or "Not set". */
export function LanguageName({ tag }: { tag: string | null }) {
  const { t } = useTranslation();
  if (!tag) return <span className="text-muted-foreground">{t("users.languageNotSet")}</span>;
  const info = (LOCALE_INFO as Record<string, { autonym: string } | undefined>)[tag];
  return <span lang={tag}>{info?.autonym ?? tag}</span>;
}

/** Member role, translated when known. */
export function RoleName({ role }: { role: string }) {
  const { t } = useTranslation();
  return <>{role === "owner" ? t("roles.owner") : role}</>;
}

export function Mono({ children }: { children: string }) {
  return <bdi className="font-mono text-xs">{children}</bdi>;
}
