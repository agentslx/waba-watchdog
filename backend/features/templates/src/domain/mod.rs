//! Templates domain: Lint (rules + AI review), Template state with
//! Reclassification detection and history, Appeal Pack. No
//! infra, web or I/O crates here (layer rule).

pub mod entities {
    pub mod analytics;
    pub mod appeal_pack;
    pub mod default_rules;
    pub mod lint;
    pub mod quota;
    pub mod review;
    pub mod template_state;
}
pub mod repositories;
pub mod usecases {
    pub mod ai_review;
    pub mod appeal_draft;
    pub mod appeal_pack;
    pub mod detect_reclassification;
    pub mod lint_template;
    pub mod llm_review;
    pub mod manage_rules;
    pub mod record_template_state;
    pub mod record_webhook_volume;
    pub mod run_lint;
    pub mod template_analytics;
}
