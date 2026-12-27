// Building blocks of the admin lists: debounced search box, cursor pager,
// table frame with loading / error / empty states, and the detail drawer.
import { Button, Callout, cn, EmptyState, Spinner } from "@saas-template/ui";
import { ChevronLeft, ChevronRight, Search, SearchX, TriangleAlert, X } from "lucide-react";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ApiErrorCode } from "@/lib/api";
import type { CursorList } from "@/lib/use-cursor-list";

const SEARCH_DEBOUNCE_MS = 300;

/** Search as you type: `onSearch` fires 300 ms after the last keystroke (or at once on Enter / clear). */
export function SearchBox({
  label,
  placeholder,
  hint,
  value,
  onSearch,
}: {
  label: string;
  placeholder: string;
  hint: string;
  value: string;
  onSearch(q: string): void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const [text, setText] = useState(value);
  const latest = useRef(onSearch);
  latest.current = onSearch;

  useEffect(() => setText(value), [value]);
  useEffect(() => {
    if (text === value) return;
    const timer = window.setTimeout(() => latest.current(text), SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [text, value]);

  return (
    <form
      role="search"
      className="w-full max-w-md"
      onSubmit={(e) => {
        e.preventDefault();
        onSearch(text);
      }}
    >
      <label htmlFor={id} className="sr-only">
        {label}
      </label>
      <div className="relative">
        <Search aria-hidden="true" className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
        <input
          id={id}
          type="search"
          value={text}
          placeholder={placeholder}
          aria-describedby={`${id}-hint`}
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => setText(e.target.value)}
          className="block min-h-10 w-full rounded-md border border-border-strong bg-surface ps-9 pe-9 text-sm text-foreground placeholder:text-muted-foreground [&::-webkit-search-cancel-button]:hidden"
        />
        {text ? (
          <button
            type="button"
            aria-label={t("search.clear")}
            className="absolute end-1 top-1/2 inline-flex size-8 -translate-y-1/2 cursor-pointer items-center justify-center rounded-md text-muted-foreground hover:bg-surface-muted hover:text-foreground"
            onClick={() => {
              setText("");
              onSearch("");
            }}
          >
            <X aria-hidden="true" className="size-4" />
          </button>
        ) : null}
      </div>
      <p id={`${id}-hint`} className="mt-1.5 text-xs text-muted-foreground">
        {hint}
      </p>
    </form>
  );
}

export function Pager<T>({ list }: { list: CursorList<T> }) {
  const { t } = useTranslation();
  if (!list.hasPrevious && !list.hasNext) return null;
  return (
    <nav aria-label={t("pagination.label")} className="flex items-center justify-end gap-2">
      <span className="text-sm tabular-nums text-muted-foreground">{t("pagination.page", { page: list.page })}</span>
      <Button
        variant="secondary"
        className="min-h-9 px-2"
        aria-label={t("pagination.previous")}
        disabled={!list.hasPrevious || list.loading}
        onClick={list.previous}
      >
        <ChevronLeft aria-hidden="true" className="size-4 rtl:-scale-x-100" />
      </Button>
      <Button
        variant="secondary"
        className="min-h-9 px-2"
        aria-label={t("pagination.next")}
        disabled={!list.hasNext}
        onClick={list.next}
      >
        <ChevronRight aria-hidden="true" className="size-4 rtl:-scale-x-100" />
      </Button>
    </nav>
  );
}

export function ErrorCallout({ code, onRetry }: { code: ApiErrorCode; onRetry?: () => void }) {
  const { t } = useTranslation();
  return (
    <Callout tone="danger" role="alert" icon={<TriangleAlert className="size-4" />}>
      <div className="flex flex-wrap items-center gap-3">
        <span>{t(`errors.${code}`)}</span>
        {onRetry ? (
          <Button variant="secondary" className="min-h-8 px-3" onClick={onRetry}>
            {t("common.retry")}
          </Button>
        ) : null}
      </div>
    </Callout>
  );
}

/**
 * Table frame. Shows the table once rows exist (dimmed while the next page
 * loads), a spinner on first load, an error with retry, or an empty state.
 */
export function ListFrame<T>({
  list,
  label,
  empty,
  head,
  children,
}: {
  list: CursorList<T>;
  label: string;
  empty: { title: string; body: string; searching: boolean };
  head: ReactNode;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  if (list.error) return <ErrorCallout code={list.error} onRetry={list.retry} />;
  if (list.items.length === 0) {
    if (list.loading) {
      return (
        <div className="flex justify-center rounded-lg border border-border bg-surface py-16">
          <Spinner label={t("common.loading")} />
        </div>
      );
    }
    return <EmptyState title={empty.title} body={empty.body} icon={empty.searching ? <SearchX className="size-6" /> : undefined} />;
  }
  return (
    <div className="overflow-x-auto rounded-lg border border-border bg-surface shadow-card" aria-busy={list.loading}>
      <table aria-label={label} className={cn("w-full text-sm transition-opacity", list.loading && "opacity-60")}>
        <thead className="border-b border-border bg-surface-muted text-xs font-medium text-muted-foreground">{head}</thead>
        <tbody className="divide-y divide-border">{children}</tbody>
      </table>
    </div>
  );
}

export function Th({ children, className }: { children?: ReactNode; className?: string }) {
  return <th scope="col" className={cn("h-9 px-3 text-start font-medium whitespace-nowrap", className)}>{children}</th>;
}

export function Td({ children, className }: { children?: ReactNode; className?: string }) {
  return <td className={cn("h-11 px-3 align-middle", className)}>{children}</td>;
}

/** Row button: the id cell opens the drawer (keyboard reachable, named for screen readers). */
export function RowButton({ label, onClick, children }: { label: string; onClick(): void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      onClick={onClick}
      className="cursor-pointer rounded-sm font-medium text-primary hover:text-primary-hover hover:underline"
    >
      {children}
    </button>
  );
}

/** Side sheet on the end edge (native modal <dialog>: focus trap, Esc closes, backdrop click closes). */
export function Drawer({ title, open, onClose, children }: { title: string; open: boolean; onClose(): void; children: ReactNode }) {
  const { t } = useTranslation();
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  }, [open]);

  if (!open) return null;
  return (
    <dialog
      ref={ref}
      aria-labelledby={titleId}
      onClose={onClose}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      className="fixed inset-y-0 start-auto end-0 m-0 h-dvh max-h-none w-full max-w-lg border-s border-border bg-surface p-0 text-foreground shadow-card backdrop:bg-foreground/40"
    >
      <div className="flex h-full flex-col">
        <div className="flex h-header shrink-0 items-center justify-between gap-3 border-b border-border px-5">
          <h2 id={titleId} className="text-base font-semibold">
            {title}
          </h2>
          <button
            type="button"
            aria-label={t("common.close")}
            onClick={onClose}
            className="inline-flex size-9 cursor-pointer items-center justify-center rounded-md text-muted-foreground hover:bg-surface-muted hover:text-foreground"
          >
            <X aria-hidden="true" className="size-5" />
          </button>
        </div>
        <div className="flex-1 overflow-y-auto px-5 py-4">{children}</div>
      </div>
    </dialog>
  );
}

/** Label/value pairs inside a drawer. */
export function DetailList({ rows }: { rows: Array<{ label: string; value: ReactNode }> }) {
  return (
    <dl className="grid grid-cols-[minmax(0,10rem)_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm">
      {rows.map(({ label, value }) => (
        <div key={label} className="contents">
          <dt className="text-muted-foreground">{label}</dt>
          <dd className="min-w-0 [overflow-wrap:anywhere] text-foreground">{value}</dd>
        </div>
      ))}
    </dl>
  );
}
