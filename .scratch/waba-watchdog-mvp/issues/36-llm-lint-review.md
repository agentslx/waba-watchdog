# 36 — LLM Lint review with Rig

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Lint adds an LLM review on top of the rules, run by the product (no user key), through any OpenAI-compatible provider set by config, as an async job the UI follows until done.

**Blocked by:** 35

**Status:** ready-for-agent

- [ ] Rig used directly, pinned version; provider = base URL + key + model from config; cheap default model
- [ ] Structured output for findings; merged with rule findings
- [ ] Async job: start → poll/stream result; timeouts handled
- [ ] Spike checks: arm64 Lambda build, structured output works with chosen model
- [ ] Tests with a scripted fake provider
