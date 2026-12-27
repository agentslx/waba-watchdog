// Form building blocks. No UI text inside: callers pass translated labels, hints and errors.
// Accessibility: visible <label>, hint and error tied to the control with aria-describedby,
// errors announced (role="alert"), 40px+ controls, logical spacing only.
import type { InputHTMLAttributes, ReactNode, SelectHTMLAttributes } from "react";
import { cn, type Tone } from "./components.tsx";

const controlClass =
  "block min-h-11 w-full min-w-0 rounded-md border bg-surface px-3 text-base text-foreground transition-colors placeholder:text-muted-foreground disabled:cursor-not-allowed disabled:opacity-50 sm:text-sm";

/** ids for a field's hint and error, used by `aria-describedby`. */
export const fieldIds = (id: string) => ({ hint: `${id}-hint`, error: `${id}-error` });

export function describedBy(id: string, hint?: string, error?: string): string | undefined {
  const ids = fieldIds(id);
  return [hint ? ids.hint : null, error ? ids.error : null].filter(Boolean).join(" ") || undefined;
}

export function Field({
  id,
  label,
  hint,
  error,
  hideLabel = false,
  children,
}: {
  id: string;
  label: string;
  hint?: string;
  error?: string;
  /** Label for screen readers only (a visible heading already names the field). */
  hideLabel?: boolean;
  children: ReactNode;
}) {
  const ids = fieldIds(id);
  return (
    <div className="space-y-1.5">
      <label htmlFor={id} className={hideLabel ? "sr-only" : "block text-sm font-medium text-foreground"}>
        {label}
      </label>
      {children}
      {hint ? (
        <p id={ids.hint} className="text-xs text-muted-foreground">
          {hint}
        </p>
      ) : null}
      {error ? (
        <p id={ids.error} role="alert" className="text-sm font-medium text-danger">
          {error}
        </p>
      ) : null}
    </div>
  );
}

export function Input({ className, "aria-invalid": invalid, ...props }: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      className={cn(controlClass, invalid ? "border-danger" : "border-border-strong", className)}
      aria-invalid={invalid}
      {...props}
    />
  );
}

export function Select({ className, "aria-invalid": invalid, ...props }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select
      className={cn(controlClass, "cursor-pointer", invalid ? "border-danger" : "border-border-strong", className)}
      aria-invalid={invalid}
      {...props}
    />
  );
}

const calloutTone: Record<Exclude<Tone, "neutral">, string> = {
  info: "border-info/30 bg-info-subtle text-info",
  success: "border-success/30 bg-success-subtle text-success",
  warning: "border-warning/30 bg-warning-subtle text-warning",
  danger: "border-danger/30 bg-danger-subtle text-danger",
};

/** Inline message box. Always pair the tone with an icon or a title (never color alone). */
export function Callout({
  tone = "info",
  title,
  icon,
  children,
  role,
}: {
  tone?: Exclude<Tone, "neutral">;
  title?: string;
  icon?: ReactNode;
  children?: ReactNode;
  role?: "alert" | "status";
}) {
  return (
    <div role={role} className={cn("flex gap-3 rounded-md border p-3 text-sm", calloutTone[tone])}>
      {icon ? (
        <span aria-hidden="true" className="mt-0.5 shrink-0">
          {icon}
        </span>
      ) : null}
      <div className="min-w-0 space-y-1">
        {title ? <p className="font-semibold">{title}</p> : null}
        {children ? <div className="text-foreground">{children}</div> : null}
      </div>
    </div>
  );
}

/**
 * Whole-page wait (session restore, access check, redirect): a blank page, the
 * centered spinner fades in only if the wait passes 500 ms. No visible text.
 */
export function PageLoading({ label }: { label: string }) {
  return (
    <div className="flex min-h-dvh items-center justify-center bg-background">
      <Spinner label={label} className="animate-reveal-late" />
    </div>
  );
}

/** Indeterminate spinner; pass a translated `label` for screen readers. */
export function Spinner({ label, className }: { label: string; className?: string }) {
  return (
    <span role="status" className={cn("inline-flex items-center gap-2", className)}>
      <span
        aria-hidden="true"
        className="size-5 animate-spin rounded-full border-2 border-border-strong border-t-primary motion-reduce:animate-none"
      />
      <span className="sr-only">{label}</span>
    </span>
  );
}
