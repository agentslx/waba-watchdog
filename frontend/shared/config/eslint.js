// Shared ESLint flat config for every frontend package.
// Rules that matter for the product:
//  - no literal UI strings in JSX (all text comes from i18n catalogs)
//  - no physical-direction Tailwind classes (use logical ones so RTL works)
import js from "@eslint/js";
import i18next from "eslint-plugin-i18next";
import react from "eslint-plugin-react";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

// Physical utilities and their logical replacements:
//   ml/mr -> ms/me, pl/pr -> ps/pe, left/right -> start/end,
//   border-l/r -> border-s/e, rounded-l/r/tl/... -> rounded-s/e/ss/...,
//   text-left/right -> text-start/end, float/clear-left/right -> -start/-end.
const PHYSICAL_CLASS =
  "(^|[\\s:])-?(m[lr]|p[lr]|scroll-m[lr]|scroll-p[lr]|left|right|border-[lr]|rounded-[lr]|rounded-[tb][lr]|text-left|text-right|float-left|float-right|clear-left|clear-right)(-|\\s|$)";

const physicalClassMessage =
  "Use logical Tailwind utilities (ms/me, ps/pe, start/end, border-s/e, rounded-s/e, text-start/end) so the layout works in RTL.";

// JSX attributes a user can read or hear. Technical attributes (className, aria-hidden, ...) may be literal.
const USER_FACING_ATTRIBUTES =
  "^(title|alt|placeholder|label|aria-label|aria-description|aria-placeholder|aria-roledescription|aria-valuetext|(label|title|description|body|message|text|heading)[A-Z]?.*)$";

/** @returns {import("eslint").Linter.Config[]} */
export function createConfig({ ignores = [] } = {}) {
  return tseslint.config(
    { ignores: ["**/node_modules/**", "**/.next/**", "**/out/**", "**/dist/**", "**/test-results/**", "**/playwright-report/**", ...ignores] },
    js.configs.recommended,
    ...tseslint.configs.recommended,
    {
      files: ["**/*.{ts,tsx,js,jsx,mjs}"],
      languageOptions: {
        globals: { ...globals.browser, ...globals.node },
      },
    },
    {
      // Hooks live in .ts files too (use-load.ts, ...). Both rules fail lint:
      // a missing dependency is a bug unless suppressed with a written reason.
      files: ["**/*.{ts,tsx,js,jsx}"],
      plugins: { "react-hooks": reactHooks },
      rules: {
        "react-hooks/rules-of-hooks": "error",
        "react-hooks/exhaustive-deps": "error",
      },
    },
    {
      files: ["**/*.{tsx,jsx}"],
      plugins: { react, i18next },
      settings: { react: { version: "detect" } },
      rules: {
        ...react.configs.flat.recommended.rules,
        ...react.configs.flat["jsx-runtime"].rules,
        // Literal UI text in JSX children and in user-facing attributes
        // (title, alt, aria-label, placeholder, ...) is an error.
        "i18next/no-literal-string": [
          "error",
          {
            mode: "jsx-only",
            "jsx-attributes": { include: [USER_FACING_ATTRIBUTES] },
          },
        ],
        "no-restricted-syntax": [
          "error",
          { selector: `Literal[value=/${PHYSICAL_CLASS}/]`, message: physicalClassMessage },
          { selector: `TemplateElement[value.raw=/${PHYSICAL_CLASS}/]`, message: physicalClassMessage },
        ],
      },
    },
    {
      // Tests and scripts may use literals freely.
      files: ["**/*.test.{ts,tsx}", "**/e2e/**", "**/scripts/**"],
      rules: { "i18next/no-literal-string": "off" },
    },
    {
      // Playwright fixtures call `use()`, which is not a React hook.
      files: ["**/e2e/**"],
      rules: { "react-hooks/rules-of-hooks": "off" },
    },
  );
}
