//! Pure domain: Plan catalog, Plan state, usage, use cases, ports. No infra
//! crates, no I/O, no web types. Enforced by `backend/scripts/check-layers.sh`.

pub mod entities {
    pub mod overrides;
    pub mod plan;
    pub mod plan_state;
    pub mod usage;
}
pub mod repositories;
pub mod usecases {
    pub mod current_plan;
    pub mod end_expired_overrides;
    pub mod end_expired_trials;
    pub mod set_override;
    pub mod start_trial;
}
