# 08 — Admin portal shell

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The operator opens the admin portal (Vite + React, English and Vietnamese), signs in, and sees a searchable list of Workspaces and users. Non-admins are refused by the backend.

**Blocked by:** 07

**Status:** done

- [x] frontend/admin with react-i18next (en, vi) using shared packages
- [x] `admin` Lambda requires the Clerk admin role claim; non-admin → 403 *(Superseded, see the note under Comments.)*
- [x] List/search Workspaces and users with basic details
- [x] Seam-1 tests for authorization; Playwright smoke with mocked API

## Comments

> **Superseded in parts (2026-12-27, code review SP-10).** The text below is history; where it differs, this note and the code win.
> - There is no Clerk (ticket 43, ADR-0009). `AdminUser` requires our own access token with role `admin` and a two-step verified session (`amr` has `otp`, ticket 46): `backend/shared/modules/auth/src/lib.rs`.


**Done (agent).** Built: feature `admin` (`backend/features/admin`, one Lambda, port **8084**), read model `workspace::directory`, two new indexes on `workspace` tables, `frontend/admin` (Vite 8 + React 19 + react-i18next), admin catalogs (en, vi), Makefile/CI wiring.

### Admin API contract (`admin` Lambda)

Every route takes `AdminUser`: no/bad token -> 401 `unauthorized`, signed in without role `admin` -> 403 `forbidden` (checked before any input is read). Errors `{"code": ...}`.

| Route | Query | OK |
|---|---|---|
| `GET /admin/me` | - | `{"id","email"}` |
| `GET /admin/workspaces` | `q` (empty = all newest first; `ws_...` = exact id; else owner email prefix, case-insensitive), `limit` 1..100 (default 25), `cursor` | `{"items":[Workspace],"next_cursor":null\|"<opaque>"}` |
| `GET /admin/workspaces/{id}` | - | `{"workspace":Workspace,"members":[Membership]}`, 404 `not_found` |
| `GET /admin/users` | `q` (empty = all by email; `user_...` = exact id; else email prefix), `limit`, `cursor` | `{"items":[User],"next_cursor":...}` |
| `GET /admin/users/{id}` | - | `{"user":User,"memberships":[Membership]}`, 404 `not_found` |

- Workspace = `{id, owner:{id, email|null}, onboarding:"pending"|"completed", timezone, currency, created_at}`; User = `{id, email, language|null, workspace_id, created_at}`; Membership = `{workspace_id, user_id, email|null, role, joined_at}`. Times are Unix seconds.
- Bad `limit`, bad `cursor`, unknown param -> 400 `invalid_query`. Cursors are opaque (base64url of the tables API cursor); a cursor belongs to one list + query.
- Env: same as `workspace` (`AUTH_MODE`, `CLERK_*`, `APP_ENV`, `DYNAMODB_TABLE`/`DYNAMODB_ENDPOINT`), `CORS_ALLOWED_ORIGINS` default `http://localhost:5173`. `CLERK_AUTHORIZED_PARTIES` must also list the admin origin (runbook updated).
- Port: 8084, because ticket 09 (`billing`, in parallel) will most likely take 8083. If billing took 8084, move one at merge time (`main.rs`, `backend/CLAUDE.md`, VITE_API_URL default in `frontend/admin/src/lib/config.ts`).

### Data access (ADR-0002) and the new indexes

- `admin` does not declare any table. The `workspace` feature owns `user_profile`, `workspace`, `member` and now exposes a read model `workspace::directory::Directory` (in its `data/`); `admin`'s `data/repository_impl.rs` wraps it behind the admin domain's `DirectoryRepository`. `admin` depends on the `workspace` crate as a library (added to `[workspace.dependencies]`). Rule written into `backend/CLAUDE.md` (Auth section).
- Reads: get by key, `member` partition query, `members_by_user` index, and two **new declared indexes** (no scans, no filters):
  - `user_profile.profiles_by_email`: partition `all`, sort = email. Lists users in email order; prefix query = email search.
  - `workspace.workspaces_by_created`: partition `all`, sort = zero-padded `created_at#workspace_id`. Lists Workspaces newest first (reverse query).
  - Owner email per Workspace row = one get of the owner's profile (bounded by page size).
