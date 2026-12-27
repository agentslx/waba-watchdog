import nextPlugin from "@next/eslint-plugin-next";
import { createConfig } from "@saas-template/config/eslint";

export default [
  ...createConfig({ ignores: ["next-env.d.ts"] }),
  {
    plugins: { "@next/next": nextPlugin },
    rules: { ...nextPlugin.configs.recommended.rules, ...nextPlugin.configs["core-web-vitals"].rules },
  },
];
