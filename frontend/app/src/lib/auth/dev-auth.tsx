// Dev-only auth mode (no auth backend, no email sent); shared: `@waba/auth/react`.
export { DevAuthProvider, useDevSignIn, useOptionalDevSignIn } from "@waba/auth/react";
export { DEV_AUTH_STORAGE_KEY, type DevIdentity, devIdentity, devToken } from "@waba/auth";
