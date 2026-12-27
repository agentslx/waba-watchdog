import { vi } from "vitest";

/** Stand-in for the locale-aware router in component tests. */
export const router = { replace: vi.fn(), push: vi.fn() };
