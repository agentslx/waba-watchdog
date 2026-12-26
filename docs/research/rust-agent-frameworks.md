# Rust agentic LLM frameworks for waba-watchdog (Lambda, arm64, Claude)

Date: 2026-12-26. Sources: crates.io API, GitHub API, and the published crate source (downloaded
and grepped, not just READMEs). Claims marked **[verify]** come from reading source/docs only and
were not run.

## 0. Key correction to the brief

**Anthropic now has an official Rust SDK.** Crate `anthropic` (>= 0.1.0) is owned by Anthropic,
repo https://github.com/anthropics/anthropic-sdk-rust, Apache-2.0, **public beta**. v0.1.0 was
2026-12-16, v0.5.0 2026-12-22 (5 releases in 1 week = fast churn, expect breaking changes).
The old community `anthropic` 0.0.x is archived. It has a `bedrock` feature (SigV4 IAM auth via
`aws-config`). This changes the recommendation.

## 1. Candidates (metadata as of 2026-12-26)

| Crate | Latest (date) | Stars | License | Kind |
|---|---|---|---|---|
| `anthropic` (official) https://crates.io/crates/anthropic | 0.5.0 (2026-12-22), beta | 248 | Apache-2.0 | Claude API client (+ Bedrock, Vertex, Foundry) |
| `aws-sdk-bedrockruntime` https://github.com/awslabs/aws-sdk-rust | 1.162.0 (2026-12-23) | 3.4k | Apache-2.0 | Raw Bedrock client (Converse) |
| `rig-core` / `rig-bedrock` https://github.com/0xPlaygrounds/rig | 0.48.0-rc.3 (2026-12-21); stable 0.47.2 (2026-12-02) | 9.6k | MIT | Multi-provider framework + agent |
| `strands` (AWS Strands Agents Rust) https://github.com/strands-agents/harness-sdk/tree/main/strands-rs | 0.1.0 (2026-12-01), developer preview | 9.6k (monorepo) | Apache-2.0 [verify license of crate] | Agent loop framework, Bedrock default |
| `genai` https://github.com/jeremychone/rust-genai | 0.8.0-alpha.2 (2026-12-11) | 983 | Apache-2.0/MIT [verify] | Multi-provider client, no agent loop |
| `swiftide` https://github.com/bosun-ai/swiftide | 0.35.1 (2026-12-23) | 824 | MIT | RAG/indexing + agents |
| `adk-rust` https://github.com/zavora-ai/adk-rust | 3.1.0 (2026-12-23) | 817 | Apache-2.0 | Community "ADK" (Google ADK style) |
| `langchain-rust` https://github.com/Abraxas-365/langchain-rust | 8.0.0 (2026-11-03) | 1.4k | MIT | LangChain port |
| `autoagents` https://github.com/liquidos-ai/AutoAgents | 0.4.0 (2026-07-08) | 815 | Apache-2.0 | Multi-agent framework |
| `llm` (graniet) https://github.com/graniet/llm | 1.3.8 (2026-04-19) | 371 | MIT | Unified client + CLI |
| `async-openai` https://github.com/64bit/async-openai | 0.43.0 (2026-11-01) | 2.1k | MIT | OpenAI only - not relevant for Claude |
| `rmcp` (official MCP SDK) https://github.com/modelcontextprotocol/rust-sdk | 3.17.0 (2026-12-22) | 4.3k | see repo | MCP client/server |
| `strands-agents` (peitaosu/strands-rs) | 0.2.0 | 11 | MIT | Unofficial, ignore (official is `strands`) |

## 2. Capability comparison (from crate source)

Legend: Y = present in source, P = partial / via raw params, N = not found, ? = not checked.

