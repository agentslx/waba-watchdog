//! The Rate Card versions shipped in the repo (`rate_cards/<date>.csv`),
//! built into the binary and seeded into the table at cold start after a
//! deploy (`seed_rate_cards`). A new Meta card: add the CSV and one line.

use crate::domain::usecases::rate_cards::BuiltinRateCard;

pub const BUILTIN_RATE_CARDS: &[BuiltinRateCard] = &[BuiltinRateCard {
    effective_from: "2026-10-01",
    csv: include_str!("../../rate_cards/2026-10-01.csv"),
}];
