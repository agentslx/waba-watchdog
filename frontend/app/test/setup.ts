import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import { router } from "./router";

// next-intl navigation needs the Next.js router; tests assert on `router` calls instead.
vi.mock("@/i18n/navigation", async () => {
  const { createElement } = await import("react");
  const { router } = await import("./router");
  return {
    useRouter: () => router,
    usePathname: () => "/",
    Link: ({ href, children, ...rest }: { href: string; children?: React.ReactNode }) =>
      createElement("a", { href, ...rest }, children),
  };
});

afterEach(() => {
  cleanup();
  router.replace.mockReset();
  router.push.mockReset();
  window.localStorage.clear();
});
