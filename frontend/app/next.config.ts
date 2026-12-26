import type { NextConfig } from "next";
import createNextIntlPlugin from "next-intl/plugin";

const withNextIntl = createNextIntlPlugin("./src/i18n/request.ts");

const config: NextConfig = {
  // Static export for Cloudflare Pages: no server, no middleware.
  output: "export",
  trailingSlash: true,
  images: { unoptimized: true },
  transpilePackages: ["@waba/ui", "@waba/i18n", "@waba/analytics", "@waba/plans", "@waba/monitoring", "@waba/auth"],
};

export default withNextIntl(config);
