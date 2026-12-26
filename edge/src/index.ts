// Cloudflare Worker entry: `api.<domain>` (or `*.workers.dev`) -> domain
// Lambda Function URLs, signed SigV4 (ADR-0004). Logic: proxy.ts.

import { handle, type Env } from "./proxy.js";

export default {
  fetch(request, env) {
    return handle(request, env, { fetch: (r) => fetch(r), now: () => new Date() });
  },
} satisfies ExportedHandler<Env>;
