import type { ReactNode } from "react";

// The real root layout (<html lang dir>) is app/[locale]/layout.tsx.
export default function RootLayout({ children }: { children: ReactNode }) {
  return children;
}
