"use client";

import { useTranslations } from "next-intl";
import { useEffect, useState } from "react";

// Development only (rendered when NODE_ENV=development): flips <html dir> so
// layouts can be checked right-to-left before an RTL locale ships.
export function RtlToggle() {
  const t = useTranslations("devTools");
  const [rtl, setRtl] = useState(false);

  useEffect(() => {
    document.documentElement.dir = rtl ? "rtl" : "ltr";
  }, [rtl]);

  return (
    <label className="flex cursor-pointer items-center gap-2 text-xs text-muted-foreground" title={t("rtlPreviewHint")}>
      <input type="checkbox" className="size-4 cursor-pointer accent-primary" checked={rtl} onChange={(e) => setRtl(e.target.checked)} />
      <span>{t("rtlPreview")}</span>
    </label>
  );
}
