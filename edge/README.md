# edge

Cloudflare Worker in front of the backend (ADR-0004). All API calls and Meta webhooks go to `api.<domain>` (or `waba-watchdog-<stack>-edge.<account>.workers.dev` until a domain exists). The Worker:

- makes one canonical path first and uses it for routing, the Access check, the rate limit and the upstream URL: repeated slashes merged (`//admin` = `/admin`), `.`/`..` resolved, percent-encoded unreserved characters decoded (`%61dmin` = `admin`). Encoded `/`, `\`, `%` or control characters, and a segment ending in `.`, answer 400 `{"code":"bad_path"}`. A case variant that would pick another route than its lowercase form (`/billing/ADMIN/x`) answers 404.
- routes by path prefix to the domain's Lambda Function URL (canonical path, query unchanged). Unknown path: 404 `{"code":"not_found"}`.
- signs the request SigV4 (service `lambda`, `aws4fetch`) with an IAM user that may only invoke the Function URLs. Signed headers: `host`, `x-amz-date`, `x-amz-content-sha256` (hash of the exact body). Other headers are added unsigned, so Cloudflare rewriting e.g. `accept-encoding` cannot break the signature.
- passes the body byte-for-byte (Meta `X-Hub-Signature-256` still verifies). Max 6 MB (Function URL limit), else 413 (checked on `Content-Length` before reading, and again after reading for chunked bodies).
- moves the client's `Authorization` (Bearer token) to `X-Client-Authorization`, because SigV4 needs `Authorization`. `infra-auth` reads `X-Client-Authorization` first. A client-sent `X-Client-Authorization` is dropped.
- strips hop-by-hop headers (both ways), client `X-Forwarded-*`/`Forwarded`/`X-Real-IP`, `cf-*`, `x-amz-*`; sets `X-Edge-Client-Ip` and `X-Forwarded-For` (both = `CF-Connecting-IP`), `X-Forwarded-Host`, `X-Forwarded-Proto`. A client-sent `X-Edge-Client-Ip` is dropped. The Lambdas' per-IP limits read only `X-Edge-Client-Ip` (Function URLs accept only the edge's signed calls, so only the edge can set it); they never trust `X-Forwarded-For`, whose first entry depends on the AWS front end.
- owns CORS: answers preflights (204 for allowed origins, 403 otherwise), replaces any `Access-Control-*` from a Lambda. Origins: `CORS_ALLOWED_ORIGINS` (comma separated; `*` ignored). Credentials allowed.
- checks Cloudflare Access on routes marked `access` (the admin API: `/admin`, `/billing/admin/`), see below.
- rate limits routes marked `rateLimit` per client IP (Workers Rate Limiting binding, free plan; 20 per 60 s, per Cloudflare location). Over the limit: 429 `{"code":"rate_limited"}` + `Retry-After: 60`.

Upstream errors: 502 `{"code":"bad_gateway"}`. Missing AWS secrets: 500 `edge_misconfigured` (fails closed).

## Layout

| Path | What |
|---|---|
| `src/proxy.ts` | Request handling (`handle(request, env, deps)`). |
| `src/routes.ts` | Route table (`ROUTES` JSON binding), longest-prefix match on segment boundaries. |
| `src/sign.ts` | SigV4 for Function URLs. Only `*.lambda-url.<region>.on.aws` hosts are signed. |
| `src/cors.ts` | CORS. |
| `src/access.ts` | Cloudflare Access JWT check and `/admin/access-return`. |
| `wrangler.jsonc` | Local dev + tests: local route table, CORS origins, rate limiter. Pulumi reads `compatibility_date` and the rate limit from it. |
| `test/` | Vitest in workerd (`@cloudflare/vitest-plugin`, the renamed `vitest-pool-workers`). |

## Route table

Routes come from `routes` in `deployment/src/domains.ts` (one source). Pulumi turns them into the `ROUTES` binding with the real Function URLs. For local dev, `wrangler.jsonc` `vars.ROUTES` lists the same prefixes with local ports; `make deploy-test` fails if they differ. Adding a route: add it to the domain entry and to `wrangler.jsonc`.

## Cloudflare Access on the admin API

Pulumi puts the admin API paths of the API host behind a Cloudflare Access app (`admin-api-access` in `deployment/src/pages.ts`, same policy and one-time PIN login as the admin portal). Cloudflare checks the operator first; the Worker checks again, so a call that skips Access (a route mistake, a workers.dev host not in the app) still fails. The admin Lambdas still check `role=admin` on our token.

- The Worker verifies the `Cf-Access-Jwt-Assertion` header: RS256 only, key by `kid` from `https://<ACCESS_TEAM_DOMAIN>/cdn-cgi/access/certs` (cached 1 h, refetched on an unknown `kid` at most once a minute; after that an unknown `kid` is 401), `aud` contains `ACCESS_AUD`, `iss` = the team domain, `exp`/`nbf` with 60 s leeway. No or bad token: 401 `{"code":"access_required"}`; certs down: 503 `access_unavailable`; `ACCESS_TEAM_DOMAIN`/`ACCESS_AUD` missing: 500 `edge_misconfigured` (fails closed). Preflights pass without a token (the Access app bypasses `OPTIONS`).
- Bindings (Pulumi): `ACCESS_TEAM_DOMAIN` (`<team>.cloudflareaccess.com`, read from the Zero Trust organization), `ACCESS_AUD` (the app's audience tag). `ACCESS_DISABLED=true` skips the check: local dev and tests only (`wrangler.jsonc`); Pulumi never sets it.
- The admin portal calls the API cross-origin with `credentials: "include"` (`VITE_API_ACCESS=cloudflare`, set by Pulumi). Without a valid Access cookie the call fails; the portal then opens `<api>/admin/access-return?to=<page>` top level (once a minute at most). Access logs the operator in and sets its cookie on the API host; the Worker sends the browser back to `to` (only to an origin in `CORS_ALLOWED_ORIGINS`, else 400 `invalid_return_url`).

Human steps:

1. Zero Trust is active on the account (team name picked once; `deployment/README.md`). The deploy token already has the Access permissions it needs (`deployment/README.md`).
2. `make deploy STACK=<stack>` creates the app; `pulumi stack output adminApiAccessApplicationId` shows it. Check: `curl -i <api>/admin/me` -> 302 to `<team>.cloudflareaccess.com`; then open the admin portal, log in through Access twice (portal, then API on the first call) and see the Workspaces list.
3. Until a custom domain exists, portal (`pages.dev`) and API (`workers.dev`) are different sites, so the Access cookie is a third-party cookie (`SameSite=None`). Browsers that block third-party cookies (Safari, Firefox strict, Chrome with the setting) keep failing: the portal shows `access_required` after one try. Fix: allow cookies for the API host, or move both to one domain (`edgeHostname` = `api.<domain>`, admin on `admin.<domain>`).
4. A new custom domain changes the API host: `pulumi up` updates the app destinations.

## Local dev

```sh
make edge-install
make dev                  # ingest on :8081 (other shell)
make dev-workspace        # workspace on :8082 (other shell)
make edge-dev             # Worker on http://localhost:8787
curl -i http://localhost:8787/workspace/email-check -H 'content-type: application/json' -d '{"email":"a@example.com"}'
META_APP_SECRET=... make replay URL=http://localhost:8787/webhooks/meta/<connection_id>
```

Local origins are not Function URLs, so nothing is signed and no AWS keys are needed. Point the app at the edge with `NEXT_PUBLIC_API_URL=http://localhost:8787`. Without the edge, the frontends call the local servers directly; those add a dev-only CORS layer from `DEV_CORS_ORIGINS` (set by `make dev*`, refused on Lambda and with `APP_ENV=prod`). Deployed Lambdas never set CORS headers.

## Tests

`make edge-lint edge-test` (CI job `edge`). Covers routing, SigV4 against an independent implementation with a fixed clock (canonical request written by hand), raw body passthrough with the signed Meta fixture `backend/features/ingest/tests/fixtures/meta_webhooks/messages_status_sent_with_pricing.json`, headers, CORS, rate limit (fake and the real Miniflare binding).

## Deploy

Pulumi deploys the Worker (`deployment/src/edge.ts`): Worker script `waba-watchdog-<stack>-edge` with bindings `ROUTES`, `CORS_ALLOWED_ORIGINS`, `ACCESS_TEAM_DOMAIN`, `ACCESS_AUD`, secrets `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` (IAM user `waba-watchdog-<stack>-edge-invoker`, access key created by Pulumi), `AUTH_RATE_LIMITER`; the workers.dev subdomain; optionally a custom domain. Do not `wrangler deploy` by hand (it would drift from Pulumi).

```sh
make edge-install
cd deployment
pulumi config set cloudflareAccountId <account id> -s dev
export CLOUDFLARE_API_TOKEN=<token with Workers Scripts:Edit (+ Workers Routes / DNS:Edit for a custom domain)>
cd .. && make deploy STACK=dev   # builds edge/dist/index.js too
```

Custom domain later: `pulumi config set edgeHostname api.<domain>` and `cloudflareZoneId <zone id>`. Then check: `curl -i https://<edge-host>/workspace/email-check -H 'content-type: application/json' -d '{"email":"a@example.com"}'` -> 200; unsigned direct call to the Function URL -> 403.

Rotate the IAM key: `pulumi up --replace 'urn:...:aws:iam/accessKey:AccessKey::edge-invoker-key'` (Worker secret follows in the same update).
