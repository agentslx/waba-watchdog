//! Templates domain (Lint: rules + AI review for now; Template state,
//! Reclassification and Appeal Pack come with later tickets). No infra, web
//! or I/O crates here (layer rule).

pub mod entities {
    pub mod default_rules;
    pub mod lint;
    pub mod quota;
    pub mod review;
}
pub mod repositories;
pub mod usecases {
    pub mod ai_review;
    pub mod lint_template;
    pub mod llm_review;
    pub mod manage_rules;
    pub mod run_lint;
}
