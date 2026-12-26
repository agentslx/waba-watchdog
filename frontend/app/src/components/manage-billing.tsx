"use client";

// "Manage billing": asks the backend for a fresh Paddle customer portal session
// (payment method, invoices, cancel) and goes there. Portal links are temporary:
// never stored or cached.
import { Button, type ButtonProps } from "@waba/ui";
import { ExternalLink } from "lucide-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { ApiError, type ApiErrorCode, openPortal } from "@/lib/api";
import { useAuth } from "@/lib/auth/context";
import { redirectTo } from "@/lib/redirect";

export function ManageBillingButton({ label, variant = "secondary" }: { label: string; variant?: ButtonProps["variant"] }) {
  const t = useTranslations("errors");
  const auth = useAuth();
  const [busy, setBusy] = useState(false);
  const [code, setCode] = useState<ApiErrorCode | null>(null);

  const open = async () => {
    setBusy(true);
    setCode(null);
    try {
      const token = await auth.getToken();
      if (!token) throw new ApiError(401, "unauthorized");
      const { url } = await openPortal(token);
      redirectTo(url);
    } catch (e) {
      setCode(e instanceof ApiError ? e.code : "generic");
      setBusy(false);
    }
  };

  return (
    <div className="space-y-2">
      <Button variant={variant} onClick={open} disabled={busy} aria-busy={busy}>
        {label}
        <ExternalLink aria-hidden="true" className="size-4 shrink-0 rtl:-scale-x-100" />
      </Button>
      {code ? (
        <p role="alert" className="text-sm font-medium text-danger">
          {t(code)}
        </p>
      ) : null}
    </div>
  );
}
