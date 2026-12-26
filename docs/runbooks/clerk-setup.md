# Clerk setup (human steps)

Auth runs on Clerk behind `infra-auth` (backend) and `@clerk/react` (app, static export). Do this once per Clerk instance: a **development** instance for `dev`, a **production** instance for `prod` (production needs a real domain, see design.md section 2).

Local work does not need Clerk at all: see [Local dev without Clerk](#local-dev-without-clerk).

## 1. Create the application

1. https://dashboard.clerk.com -> **Create application**, name `WABA Watchdog` (`-dev` for the dev instance).
2. Sign-in options: enable **Email address** only at first. Turn on **Google** later in step 3.

## 2. Email verified before the account exists

**User & authentication -> Email, phone, username** (labels may move a little between dashboard versions):

1. **Email address**: on, **Required**, used for sign-in.
2. **Verify at sign-up**: on, method **Email verification code** (not link). Clerk then creates the user only after the code is entered.
3. **Sign-in with email verification code**: on. Password: off, or optional if you want it (the app works either way).
4. **Protect -> Protections -> Basic**: turn on **Block disposable email domains** (`block_disposable_email_domains`) and **Block email subaddresses** if your plan has them. Our backend also refuses disposable domains (embedded list, 403 `disposable_email`), so this is defense in depth, not required.

## 3. Google login (config toggle)

**User & authentication -> SSO connections -> Add connection -> Google**.

- Dev instance: Clerk's shared Google credentials work out of the box.
- Production: create an OAuth client in Google Cloud Console (type *Web application*), paste the **Authorized redirect URI** Clerk shows, then copy client id + secret into Clerk. Publish the Google consent screen.
- Turning the connection off removes the button. No code change: the prebuilt `<SignIn>` / `<SignUp>` show whatever is enabled.

## 4. Session token claims (required)

The backend reads the user's email, verification flag and admin role from the session JWT. Clerk's default token has none of them.

**Sessions -> Customize session token -> Claims**, paste and save:

```json
{
  "email": "{{user.primary_email_address}}",
  "email_verified": "{{user.email_verified}}",
  "role": "{{user.public_metadata.role}}"
}
```

Without `email` every API call is 401 (log: `missing email claim`). Keep custom claims small (limit about 1.2 KB).

## 5. Admins

Admin = platform role `admin` (the `role` claim above). For each admin user: **Users -> (user) -> Metadata -> Public**, set

```json
{ "role": "admin" }
```

The claim updates within about 60 s (next token refresh) or at next sign-in. The `admin` Lambda (`AdminUser` extractor, every route) checks it; the admin portal only asks `GET /admin/me`. Admin APIs also sit behind Cloudflare Access.

## 6. Keys and env vars

From **Configure -> API keys** (and **Domains** for the Frontend API URL):

| Where | Variable | Value |
|---|---|---|
| app build (Cloudflare Pages) | `NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY` | `pk_test_...` (dev) / `pk_live_...` (prod) |
| app build | `NEXT_PUBLIC_API_URL` | `https://api.<domain>` (Worker) |
| app build (prod) | `NEXT_PUBLIC_APP_ENV` | `production` (refuses dev auth mode) |
| `workspace` Lambda (and every user-facing Lambda) | `CLERK_ISSUER` | Frontend API URL, e.g. `https://clerk.<domain>` or `https://<slug>.clerk.accounts.dev` |
| same | `CLERK_AUTHORIZED_PARTIES` | app and admin origins, comma separated: `https://app.<domain>,https://admin.<domain>` (dev: add `http://localhost:3000,http://localhost:5173`) |
| same | `APP_ENV` | `prod` in production |
| same | `CORS_ALLOWED_ORIGINS` | same origins as above (`admin` Lambda: admin origin only, default `http://localhost:5173`) |
| admin build (Cloudflare Pages) | `VITE_CLERK_PUBLISHABLE_KEY`, `VITE_API_URL`, `VITE_APP_ENV=production` | same key as the app; API = Worker URL; production refuses dev auth |

- No secret key is needed: the backend verifies tokens with the public JWKS at `<CLERK_ISSUER>/.well-known/jwks.json` (cached 1 h, refetched on key rotation). `CLERK_JWKS_URL` overrides the URL if ever needed.
- The publishable key is public by design; it is still set through env, not code.
- `CLERK_SECRET_KEY` is not used. If a later ticket needs the Backend API, store it in SSM SecureString, never in the repo.

## 7. Allowed origins and redirects

1. **Domains**: production instance needs the app domain (DNS records Clerk lists for `clerk.<domain>` and `accounts.<domain>`).
2. **Configure -> Paths**: sign-in URL `/<locale>/sign-in/`, sign-up URL `/<locale>/sign-up/`, after sign-up `/<locale>/onboarding/` (the app also passes these per locale).
3. **Allowed origins / redirect URLs**: add the app origin(s). The backend rejects tokens whose `azp` is not in `CLERK_AUTHORIZED_PARTIES`.
4. `*.pages.dev` preview URLs only work with the dev instance.

## 8. Check it

1. `make fe-dev` with `NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY=pk_test_...` and the `workspace` Lambda with `CLERK_ISSUER` + `CLERK_AUTHORIZED_PARTIES=http://localhost:3000` (`cd backend && cargo run -p workspace`).
2. Sign up with a real inbox: a code arrives, the account appears in Clerk only after the code, the app shows onboarding.
3. Sign up with `x@mailinator.com`: the app refuses it before Clerk (translated message).
4. Set `role=admin` on your user, sign in again, `GET /workspace` returns `"is_admin": true`.

## Local dev without Clerk

Dev-only auth mode, clearly not for production:

- Backend: `make dev-workspace` (= `AUTH_MODE=dev cargo run -p workspace`, port 8082, in-memory store unless `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE` is set). Accepts unsigned tokens `dev.<base64url JSON {sub,email,email_verified,role}>`. Refused at startup when `APP_ENV=prod` or on AWS Lambda.
- App: `make fe-dev` sets `NEXT_PUBLIC_AUTH_MODE=dev` when no Clerk key is given. Sign-in/up show a "Development sign-in" banner and only ask for an email (tick "admin role" to test admin). Refused at build when `NEXT_PUBLIC_APP_ENV=production`.
- `make fe-build` / `make fe-e2e` also use dev mode (CI has no Clerk keys); Playwright mocks the API with MSW.
