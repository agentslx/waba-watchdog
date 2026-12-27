import { PageHeader, Spinner } from "@saas-template/ui";
import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { DateTime, LanguageName, Mono, RoleName } from "@/components/format";
import { DetailList, Drawer, ErrorCallout, ListFrame, Pager, RowButton, SearchBox, Td, Th } from "@/components/list-parts";
import { getUser, listUsers, type UserDetail } from "@/lib/api";
import { href, useLinkHandler, useRouter } from "@/lib/router";
import { useCursorList } from "@/lib/use-cursor-list";
import { useDetail } from "@/lib/use-detail";

function WorkspaceLink({ id }: { id: string }) {
  const go = useLinkHandler("workspaces", { open: id });
  return (
    <a href={href("workspaces", { open: id })} onClick={go} className="text-primary hover:text-primary-hover hover:underline">
      <Mono>{id}</Mono>
    </a>
  );
}

function UserDrawerBody({ detail }: { detail: UserDetail }) {
  const { t } = useTranslation();
  const { user, memberships } = detail;
  return (
    <div className="space-y-6">
      <DetailList
        rows={[
          { label: t("users.detail.email"), value: <bdi>{user.email}</bdi> },
          { label: t("users.detail.id"), value: <Mono>{user.id}</Mono> },
          { label: t("users.detail.language"), value: <LanguageName tag={user.language} /> },
          { label: t("users.detail.created"), value: <DateTime seconds={user.created_at} /> },
        ]}
      />
      <section className="space-y-2">
        <h3 className="text-sm font-semibold text-foreground">{t("users.detail.memberships")}</h3>
        {memberships.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t("users.detail.noMemberships")}</p>
        ) : (
          <ul className="divide-y divide-border rounded-md border border-border">
            {memberships.map((m) => (
              <li key={m.workspace_id} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-sm">
                <WorkspaceLink id={m.workspace_id} />
                <span className="flex items-center gap-3 text-muted-foreground">
                  <span className="sr-only">{t("users.detail.role")}</span>
                  <RoleName role={m.role} />
                  <span className="sr-only">{t("users.detail.joined")}</span>
                  <DateTime seconds={m.joined_at} />
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function UserDrawer({ id, onClose }: { id: string | null; onClose(): void }) {
  const { t } = useTranslation();
  const detail = useDetail(getUser, id);
  return (
    <Drawer title={t("users.detail.title")} open={!!id} onClose={onClose}>
      {detail.kind === "loading" ? <Spinner label={t("common.loading")} /> : null}
      {detail.kind === "failed" ? <ErrorCallout code={detail.code} /> : null}
      {detail.kind === "ok" ? <UserDrawerBody detail={detail.data} /> : null}
    </Drawer>
  );
}

export function UsersPage() {
  const { t } = useTranslation();
  const { route, navigate } = useRouter();
  const q = route.params.get("q") ?? "";
  const open = route.params.get("open");

  const load = useCallback((token: string | null, cursor: string | null) => listUsers(token, { q, cursor }), [q]);
  const list = useCursorList(load, q);

  return (
    <>
      <PageHeader title={t("users.title")} description={t("users.description")} />
      <div className="mb-4 flex flex-wrap items-start justify-between gap-4">
        <SearchBox
          label={t("users.searchLabel")}
          placeholder={t("users.searchPlaceholder")}
          hint={t("users.searchHint")}
          value={q}
          onSearch={(next) => navigate("users", { q: next.trim() }, true)}
        />
        <Pager list={list} />
      </div>
      <ListFrame
        list={list}
        label={t("users.tableLabel")}
        empty={
          q
            ? { title: t("users.noResultsTitle", { query: q }), body: t("users.noResultsBody"), searching: true }
            : { title: t("users.emptyTitle"), body: t("users.emptyBody"), searching: false }
        }
        head={
          <tr>
            <Th>{t("users.columns.email")}</Th>
            <Th className="hidden md:table-cell">{t("users.columns.id")}</Th>
            <Th>{t("users.columns.language")}</Th>
            <Th className="hidden lg:table-cell">{t("users.columns.workspace")}</Th>
            <Th>{t("users.columns.created")}</Th>
          </tr>
        }
      >
        {list.items.map((u) => (
          <tr key={u.id} className="hover:bg-surface-muted">
            <Td className="max-w-72 truncate">
              <RowButton label={t("users.openDetail", { email: u.email })} onClick={() => navigate("users", { q, open: u.id })}>
                <bdi>{u.email}</bdi>
              </RowButton>
            </Td>
            <Td className="hidden text-muted-foreground md:table-cell">
              <Mono>{u.id}</Mono>
            </Td>
            <Td>
              <LanguageName tag={u.language} />
            </Td>
            <Td className="hidden lg:table-cell">
              <WorkspaceLink id={u.workspace_id} />
            </Td>
            <Td className="text-muted-foreground">
              <DateTime seconds={u.created_at} />
            </Td>
          </tr>
        ))}
      </ListFrame>
      {list.items.length > 0 ? (
        <p className="mt-3 flex flex-wrap justify-between gap-2 text-xs text-muted-foreground">
          <span>{t("users.shown", { count: list.items.length })}</span>
          <span>{t("common.timesInUtc")}</span>
        </p>
      ) : null}
      <UserDrawer id={open} onClose={() => navigate("users", { q })} />
    </>
  );
}
