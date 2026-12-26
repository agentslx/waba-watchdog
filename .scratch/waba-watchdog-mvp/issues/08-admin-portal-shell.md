# 08 — Admin portal shell

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The operator opens the admin portal (Vite + React, English and Vietnamese), signs in, and sees a searchable list of Workspaces and users. Non-admins are refused by the backend.

**Blocked by:** 07

**Status:** ready-for-agent

- [ ] frontend/admin with react-i18next (en, vi) using shared packages
- [ ] `admin` Lambda requires the Clerk admin role claim; non-admin → 403
- [ ] List/search Workspaces and users with basic details
- [ ] Seam-1 tests for authorization; Playwright smoke with mocked API
