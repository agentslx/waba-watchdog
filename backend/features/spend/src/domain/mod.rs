//! Spend use cases. No infra, web or I/O crates here (layer rule).

pub mod entities {
    pub mod rate_card;
}
pub mod repositories;
pub mod usecases {
    pub mod price_message;
    pub mod rate_cards;
}
