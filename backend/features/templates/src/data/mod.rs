//! Repository implementations. Member rows belong to the `workspace`
//! feature and are read through its `directory` read model; audit entries
//! belong to `infra-audit`. The AI Lint model call is `llm_datasource`
//! (Rig); its job and usage reports go over the event bus (`review_events`).

pub mod datasources {
    pub mod analytics_datasource;
    pub mod appeal_datasource;
    pub mod db_datasource;
    pub mod llm_datasource;
    pub mod template_state_datasource;
}
pub mod analytics_impl;
pub mod appeal_impl;
pub mod feature_flags;
pub mod graph_analytics;
pub mod repository_impl;
pub mod review_events;
pub mod template_state_impl;
