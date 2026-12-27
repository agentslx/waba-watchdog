import { PageHeader } from "@saas-template/ui";
import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { ActionName, ActorName, AuditChange } from "@/components/audit-parts";
import { DateTime, Mono } from "@/components/format";
import { ListFrame, Pager, SearchBox, Td, Th } from "@/components/list-parts";
import { listAudit } from "@/lib/api";
import { useRouter } from "@/lib/router";
import { useCursorList } from "@/lib/use-cursor-list";

export function AuditPage() {
  const { t } = useTranslation();
  const { route, navigate } = useRouter();
  const workspace = route.params.get("workspace") ?? "";

  const load = useCallback(
    (token: string | null, cursor: string | null) => listAudit(token, { workspace_id: workspace || undefined, cursor }),
    [workspace],
  );
  const list = useCursorList(load, workspace);

  return (
    <>
      <PageHeader title={t("audit.title")} description={t("audit.description")} />
      <div className="mb-4 flex flex-wrap items-start justify-between gap-4">
        <SearchBox
          label={t("audit.filterLabel")}
          placeholder={t("audit.filterPlaceholder")}
          hint={t("audit.filterHint")}
          value={workspace}
          onSearch={(next) => navigate("audit", { workspace: next.trim() }, true)}
        />
        <Pager list={list} />
      </div>
      <ListFrame
        list={list}
        label={t("audit.tableLabel")}
        empty={
          workspace
            ? { title: t("audit.noResultsTitle", { workspace }), body: t("audit.noResultsBody"), searching: true }
            : { title: t("audit.emptyTitle"), body: t("audit.emptyBody"), searching: false }
        }
        head={
          <tr>
            <Th>{t("audit.columns.time")}</Th>
            <Th>{t("audit.columns.actor")}</Th>
            <Th>{t("audit.columns.action")}</Th>
            <Th>{t("audit.columns.target")}</Th>
            <Th>{t("audit.columns.workspace")}</Th>
            <Th>{t("audit.columns.values")}</Th>
            <Th>{t("audit.columns.reason")}</Th>
          </tr>
        }
      >
        {list.items.map((e) => (
          <tr key={e.id} className="hover:bg-surface-muted">
            <Td className="text-muted-foreground">
              <DateTime seconds={e.at} />
            </Td>
            <Td className="max-w-56 truncate">
              <ActorName actor={e.actor} />
            </Td>
            <Td className="whitespace-nowrap">
              <ActionName action={e.action} />
            </Td>
            <Td>
              <Mono>{e.target}</Mono>
            </Td>
            <Td>{e.workspace_id ? <Mono>{e.workspace_id}</Mono> : <span className="text-muted-foreground">{t("audit.allWorkspaces")}</span>}</Td>
            <Td>
              <AuditChange entry={e} />
            </Td>
            <Td className="max-w-72 [overflow-wrap:anywhere]">
              {e.reason ? e.reason : <span className="text-muted-foreground">{t("audit.noReason")}</span>}
            </Td>
          </tr>
        ))}
      </ListFrame>
      {list.items.length > 0 ? (
        <p className="mt-3 flex flex-wrap justify-between gap-2 text-xs text-muted-foreground">
          <span>{t("audit.shown", { count: list.items.length })}</span>
          <span>{t("common.timesInUtc")}</span>
        </p>
      ) : null}
    </>
  );
}
