//! Pure domain: Plan catalog, Plan state, usage, use cases, ports. No infra
//! crates, no I/O, no web types. Enforced by `backend/scripts/check-layers.sh`.

pub mod entities {
    pub mod plan;
    pub mod plan_state;
    pub mod subscription;
    pub mod usage;
}
pub mod repositories;
pub mod usecases {
    pub mod change_plan;
    pub mod checkout;
    pub mod current_plan;
    pub mod customer_portal;
    pub mod end_expired_trials;
    pub mod handle_payment_event;
    pub mod start_trial;
}