- Backward compatible: each is the entity's first index (slot GSI1, which the physical table already has for `member`), item shape and keys are unchanged, no reader of the old shape breaks. Items written before this change are not in the index until written again; there was no production data yet (Pulumi stack is ticket 16). A local DynamoDB table with older users: recreate it (`GET /workspace` does not rewrite existing rows). Before real data exists anywhere a backfill is not needed; after that, a new index needs a one-off re-put job.
- One index partition (`all`) for every user/Workspace: fine for operator-only reads at MVP scale; shard (`all#<n>`) if write volume ever makes it hot.
- Owner search returns the Workspace each matching user created at sign-up (`user_profile.workspace_id`). When Members of several Workspaces exist (later roles), extend via `members_by_user`.

### Frontend (`frontend/admin`)

- Shell: navy sidebar (Workspaces, Users) + top bar (language switcher, admin email, sign out), skip link, mobile drawer nav; tokens from `@waba/ui` only, logical CSS, Lucide icons. Dense tables (36 px header, 44 px rows, tabular dates in UTC), search-as-you-type (300 ms debounce, `?q=` in URL), cursor pager (Previous/Next + page number), id cell opens a detail drawer (native modal `<dialog>`, Esc/backdrop close, `?open=<id>` deep link). Empty, no-result, loading, error + retry states.
- Auth: same Clerk app (`VITE_CLERK_PUBLISHABLE_KEY`, lazy-loaded Clerk chunk) or `VITE_AUTH_MODE=dev` (dev sign-in with "admin role" checkbox; refused with `VITE_APP_ENV=production`). `AdminGate` calls `GET /admin/me`: 403 -> "not an admin" screen, 401 -> sign-in again. The UI never trusts the token's role itself.
- i18n: `@waba/i18n` now has `ADMIN_LOCALES` (`en`, `vi`), `ADMIN_MESSAGES`, `messages/admin/*.json` (ICU, via `i18next-icu` + `intl-messageformat` 12 because i18next-icu does not accept 13 yet), `matchLocale(tags, supported)`; `pnpm i18n:check` covers the `admin` set. Keys type-checked (`src/i18next.d.ts`). Language kept in `localStorage["waba.adminLocale"]`, first visit follows the browser.
- Tests: Vitest 13 (config + app flows: sign-in, non-admin refusal, list, search, paging, drawer, users, vi + switch) on MSW fake `test/mock-api.ts`; Playwright 9 (`e2e/smoke.spec.ts`: per locale en/vi list + search + drawer, users, 375 px; non-admin refused; dev sign-in; switcher).
- Make: `make dev-admin` (API, dev auth), `make fe-dev-admin` (Vite :5173); `fe-lint/fe-test/fe-build/fe-e2e` include admin (root `package.json` scripts), so CI's `frontend` job covers it without workflow changes.
- Backend Seam 1: `features/admin/tests/authorization.rs` (401/403 on every route, auth before query parsing, `/admin/me`) and `tests/listing.rs` (sign-up through the real `workspace` API then list; newest-first paging without gaps; owner email prefix search; id lookup; details; users by email; 400 on bad paging) over `Db::memory()`.

### Open / human steps

- Cloudflare Access in front of the admin Pages site and the admin API route is not set up (ticket 16/17/18).
- Edge Worker must route `/admin/*` to the `admin` Lambda (ticket 17).
- `make dev-admin` and `make dev-workspace` with the in-memory store do not share data (two processes); use DynamoDB Local (`make db`, `DYNAMODB_ENDPOINT=http://localhost:8000`) for both.
- `dev-token.ts` / auth context are copied from the app (same format); move to a shared package if a third client appears.
- Vietnamese strings by the agent; native review before launch.