| | official `anthropic` | `aws-sdk-bedrockruntime` | `rig` + `rig-bedrock` | `strands` (Rust) | `genai` | `swiftide` | `adk-rust` | `langchain-rust` | `llm` graniet | `autoagents` |
|---|---|---|---|---|---|---|---|---|---|---|
| Anthropic direct | Y | N | Y | Y (feature `anthropic`) | Y | Y | Y | Y | Y | Y |
| Bedrock IAM (SigV4) | Y (`platforms::bedrock`, InvokeModel; `Auth::Default` uses aws-config chain) | Y | Y (uses aws-sdk-bedrockruntime) | Y (default feature) | Y (`bedrock-sigv4` feature, also bearer key) | Y (`aws-bedrock`, aws-sdk) | Y (aws-sdk) | Y (aws-sdk) | Y (aws-sdk) | N |
| Bedrock API used | InvokeModel (native Messages body) | Converse + InvokeModel | Converse | Converse (aws-sdk) | Converse [verify] | Converse | Converse | Converse | Converse [verify] | - |
| Tool use | Y (typed `Tool::for_type::<T>()`, manual loop) | Y (raw) | Y | Y (`#[tool]` macro) | Y | Y | Y | Y | Y | Y |
| Agent loop built-in | N (example loop, no Rust tool runner) | N | Y | Y (+hooks, multiagent, session) | N | Y | Y | Y | partial | Y |
| Streaming | Y | Y | Y | Y | Y | Y | Y | ? | Y | Y |
| Structured output | Y (`messages().parse::<T>()`, schemars) | Y (Converse `outputConfig`) | Y (`output_schema` -> Converse `outputConfig.textFormat`) | Y (`native_output.rs`) | ? | Y (`structured_prompt`) | ? | ? | ? | ? |
| Prompt caching | Y (typed `cache_control`) | Y (`cachePoint`) | Y (`cachePoint`, 1h TTL) | Y (`bedrock_cache.rs`) | Y | N found | Y | Y | Y | N |
| Adaptive thinking + `output_config.effort` | Y typed (`ThinkingConfigParam::Adaptive`, `OutputConfig`) | P (`additional_model_request_fields` Document) | Y - maps `Reasoning::Effort` to `{"thinking":{"type":"adaptive"},"output_config":{"effort":..}}` per model catalog | Y (`thinking_binding.rs`) | Y (adaptive + effort found) | P | Y | P | effort only | effort only |
| Raw extra params | Y (`extra_field(name, value)` on every param type + `Client::post` custom request) | Y | Y (`additional_params` -> `additionalModelRequestFields`) | Y (`additional_request_fields`) | P (capture raw body) | Y | ? | Y (`additional_model_request_fields`) | P (`extra_body`, not on Bedrock) | P (`extra_body`) |
| MCP | N (MCP connector via API only [verify]) | N | Y (`rig-rmcp` crate) | Y (`mcp` feature, rmcp) | N | Y | Y | N | N | ? |
| Tracing / OTel | Y (`tracing`; `opentelemetry-0_33` feature, span per call) | Y (tracing) | Y (`gen_ai.*` semconv spans) | Y (`otel` feature) | ? | Y | ? | ? | ? | ? |
| Mock / test double | Y (`test-util`: `transport::mock::MockHttpClient`, `Message::mock`) | P (smithy mocks) | Y (`test-utils` feature, conformance suites) | Y (`testing::MockModel`) | N | Y | ? | ? | ? | ? |
| TLS | rustls (aws-lc-rs) default; `rustls-no-provider` for ring | rustls (aws-lc-rs) | rustls default | rustls via aws-sdk | rustls default [verify] | rustls | rustls | has native-tls deps [verify] | rustls | rustls |
| Stability | public beta, 0.x weekly | 1.x stable | 0.x, breaking each minor; frequent RCs | developer preview 0.1 | alpha | 0.x | 3.x but young | 8.x, less active | slowing (last Apr 2026) | stale (Jul 2026) |

Notes:
- Official SDK Bedrock docs (src `platforms/bedrock/mod.rs`): auth via `Auth::Default` = aws-config chain
  (env, profile, web identity, container, EC2 IMDS) -> works with Lambda execution role. Also
  `Client::new(&SdkConfig)` so we can reuse our existing `aws_config::load_from_env()`.
  It warns: "For models before Claude 4.7, Bedrock can reject the client's API version" (not an issue for 5.x).
  Model id must be a Bedrock id / inference profile (e.g. `global.anthropic.claude-sonnet-5-5`), not `claude-opus-5-5`.
- Official SDK `Model` enum includes `ClaudeOpus5_5`, `ClaudeHaiku5_5` (and newer `ClaudeOpus5_6`).
- Official SDK also has `bedrock_mantle` and `aws` ("Claude Platform on AWS") platforms - not evaluated [verify what they are].
- Official SDK requires Rust 1.94.1+ and "a C compiler for the default TLS library" (aws-lc-rs).
- rig-bedrock refuses unsafe combos (budget on effort-only models, cache after reasoning turn on
  unknown models) using a model catalog. Good, but if catalog lacks `claude-opus-5-5` on Bedrock
  behavior may differ: "A model the catalog does not list ... gets the newest models' shape" [verify].

## 3. Lambda concerns (all candidates)

- No candidate pulls OpenSSL by default except possibly langchain-rust [verify]. All AWS-based ones
  use rustls + aws-lc-rs. aws-lc-rs needs a C compiler (and cmake/clang on some setups) when
  cross-compiling to `aarch64-unknown-linux-gnu`; `cargo lambda build --arm64` (zig) usually works [verify in spike].
