//! Monetary policy (`Task::Policy`): a central bank's governor - the holder of the office at its head - reads
//! each week what the bank can see against the mandate the law gives it, sets the daily rate the bank lends at
//! (within the bounds the law sets; it pays half of it on deposits), and issues coin into the bank's till or
//! withdraws it from there (`World::mint`/`World::sink` through the mint's door), up to the law's weekly limit.
//!
//! What the bank can see: the town's prices and what sold (`Stats::price`, `Stats::sold`), weighed in a basket fixed
//! by what sold the week it first looked; the share of working-age adults without work; the price of a pegged good.
//! How hard the governor leans against what they see is theirs (`decide::monetary_stance`): the reading of anyone
//! (with its error) and their caution. A bank with nobody at its head holds its rate and issues nothing. A governor
//! with a long term who may be removed only with difficulty is as independent as the law makes them.
use crate::types::*;
use serde::{Deserialize, Serialize};

/// A central bank's policy as it stands.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Policy {
    pub firm: FirmId,
    /// The daily rate it lends at now.
    pub rate: f32,
    /// What each good weighs in its basket (what sold the week it first looked).
    #[serde(default)]
    pub basket: Vec<f32>,
    /// The basket's price, weekly: (day, level).
    #[serde(default)]
    pub levels: Vec<(i32, f32)>,
    /// Coin issued and withdrawn since it began.
    #[serde(default)]
    pub issued: f32,
    #[serde(default)]
    pub withdrawn: f32,
    #[serde(default)]
    pub last_day: i32,
    /// Its latest decisions: (day, what it saw against the mandate, the gap (+ too loose), the rate set, coin issued (+) or withdrawn (-)).
    #[serde(default)]
    pub decisions: Vec<(i32, f32, f32, f32, f32)>,
}

/// The rate a central bank lends at now, if `firm` is one.
pub fn policy_rate(w: &World, firm: FirmId) -> Option<f32> { w.public.policies.iter().find(|p| p.firm == firm).map(|p| p.rate) }
