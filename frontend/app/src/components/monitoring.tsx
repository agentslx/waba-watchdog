"use client";

// Error monitoring (Sentry via @saas-template/monitoring): errors only, PII scrubbed,
// legitimate interest (not consent-gated). Build-time env:
//   NEXT_PUBLIC_SENTRY_DSN (unset = off), NEXT_PUBLIC_SENTRY_ENVIRONMENT, NEXT_PUBLIC_SENTRY_RELEASE.
import { startMonitoring } from "@saas-template/monitoring";
import { useEffect } from "react";

// Each NEXT_PUBLIC_* must be referenced literally for Next.js to inline it.
const MONITORING_ENV = {
  dsn: process.env.NEXT_PUBLIC_SENTRY_DSN,
  environment: process.env.NEXT_PUBLIC_SENTRY_ENVIRONMENT,
  release: process.env.NEXT_PUBLIC_SENTRY_RELEASE,
};

export function Monitoring() {
  useEffect(() => {
    void startMonitoring(MONITORING_ENV);
  }, []);
  return null;
}