- Binary size / cold start: dominant cost is aws-sdk + aws-config + rustls, which we already have for
  DynamoDB etc. Official `anthropic` with `default-features = false, features = ["bedrock","rustls"]`
  adds reqwest 0.13 + hyper (a 2nd HTTP stack next to aws-smithy's) [verify size]. rig adds rig-core
  (large, many providers compiled as modules - no per-provider features found) [verify size].
- Official SDK default features include `managed-agents` + `log`; disable defaults to cut compile time.

## 4. Recommendation

1. **Provider layer: official `anthropic` crate, `bedrock` platform** (IAM via Lambda role) with
   direct Anthropic API as alternate config. Reasons: first-party, typed support for every Claude
   feature we need (adaptive thinking, `output_config.effort`, structured outputs via `parse::<T>()`,
   prompt caching), `extra_field` escape hatch for anything new, built-in mock transport, OTel feature.
   Same request types for Bedrock and direct API, so switching is a config change.
2. **Agent loop: write our own small loop** (~200 lines) on top of it. Our features are simple:
   (1) linter = single structured-output call; (2) appeal = single text call; (3) advisor = tool
   loop with a few internal tools. The official example `examples/tools.rs` already shows the loop.
   We do not need RAG, vector stores, multi-agent.
3. **Fallback / alternative: `rig` + `rig-bedrock`** if we later want multi-provider or MCP fast.
   It is the most mature Rust framework (9.6k stars, very active, correct adaptive-thinking mapping,
   OTel `gen_ai` spans, test utils, `rig-rmcp`). Cost: 0.x breaking changes every minor, Converse
   abstraction may lag new Claude-only features. Pin exact versions.
4. **Watch: AWS `strands` Rust** - feature-rich (agent loop, `#[tool]`, MCP, OTel, MockModel,
   Bedrock default) but 0.1.0 developer preview from 2026-12-01. Re-evaluate mid-2027.
5. **Skip**: genai (client only, alpha), langchain-rust / llm / autoagents (slower maintenance,
   weaker Claude 5.x param support), adk-rust (young, community), async-openai (OpenAI only),
   swiftide (RAG focus, fine but more than we need).

Because our crate hides the provider behind a trait, choosing official SDK now does not block
swapping to rig/strands later.

## 5. Wrapper crate design sketch (`llm` crate)

```
crates/llm/
  src/lib.rs          // public traits + types (no provider types leak)
  src/provider/anthropic.rs   // impl ChatModel via `anthropic` crate (Bedrock + direct)
  src/agent.rs        // our agent loop over ChatModel + ToolRegistry
  src/structured.rs   // StructuredOutput<T>
  src/testing.rs      // ScriptedModel (feature "test-util")
```

```rust
// ---- config ----
pub enum Backend {
    Bedrock { region: Option<String>, sdk_config: Option<aws_types::SdkConfig> }, // IAM
    AnthropicApi { api_key: secrecy::SecretString },
}
pub struct ModelConfig {
    pub model: ModelId,              // our enum: Opus, Haiku -> mapped to Bedrock profile id / API id
    pub max_tokens: u32,
    pub effort: Option<Effort>,      // Low|Medium|High|... -> output_config.effort
    pub thinking: Thinking,          // Off | Adaptive  (never budget_tokens)
    pub cache_system_prompt: bool,
    pub extra: serde_json::Map<String, serde_json::Value>, // raw passthrough
    pub timeout: Duration,
}

// ---- core model seam (the only thing tests mock) ----
#[async_trait::async_trait]
pub trait ChatModel: Send + Sync {
    async fn complete(&self, req: ChatRequest) -> Result<ChatResponse, LlmError>;
    // optional later: fn stream(...) -> BoxStream<Result<ChatEvent, LlmError>>
}
pub struct ChatRequest { pub system: Vec<SystemBlock>, pub messages: Vec<Message>,
                         pub tools: Vec<ToolSpec>, pub output_schema: Option<serde_json::Value>,
                         pub config: ModelConfig }
pub struct ChatResponse { pub content: Vec<Block>, pub stop: StopReason, pub usage: Usage }

// ---- tools ----
#[async_trait::async_trait]
pub trait Tool: Send + Sync {
    type Input: serde::de::DeserializeOwned + schemars::JsonSchema + Send;
    const NAME: &'static str;
    fn description(&self) -> &str;
    async fn call(&self, input: Self::Input, ctx: &ToolCtx) -> Result<serde_json::Value, ToolError>;
}
// object-safe erased form stored in ToolRegistry: name, json schema, call(Value)->Value
pub struct ToolCtx { pub tenant_id: TenantId, pub request_id: String } // authz scoping!

// ---- structured output ----
pub struct StructuredOutput<T>(PhantomData<T>);
impl<T: DeserializeOwned + JsonSchema> StructuredOutput<T> {
    pub async fn run(model: &dyn ChatModel, req: ChatRequest) -> Result<Parsed<T>, LlmError>;
    // sets output_schema from schemars, parses, validates, one repair retry on parse error
}

// ---- agent ----
pub struct Agent { model: Arc<dyn ChatModel>, system: String, tools: ToolRegistry,
                   max_turns: u32, budget: TokenBudget }
impl Agent {
    pub async fn run(&self, input: Vec<Message>, ctx: ToolCtx) -> Result<AgentOutcome, LlmError>;
    // loop: complete -> if ToolUse: run tools (parallel, timeout each) -> append results -> repeat
    // stops on end_turn / max_turns / token budget / Lambda deadline
}
pub struct AgentOutcome { pub final_text: String, pub transcript: Vec<Message>, pub usage: Usage, pub tool_calls: Vec<ToolCallRecord> }

// ---- testing ----
pub struct ScriptedModel { turns: Mutex<VecDeque<ChatResponse>>, seen: Mutex<Vec<ChatRequest>> }
```

Rules: provider crate types never appear in public API; `LlmError` classifies Throttled / Overloaded /
InvalidRequest / Refusal / ParseError / Timeout so callers can retry; every call emits a `tracing`
span with model, tokens in/out, cache read/write, latency, stop reason (for cost tracking per tenant).
Feature linter = `StructuredOutput<LintReport>` with Haiku; appeal = plain completion with Opus;
advisor = `Agent` with read-only tools scoped by `ToolCtx.tenant_id`.

## 6. Risks

- Official SDK is public beta, 0.x, 5 releases in its first week: breaking changes likely. Mitigate:
  pin exact version, keep all usage inside `provider/anthropic.rs`.
- Official SDK uses Bedrock InvokeModel, not Converse. Fine for Claude-only (native body = full
  feature access). If we want other Bedrock models later, add a Converse adapter (aws-sdk or rig-bedrock).
- Two HTTP stacks (reqwest + aws-smithy) -> bigger binary, a bit slower cold start [verify].
- aws-lc-rs C build on arm64 cross-compile [verify].
- rig/strands churn if we switch later.
- Prompt injection in advisor agent: template text is customer-controlled. Tools must be read-only
  and tenant-scoped in code, not by prompt.
- Lambda timeout: Opus with thinking + tool loop can exceed API Gateway 29 s. Use async job
  (SQS/Step Functions) or response streaming for advisor/appeal [verify latencies].
- Bedrock model access / inference profile ids for `claude-opus-5-5` / `claude-haiku-5-5` in our
  region, and quotas (TPM) [verify].

## 7. Spike checklist (1-2 days)

1. `anthropic = { version = "=0.5.0", default-features = false, features = ["bedrock","rustls","schemars","test-util"] }`
   build with `cargo lambda build --release --arm64`; record binary size and cold-start init time vs. current Lambda.
2. On Lambda with execution role (no keys): Bedrock call to Haiku 5.5 and Opus 5.5 via inference profile id.
   Confirm IAM action needed (`bedrock:InvokeModel`, `InvokeModelWithResponseStream`).
3. Send `thinking: {type: "adaptive"}` + `output_config.effort` on Bedrock; confirm no 400; confirm
   `budget_tokens` is rejected as expected.
4. `messages().parse::<LintReport>()` on Bedrock - does structured output work through InvokeModel on Bedrock?
5. Prompt caching on Bedrock: `cache_control` on system prompt, check `cache_read_input_tokens` on 2nd call.
6. Tool loop with 2 fake tools; unit test with `MockHttpClient` / our `ScriptedModel`, no network.
7. Streaming over Bedrock event stream (only if we need it for appeal UI).
8. OTel/tracing spans visible in CloudWatch / X-Ray.
9. Same spike with `rig-bedrock` (stable 0.47.2) for comparison of size and ergonomics - optional.

## Sources

- https://github.com/anthropics/anthropic-sdk-rust (README, Cargo.toml, examples/bedrock.rs, examples/tools.rs, examples/structured_outputs.rs, src/platforms/bedrock/mod.rs, src/platforms/aws_auth/auth.rs)
- https://crates.io/crates/anthropic , https://docs.rs/anthropic , https://platform.claude.com/docs/en/api/sdks/rust
- https://github.com/0xPlaygrounds/rig , https://crates.io/crates/rig-core , https://crates.io/crates/rig-bedrock , https://crates.io/crates/rig-rmcp (rig-bedrock src/options.rs, src/request.rs)
- https://github.com/strands-agents/harness-sdk (README; strands-rs) , https://crates.io/crates/strands , https://docs.rs/strands
- https://github.com/jeremychone/rust-genai , https://github.com/bosun-ai/swiftide , https://github.com/zavora-ai/adk-rust , https://github.com/Abraxas-365/langchain-rust , https://github.com/liquidos-ai/AutoAgents , https://github.com/graniet/llm , https://github.com/64bit/async-openai
- https://github.com/modelcontextprotocol/rust-sdk , https://github.com/awslabs/aws-sdk-rust
