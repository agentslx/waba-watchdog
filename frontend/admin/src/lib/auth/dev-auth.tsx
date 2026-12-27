// Dev-only auth mode (no auth backend, no email sent); shared: `@saas-template/auth/react`.
export { DevAuthProvider, useDevSignIn, useOptionalDevSignIn } from "@saas-template/auth/react";
export { DEV_AUTH_STORAGE_KEY, type DevIdentity, devIdentity, devToken } from "@saas-template/auth";
