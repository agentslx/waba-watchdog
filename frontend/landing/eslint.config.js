import { createConfig } from "@saas-template/config/eslint";
import * as astroParser from "astro-eslint-parser";
import i18next from "eslint-plugin-i18next";
import tseslint from "typescript-eslint";

// Shared rules cover .ts/.tsx. .astro templates get the same two product rules:
// no literal UI text and no physical-direction classes.
const tsxRules = createConfig().find((c) => c.files?.includes("**/*.{tsx,jsx}") && c.rules?.["i18next/no-literal-string"]);

export default [
  ...createConfig({ ignores: [".astro/**", "scratch-*.mjs"] }),
  {
    files: ["**/*.astro"],
    languageOptions: {
      parser: astroParser,
      parserOptions: { parser: tseslint.parser, extraFileExtensions: [".astro"], sourceType: "module" },
    },
    plugins: { i18next },
    rules: {
      "i18next/no-literal-string": tsxRules.rules["i18next/no-literal-string"],
      "no-restricted-syntax": tsxRules.rules["no-restricted-syntax"],
      // TypeScript (astro check) already reports undefined names.
      "no-undef": "off",
    },
  },
];
