import { Badge, PageHeader, Spinner } from "@saas-template/ui";
import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { DateTime, Mono, OnboardingBadge, RoleName } from "@/components/format";
import { PlanSection } from "@/components/plan-section";
import { DetailList, Drawer, ErrorCallout, ListFrame, Pager, RowButton, SearchBox, Td, Th } from "@/components/list-parts";
import { getWorkspace, listWorkspaces, type WorkspaceDetail } from "@/lib/api";
import { useRouter } from "@/lib/router";
import { useCursorList } from "@/lib/use-cursor-list";
import { useDetail } from "@/lib/use-detail";

function WorkspaceDrawerBody({ detail }: { detail: WorkspaceDetail }) {
  const { t } = useTranslation();
  const { workspace: ws, members } = detail;
  return (
    <div className="space-y-6">
      <DetailList
        rows={[
          { label: t("workspaces.detail.id"), value: <Mono>{ws.id}</Mono> },
          {
            label: t("workspaces.detail.owner"),
            value: ws.owner.email ? <bdi>{ws.owner.email}</bdi> : t("workspaces.ownerUnknown"),
          },
          { label: t("workspaces.detail.ownerId"), value: <Mono>{ws.owner.id}</Mono> },
          { label: t("workspaces.columns.onboarding"), value: <OnboardingBadge state={ws.onboarding} /> },
          { label: t("workspaces.columns.currency"), value: ws.currency },
          { label: t("workspaces.columns.timezone"), value: <bdi>{ws.timezone}</bdi> },
          { label: t("workspaces.columns.created"), value: <DateTime seconds={ws.created_at} /> },
        ]}
      />
      <section className="space-y-2">
        <h3 className="text-sm font-semibold text-foreground">{t("workspaces.detail.members")}</h3>
        {members.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t("workspaces.detail.noMembers")}</p>
        ) : (
          <ul className="divide-y divide-border rounded-md border border-border">
            {members.map((m) => (
              <li key={m.user_id} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-sm">
                <span className="min-w-0 [overflow-wrap:anywhere]">
                  <bdi>{m.email ?? m.user_id}</bdi>
                </span>
                <span className="flex items-center gap-3 text-muted-foreground">
                  <span className="sr-only">{t("workspaces.detail.role")}</span>
                  <RoleName role={m.role} />
                  <span className="sr-only">{t("workspaces.detail.joined")}</span>
                  <DateTime seconds={m.joined_at} />
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
      <PlanSection workspaceId={ws.id} />
    </div>
  );
}

function WorkspaceDrawer({ id, onClose }: { id: string | null; onClose(): void }) {
  const { t } = useTranslation();
  const detail = useDetail(getWorkspace, id);
  return (
    <Drawer title={t("workspaces.detail.title")} open={!!id} onClose={onClose}>
      {detail.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
      {detail.kind === "failed" ? <ErrorCallout code={detail.code} /> : null}
      {detail.kind === "ok" ? <WorkspaceDrawerBody detail={detail.data} /> : null}
    </Drawer>
  );
}

export function WorkspacesPage() {
  const { t } = useTranslation();
  const { route, navigate } = useRouter();
  const q = route.params.get("q") ?? "";
  const open = route.params.get("open");

  const load = useCallback((token: string | null, cursor: string | null) => listWorkspaces(token, { q, cursor }), [q]);
  const list = useCursorList(load, q);

  return (
    <>
      <PageHeader title={t("workspaces.title")} description={t("workspaces.description")} />
      <div className="mb-4 flex flex-wrap items-start justify-between gap-4">
        <SearchBox
          label={t("workspaces.searchLabel")}
          placeholder={t("workspaces.searchPlaceholder")}
          hint={t("workspaces.searchHint")}
          value={q}
          onSearch={(next) => navigate("workspaces", { q: next.trim() }, true)}
        />
        <Pager list={list} />
      </div>
      <ListFrame
        list={list}
        label={t("workspaces.tableLabel")}
        empty={
          q
            ? { title: t("workspaces.noResultsTitle", { query: q }), body: t("workspaces.noResultsBody"), searching: true }
            : { title: t("workspaces.emptyTitle"), body: t("workspaces.emptyBody"), searching: false }
        }
        head={
          <tr>
            <Th>{t("workspaces.columns.workspace")}</Th>
            <Th>{t("workspaces.columns.owner")}</Th>
            <Th>{t("workspaces.columns.plan")}</Th>
            <Th>{t("workspaces.columns.onboarding")}</Th>
            <Th className="hidden md:table-cell">{t("workspaces.columns.currency")}</Th>
            <Th className="hidden lg:table-cell">{t("workspaces.columns.timezone")}</Th>
            <Th>{t("workspaces.columns.created")}</Th>
          </tr>
        }
      >
        {list.items.map((ws) => (
          <tr key={ws.id} className="hover:bg-surface-muted">
            <Td>
              <RowButton label={t("workspaces.openDetail", { id: ws.id })} onClick={() => navigate("workspaces", { q, open: ws.id })}>
                <Mono>{ws.id}</Mono>
              </RowButton>
            </Td>
            <Td className="max-w-64 truncate">
              {ws.owner.email ? <bdi>{ws.owner.email}</bdi> : <span className="text-muted-foreground">{t("workspaces.ownerUnknown")}</span>}
            </Td>
            <Td className="whitespace-nowrap">
              {t(`plan.names.${ws.plan}`)}
              {ws.trial_ends_at !== null ? (
                <Badge tone="neutral" className="ms-2">
                  {t("plan.trial")}
                </Badge>
              ) : null}
            </Td>
            <Td>
              <OnboardingBadge state={ws.onboarding} />
            </Td>
            <Td className="hidden md:table-cell">{ws.currency}</Td>
            <Td className="hidden text-muted-foreground lg:table-cell">
              <bdi>{ws.timezone}</bdi>
            </Td>
            <Td className="text-muted-foreground">
              <DateTime seconds={ws.created_at} />
            </Td>
          </tr>
        ))}
      </ListFrame>
      {list.items.length > 0 ? (
        <p className="mt-3 flex flex-wrap justify-between gap-2 text-xs text-muted-foreground">
          <span>{t("workspaces.shown", { count: list.items.length })}</span>
          <span>{t("common.timesInUtc")}</span>
        </p>
      ) : null}
      <WorkspaceDrawer id={open} onClose={() => navigate("workspaces", { q })} />
    </>
  );
}
