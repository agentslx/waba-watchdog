"use client";

// App frame shared by the customer app and the admin portal: a navigation rail
// (main items at the top, the Profile entry pinned at the bottom), and on small
// screens a top bar with the menu button that opens the rail as a modal drawer.
// Drawer: focus moves into it on open, Tab stays inside, Escape or the backdrop
// closes it, focus returns to the menu button, the page behind is inert.
// No UI text inside: callers pass translated labels.
import { Menu, X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { cn } from "./components.tsx";

/** Rail width breakpoint (Tailwind `lg`): from here the rail is always shown. */
const DESKTOP_QUERY = "(min-width: 64rem)";

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

export interface SidebarShellLabels {
  skipToContent: string;
  openNavigation: string;
  closeNavigation: string;
  /** Name of the rail as a drawer (same as the `<nav>` label). */
  navigation: string;
}

/** Classes of a rail item (main nav and the Profile entry), active or not. */
export const navItemClass = (active: boolean) =>
  cn(
    "flex min-h-10 items-center gap-3 rounded-md px-3 text-sm font-medium transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-nav-active-foreground",
    active ? "bg-nav-active text-nav-active-foreground" : "hover:bg-nav-hover hover:text-nav-active-foreground",
  );

/** Round initial of the signed-in user, for the Profile entry. */
export function AvatarInitial({ text, size = "md" }: { text: string; size?: "md" | "lg" }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        "grid shrink-0 place-items-center rounded-full bg-primary font-semibold text-on-primary uppercase",
        size === "lg" ? "size-12 text-lg" : "size-8 text-sm",
      )}
    >
      {Array.from(text.trim())[0] ?? ""}
    </span>
  );
}

/**
 * The Profile entry at the bottom of the rail: initial, a title ("Profile") and
 * the user's email (truncated; full text in `title`). Put it inside the
 * caller's link with {@link navItemClass}.
 */
export function RailProfileEntry({ title, email, active }: { title: string; email: string; active: boolean }) {
  return (
    <>
      <AvatarInitial text={email} />
      <span className="flex min-w-0 flex-col py-1.5 text-start leading-tight">
        <span className="truncate">{title}</span>
        <span title={email} className={cn("truncate text-xs font-normal", active ? "text-nav-active-foreground" : "text-nav-foreground")}>
          <bdi>{email}</bdi>
        </span>
      </span>
    </>
  );
}

export function SidebarShell({
  navId,
  labels,
  brand,
  compactBrand,
  nav,
  profile,
  banners,
  footer,
  children,
}: {
  /** Id of the rail (`aria-controls` of the menu button). */
  navId: string;
  labels: SidebarShellLabels;
  /** Product mark in the rail header. */
  brand: ReactNode;
  /** Product mark in the mobile top bar. */
  compactBrand?: ReactNode;
  /** Main navigation (`<nav>` with its list); `close` closes the drawer after a choice. */
  nav(close: () => void): ReactNode;
  /** Profile entry pinned at the bottom of the rail. */
  profile(close: () => void): ReactNode;
  /** Shown above the page content (trial, past due). */
  banners?: ReactNode;
  footer?: ReactNode;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const drawerRef = useRef<HTMLElement>(null);
  const menuButtonRef = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(false);
  const close = useCallback(() => setOpen(false), []);

  // Focus into the drawer on open, back to the menu button on close.
  useEffect(() => {
    if (open) {
      drawerRef.current?.querySelector<HTMLElement>(FOCUSABLE)?.focus();
    } else if (wasOpen.current) {
      menuButtonRef.current?.focus();
    }
    wasOpen.current = open;
  }, [open]);

  // Escape closes; Tab cycles inside the drawer.
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        setOpen(false);
        return;
      }
      if (event.key !== "Tab" || !drawerRef.current) return;
      const items = Array.from(drawerRef.current.querySelectorAll<HTMLElement>(FOCUSABLE));
      if (items.length === 0) return;
      const first = items[0]!;
      const last = items[items.length - 1]!;
      const active = document.activeElement;
      if (event.shiftKey && (active === first || !drawerRef.current.contains(active))) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && (active === last || !drawerRef.current.contains(active))) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open]);

  // Growing to the desktop layout ends the modal drawer (the rail is always there).
  useEffect(() => {
    if (!open || typeof window.matchMedia !== "function") return;
    const query = window.matchMedia(DESKTOP_QUERY);
    const onChange = () => {
      if (query.matches) setOpen(false);
    };
    query.addEventListener?.("change", onChange);
    return () => query.removeEventListener?.("change", onChange);
  }, [open]);

  return (
    <div className="min-h-dvh lg:ps-sidebar">
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:fixed focus:start-2 focus:top-2 focus:z-50 focus:rounded-md focus:bg-surface focus:px-4 focus:py-2"
      >
        {labels.skipToContent}
      </a>

      {open ? <div aria-hidden="true" className="fixed inset-0 z-30 bg-foreground/40 lg:hidden" onClick={close} /> : null}

      <aside
        id={navId}
        ref={drawerRef}
        role={open ? "dialog" : undefined}
        aria-modal={open ? true : undefined}
        aria-label={open ? labels.navigation : undefined}
        className={cn("fixed inset-y-0 start-0 z-40 w-sidebar flex-col bg-nav text-nav-foreground", open ? "flex" : "hidden lg:flex")}
      >
        <div className="flex h-header shrink-0 items-center justify-between gap-2 px-4 text-nav-active-foreground">
          {brand}
          <button
            type="button"
            className="cursor-pointer rounded-md p-2 hover:bg-nav-hover lg:hidden"
            aria-label={labels.closeNavigation}
            onClick={close}
          >
            <X aria-hidden="true" className="size-5" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-3 py-4">{nav(close)}</div>
        <div className="shrink-0 border-t border-nav-hover px-3 py-3">{profile(close)}</div>
      </aside>

      <div inert={open || undefined} className="flex min-h-dvh flex-col">
        <header className="sticky top-0 z-20 flex h-header items-center gap-3 border-b border-border bg-surface px-4 lg:hidden">
          <button
            ref={menuButtonRef}
            type="button"
            className="cursor-pointer rounded-md p-2 text-foreground hover:bg-surface-muted"
            aria-label={labels.openNavigation}
            aria-expanded={open}
            aria-controls={navId}
            onClick={() => setOpen(true)}
          >
            <Menu aria-hidden="true" className="size-5" />
          </button>
          {compactBrand ? <span className="min-w-0 text-foreground">{compactBrand}</span> : null}
        </header>

        {banners ? <div className="w-full">{banners}</div> : null}

        <main id="main" tabIndex={-1} className="mx-auto w-full max-w-content flex-1 px-4 py-6 outline-none lg:px-8">
          {children}
        </main>

        {footer}
      </div>
    </div>
  );
}
