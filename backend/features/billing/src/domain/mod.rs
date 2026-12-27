//! Pure domain: Plan catalog, Plan state, usage, use cases, ports. No infra
//! crates, no I/O, no web types. Enforced by `backend/scripts/check-layers.sh`.

pub mod entities {
    pub mod discount;
    pub mod founding;
    pub mod overrides;
    pub mod plan;
    pub mod plan_state;
    pub mod regional_band;
    pub mod subscription;
    pub mod usage;
}
pub mod repositories;
pub mod usecases {
    pub mod change_plan;
    pub mod checkout;
    pub mod current_plan;
    pub mod customer_portal;
    pub mod discounts;
    pub mod end_expired_overrides;
    pub mod end_expired_trials;
    pub mod founding;
    pub mod handle_payment_event;
    pub mod price_band;
    pub mod set_override;
    pub mod start_trial;
}
