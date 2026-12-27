# Recipient Hash key (`phone_hash_key`)

`ingest` never keeps an end-user phone number. Before a Meta webhook is stored or turned into Observations (`sanitize_webhook`):

- `messages[].from` and `contacts[].wa_id` (and profile names, Meta's business-scoped user ids) are dropped.
- `statuses[].recipient_id` becomes `recipient_country` (ISO 3166 alpha-2 from the `phonenumber` crate; left out when not certain) and `recipient_hash` (the Recipient Hash).
- `statuses[].id` and `messages[].id` (Meta's `wamid`, base64 that often embeds the recipient's number) become `"<key version>:<hex of the first 16 bytes of HMAC-SHA256(key, "wamid" 0x00 workspace_id 0x00 wamid)>"`. Stable per Workspace and key, so dedupe and per-message billing still match. A key rotation also changes these: a status that arrives after the switch for a message sent before it counts as a new message (at most one extra record per message in flight).

Recipient Hash = `"<key version>:<hex of the first 16 bytes of HMAC-SHA256(key, workspace_id 0x00 number)>"` (`features/ingest/src/domain/entities/recipient.rs`). Same recipient + same Workspace + same key = same hash; other Workspaces get other hashes. Consumers compare hashes for equality only.

Phone numbers have little entropy: anyone with the key can hash every possible number and reverse a hash. So the key is a secret, different per stack, and never in code or logs.

## Where it lives

| Where | Value |
|---|---|
| Local (`make dev`, `make test`) | env `PHONE_HASH_KEY`, fake value exported by the `Makefile` |
| AWS | SSM SecureString `/waba-watchdog/<stack>/phone_hash_key`, from Pulumi config secret `phoneHashKey` (required, `deployment/src/domains.ts`); only the `ingest` Lambda may read it |
| Tests | fake keys in `features/ingest/tests` |

Format: `"<version>:<base64 of >= 32 random bytes>"`, version a positive integer.

## Create (once per stack)

```sh
cd deployment
pulumi config set --secret phoneHashKey "1:$(openssl rand -base64 32)" -s dev
make deploy STACK=dev
```

`ingest` reads the key at cold start and refuses to start without a valid one.

## Rotate

Rotate only if the key may have leaked. There is no keyring: old hashes are never checked again, so only the new key is needed.

```sh
pulumi config set --secret phoneHashKey "2:$(openssl rand -base64 32)" -s <stack>   # higher version
make deploy STACK=<stack>
```

Effect: from the new cold start on, every recipient gets a new hash (prefix `2:`). Hashes with different versions never compare equal, so per-recipient counts (Frequency-Cap Failures per user, service windows) restart at the switch. These windows are short (15 minutes to one month), so the gap closes on its own. Raw payloads with old hashes expire after 30 days. Lambdas still warm keep the old key until they restart; that is harmless.

A leaked old key still reverses the old hashes it made (stored raw payloads, up to 30 days). After a leak, rotate and treat those payloads as exposed.

## Lose

Losing the key loses nothing that must be kept: set a new one (next version) as in "Rotate".
