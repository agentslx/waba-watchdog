// Minimal history-API router: the sections and their search params live in
// the URL (`/workspaces?q=ann&open=ws_1`), so every view can be deep-linked
// and Back works. The static host serves index.html for every path (SPA).
import { createContext, type MouseEvent, type ReactNode, useCallback, useContext, useEffect, useMemo, useState } from "react";

export const SECTIONS = ["workspaces", "users", "discounts", "rate-cards", "lint-rules", "alert-settings", "flags", "audit", "health", "profile"] as const;

/** Old paths that now live elsewhere (bookmarks keep working). */
const MOVED: Record<string, Section> = { security: "profile" };
export type Section = (typeof SECTIONS)[number];

export interface Route {
  section: Section;
  params: URLSearchParams;
}

interface RouterState {
  route: Route;
  /** Goes to `section` with `params`; `replace` keeps one history entry (typing in search). */
  navigate(section: Section, params?: Record<string, string | null | undefined>, replace?: boolean): void;
}

const RouterContext = createContext<RouterState | null>(null);

function parse(location: Location): Route {
  const first = location.pathname.split("/").filter(Boolean)[0] ?? "";
  const section = SECTIONS.find((s) => s === first) ?? MOVED[first] ?? "workspaces";
  return { section, params: new URLSearchParams(location.search) };
}

export function href(section: Section, params: Record<string, string | null | undefined> = {}): string {
  const search = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v) search.set(k, v);
  const s = search.toString();
  return `/${section}${s ? `?${s}` : ""}`;
}

export function RouterProvider({ children }: { children: ReactNode }) {
  const [route, setRoute] = useState<Route>(() => parse(window.location));

  useEffect(() => {
    const onPop = () => setRoute(parse(window.location));
    window.addEventListener("popstate", onPop);
    // `/`, unknown and moved paths show their section; make the URL say so.
    if (!SECTIONS.some((s) => window.location.pathname.startsWith(`/${s}`))) {
      window.history.replaceState(null, "", `/${parse(window.location).section}${window.location.search}`);
    }
    return () => window.removeEventListener("popstate", onPop);
  }, []);

  const navigate = useCallback<RouterState["navigate"]>((section, params = {}, replace = false) => {
    const url = href(section, params);
    if (replace) window.history.replaceState(null, "", url);
    else window.history.pushState(null, "", url);
    setRoute(parse(window.location));
  }, []);

  const value = useMemo(() => ({ route, navigate }), [route, navigate]);
  return <RouterContext.Provider value={value}>{children}</RouterContext.Provider>;
}

export function useRouter(): RouterState {
  const state = useContext(RouterContext);
  if (!state) throw new Error("useRouter must be used inside <RouterProvider>");
  return state;
}

/** Click handler for an `<a href>` that navigates without a reload. */
export function useLinkHandler(section: Section, params?: Record<string, string | null | undefined>) {
  const { navigate } = useRouter();
  return (event: MouseEvent<HTMLAnchorElement>) => {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
    event.preventDefault();
    navigate(section, params);
  };
}
