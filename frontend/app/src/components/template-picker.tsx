"use client";

// Lint: start from a synced Template (ticket 22). Lists the Workspace's Templates; a pick
// loads its current content and hands the text parts to the Lint draft. `?template=<id>`
// (link from the Template detail) picks it on load. Without Templates (none synced yet,
// monitoring off, load failed) it shows the "paste your draft" hint only.
import { Field, Select } from "@waba/ui";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useId, useState } from "react";
import { useAuth } from "@/lib/auth/context";
import { useFeature } from "@/lib/features";
import {
  authorizedTemplates,
  draftOf,
  getTemplate,
  lintLanguageOf,
  listTemplates,
  type TemplateSummary,
} from "@/lib/templates-api";

export interface PickedTemplate {
  header: string;
  body: string;
  footer: string;
  buttons: string[];
  /** Lint language of the Template, when it is one Lint supports. */
  language: ReturnType<typeof lintLanguageOf>;
}

export function TemplatePicker({ onPick }: { onPick(template: PickedTemplate): void }) {
  const t = useTranslations("lint");
  const auth = useAuth();
  const locale = useLocale();
  const id = useId();
  const on = useFeature("template_monitoring");
  const [templates, setTemplates] = useState<TemplateSummary[] | null>(null);
  const [picked, setPicked] = useState("");
  const [failed, setFailed] = useState(false);

  const pick = async (templateId: string) => {
    setPicked(templateId);
    setFailed(false);
    if (!templateId) return;
    try {
      const detail = await authorizedTemplates(auth, (token) => getTemplate(token, templateId));
      onPick({ ...draftOf(detail.components), language: lintLanguageOf(detail.template.language) });
    } catch {
      setFailed(true);
    }
  };

  useEffect(() => {
    if (auth.status !== "signedIn" || on === false) return;
    let cancelled = false;
    authorizedTemplates(auth, (token) => listTemplates(token))
      .then((list) => {
        if (cancelled) return;
        setTemplates(list);
        const wanted = new URLSearchParams(window.location.search).get("template");
        if (wanted && list.some((x) => x.id === wanted)) void pick(wanted);
      })
      .catch(() => {
        if (!cancelled) setTemplates([]);
      });
    return () => {
      cancelled = true;
    };
    // `pick` only runs for the URL's Template, once per load.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auth.status, on]);

  if (on === false || !templates || templates.length === 0)
    return <p className="text-sm text-muted-foreground">{t("pickLater")}</p>;

  const sorted = [...templates].sort((a, b) => a.name.localeCompare(b.name, locale));
  return (
    <Field id={id} label={t("pick.label")} hint={t("pick.hint")} error={failed ? t("pick.failed") : undefined}>
      <Select id={id} value={picked} onChange={(e) => void pick(e.target.value)}>
        <option value="">{t("pick.placeholder")}</option>
        {sorted.map((x) => (
          <option key={x.id} value={x.id}>
            {x.language ? `${x.name} (${x.language})` : x.name}
          </option>
        ))}
      </Select>
    </Field>
  );
}
