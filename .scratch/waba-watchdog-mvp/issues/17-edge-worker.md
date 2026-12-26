# 17 — Edge Worker proxy with SigV4 signing

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** All API calls and Meta webhooks go through a Cloudflare Worker that routes paths to the right Lambda Function URL and signs requests with SigV4, keeping the webhook raw body intact so signature checks still pass.

**Blocked by:** 16

**Status:** ready-for-human (first real deploy: Cloudflare account + token)

- [x] edge/ TypeScript Worker; route table per domain
- [x] SigV4 signing with an IAM user limited to lambda:InvokeFunctionUrl
- [x] Raw body passthrough verified with a signed Meta fixture end to end
- [x] CORS for app/admin origins
- [ ] Miniflare tests for routing and signing; deployed by Pulumi

## Comments

**Done (agent), not deployed.** Last box open: tests and Pulumi resources exist, but nothing was deployed (no AWS / Cloudflare credentials). Docs: `edge/README.md`, `deployment/README.md`.

What exists:
- **Worker** `edge/` (standalone pnpm project, wrangler 4, `aws4fetch`). Logic `src/proxy.ts`. Paths are forwarded unchanged (no `/v1` prefix: backend routes are `/workspace...`, `/webhooks/meta/{id}`). Longest prefix wins on a segment boundary. Unknown path 404 `{"code":"not_found"}`, upstream down 502 `bad_gateway`, body > 6 MB 413, missing AWS secrets 500 `edge_misconfigured`.
- **Route table from the domain list:** new optional `routes: [{prefix, rateLimit?}]` on `DomainSpec` (`deployment/src/domains.ts`). ingest `/webhooks/meta/`, workspace `/workspace` + `/workspace/email-check` (rate limited). A domain without `routes` is not public. Pulumi builds the `ROUTES` JSON binding with the real Function URLs. Local copy in `edge/wrangler.jsonc` `vars.ROUTES` (ports 8081/8082); a deployment test fails if the prefixes differ. **Admin (08) / billing (09): add `routes` to your entry and the same prefix to `edge/wrangler.jsonc`.**
- **SigV4:** service `lambda`, region from the Function URL host. Signed headers only `host;x-amz-content-sha256;x-amz-date` (payload hash of the exact bytes); other headers added unsigned, since Cloudflare can rewrite e.g. `accept-encoding`. Only `*.lambda-url.<region>.on.aws` hosts are signed, so local dev needs no keys. Test checks the `Authorization` header against an independent WebCrypto SigV4 over a hand-written canonical request with a fixed clock (POST + GET with query).
- **Client token:** SigV4 occupies `Authorization`, so the Worker moves the client's `Authorization` to `X-Client-Authorization` (client-sent copy dropped). Backend change (only one): `infra-auth` `bearer()` reads `X-Client-Authorization` first, then `Authorization` (+ extractor test, `infra_auth::CLIENT_AUTHORIZATION`).
- **Headers:** hop-by-hop (also those named in `Connection`) stripped both ways; client `X-Forwarded-*`, `Forwarded`, `X-Real-IP`, `cf-*`, `x-amz-*` dropped; `X-Forwarded-For` = `CF-Connecting-IP`, plus `X-Forwarded-Host/Proto`. `X-Hub-Signature-256`, `content-type`, `user-agent` etc. pass. Lambda may append its own entry to `X-Forwarded-For`: backend should take the first entry.
- **Raw body:** Miniflare test signs `messages_status_sent_with_pricing.json` with the ingest test App Secret and checks the upstream got the same bytes (SHA-256 vs file hash computed in Node), same `X-Hub-Signature-256`, HMAC verifies; plus a non-UTF-8/CRLF body. Also run for real: `wrangler dev` -> local `ingest` + `make replay`: all 9 fixtures x2 -> 200, bad signature -> 401, GET verify returns the challenge, unknown path 404.
- **CORS** at the edge only: preflight 204 for origins in `CORS_ALLOWED_ORIGINS` (Pulumi config `corsAllowedOrigins`, comma list; add the admin origin there), else 403; never `*`; `Allow-Credentials: true` (ready for refresh cookies, ticket 43); methods GET HEAD POST PUT PATCH DELETE, headers Authorization, Content-Type, max-age 600. Upstream `Access-Control-*` headers are dropped and replaced, so the workspace CorsLayer is harmless meanwhile. **Backend should remove:** the `CorsLayer` in `backend/features/workspace/src/lib.rs`, `Config::cors_origins` / `CORS_ALLOWED_ORIGINS` in `workspace/src/config.rs`, `tower-http` `cors` feature if unused, and the `CORS_ALLOWED_ORIGINS` env in `deployment/src/domains.ts`. Local app without the edge then needs `NEXT_PUBLIC_API_URL=http://localhost:8787` (`make edge-dev`).
- **Rate limit:** Workers Rate Limiting binding `AUTH_RATE_LIMITER` (all plans incl. free), 20 req / 60 s per `prefix|IP`, counted per Cloudflare location (abuse brake, not exact). 429 `rate_limited` + `Retry-After: 60`. Mark future `/auth/*` routes (43/44) `rateLimit: true`.
- **Pulumi** `deployment/src/edge.ts`: IAM user `waba-watchdog-<stack>-edge-invoker` + access key; policy `lambda:InvokeFunctionUrl` (cond. `lambda:FunctionUrlAuthType=AWS_IAM`) and `lambda:InvokeFunction` (cond. `lambda:InvokedViaFunctionUrl=true`; AWS requires both for Function URLs created since Oct 2025) on routed functions only. Cloudflare (`@pulumi/cloudflare` 6.25): `WorkersScript` `waba-watchdog-<stack>-edge` (ES module `edge/dist/index.js`, compat date + rate limit read from `wrangler.jsonc`), bindings `ROUTES` (json), `CORS_ALLOWED_ORIGINS`, secrets `AWS_ACCESS_KEY_ID`/`AWS_SECRET_ACCESS_KEY`, `AUTH_RATE_LIMITER`; `WorkersScriptSubdomain` (workers.dev); `WorkersCustomDomain` when `edgeHostname` + `cloudflareZoneId` are set. The edge is only created when config `cloudflareAccountId` is set (else a warning), so the backend deploy still works without Cloudflare. Backend outputs now include `functionArns`. Mock tests: `deployment/test/edge.test.ts` (8).
- **Make/CI:** `make edge-install edge-dev edge-lint edge-test edge-build`; `make deploy-build` now also bundles the Worker. CI job `edge`. Tests: edge 61 (Vitest 5 + `@cloudflare/vitest-plugin`, the renamed `vitest-pool-workers`), deployment 19.

Human steps: Cloudflare account; API token with Workers Scripts:Edit (+ Zone DNS / Workers Routes:Edit for a custom domain) in `CLOUDFLARE_API_TOKEN`; `make edge-install`; `pulumi config set cloudflareAccountId <id> -s dev`; `make deploy STACK=dev`; then `curl` the workers.dev URL (`/workspace/email-check` -> 200, Meta verify GET) and check a direct unsigned Function URL call -> 403. Set the app's `NEXT_PUBLIC_API_URL` and the Meta callback URL to the edge host.

Open:
- `lambda:InvokedViaFunctionUrl` condition key and the dual-permission rule come from the AWS Oct 2025 change; if the first smoke via the edge gets 403, check the key name in the IAM docs (or drop the condition).
- The workers.dev hostname is `<script>.<account-subdomain>.workers.dev`; not a stack output (account subdomain unknown to the program).
- Access key secret is stored in Pulumi state (passphrase-encrypted). Rotation = replace `edge-invoker-key`.
- Ticket 18 (Pages) / admin Access: put the admin origin into `corsAllowedOrigins`.
