import type { NextConfig } from "next";
import createNextIntlPlugin from "next-intl/plugin";

const withNextIntl = createNextIntlPlugin("./src/i18n/request.ts");

const config: NextConfig = {
  // Static export for Cloudflare Pages: no server, no middleware.
  output: "export",
  trailingSlash: true,
  images: { unoptimized: true },
  transpilePackages: ["@saas-template/ui", "@saas-template/i18n", "@saas-template/analytics", "@saas-template/plans", "@saas-template/monitoring", "@saas-template/auth"],
};

export default withNextIntl(config);
