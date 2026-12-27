//! Templates domain (Lint for now; Template state, Reclassification and
//! Appeal Pack come with later tickets). No infra, web or I/O crates here
//! (layer rule).

pub mod entities {
    pub mod default_rules;
    pub mod lint;
    pub mod quota;
}
pub mod repositories;
pub mod usecases {
    pub mod lint_template;
    pub mod manage_rules;
    pub mod run_lint;
}
