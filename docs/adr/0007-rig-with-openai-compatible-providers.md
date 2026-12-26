# Rig for LLM agents, used directly, OpenAI-compatible providers only

LLM features (Lint, appeal text, later agents) use the Rig framework directly, without our own wrapper traits — extra layers add complexity for little value. The one real swap point is the provider: we connect through OpenAI-compatible APIs (base URL + key + model in config), never Bedrock- or vendor-specific code, and default to cheap models (e.g. Claude Haiku or a Gemini lite model). Usage cost is ours; users never bring their own key. Rig is 0.x, so its version is pinned exactly.
