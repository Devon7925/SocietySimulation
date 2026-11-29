//! The statute book in motion: checking and describing drafts, enacting and
//! repealing, deciding whether an act is lawful, taxes and transfers, legal
//! statuses, and event rules.
//!
//! OWNER: law agent. Contract in docs/DESIGN.md §Law.
//!
//! Layout:
//!  * `index`    - lookup tables over the active statutes (`rebuild`, `applies_at`);
//!  * `ctx`      - scopes and jurisdiction helpers shared by the rest;
//!  * `validate` / `describe` / `manual` - the drafter's side;
//!  * `enact`    - putting statutes into force and striking them;
//!  * `conduct`  - bans and duties (`attempt`, `permitted`, `duty`, `duty_outcome`);
//!  * `fiscal`   - levies, transfers, subsidies, price limits, the mint, treasuries;
//!  * `status`   - legal statuses and how they are gained and lost;
//!  * `events`   - event rules: triggers, selectors and effects;
//!  * `property` - changes of ownership (owners may defy; seizures need enforcers);
//!  * `impact`   - what a rule means to one person in coins a day.
//!
//! Money: nothing here creates or destroys coin except the mint
//! (`Clause::Mint`, counted in `LawState::minted`). Every other movement is
//! between a household and a treasury or between two households.
use crate::statute::*;
use crate::types::*;
use serde::{Deserialize, Serialize};

mod conduct;
mod ctx;
mod describe;
mod enact;
mod events;
mod fiscal;
mod impact;
mod index;
mod manual;
mod property;
mod status;
mod validate;

#[cfg(test)]
mod tests;

pub use conduct::{attempt, duty, duty_clause, duty_outcome, permitted, price_breach, trail_for, would_shirk};
pub use describe::describe;
pub use enact::{enact, repeal};
pub use events::{emit, on_slot};
pub use fiscal::{
    collect_tariff, expected_wage_tax, inheritance_tax, lived_impact, pay_income, price_bounds, price_bounds_at, sale_tax, sale_tax_rate, subsidy, subsidy_rate, tariff_rate,
    treasury_collect, treasury_pay, treasury_shortfall,
};
pub use impact::{direct_impact, status_value};
pub use index::{applies_at, rebuild, Index, Ref};
pub use manual::{manual, manual_examples, Example};
pub use property::{execute_transfer, TransferOutcome};
pub use status::{buy_licence, licence_for, pending_appointments, resolve_appointment, set_status, Licence};
pub use validate::validate;

/// A status that the player, as holder of the appointing office, has yet to confer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingAppointment {
    pub statute: StatuteId,
    pub clause: usize,
    pub status: String,
    /// The office (or body) whose holder appoints.
    pub office: String,
    /// How many more people may be given it (0 = no limit).
    pub vacancies: u32,
}

/// Lookup tables over the active statutes, rebuilt by `rebuild`, plus the
/// few things the law keeps between days.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LawState {
    /// Caches: which clauses bear on which action, levy base, priced thing,
    /// schedule and event. Indices only; rebuilt whenever the statute book
    /// no longer matches its stamp (so it heals itself after a load).
    #[serde(skip)]
    pub index: Index,
    /// Appointments to statuses waiting on the player (see `pending_appointments`).
    pub pending: Vec<PendingAppointment>,
    /// Firms whose manager has decided to keep this week's sales off the books.
    pub off_books: Vec<FirmId>,
    /// Coins struck by `Clause::Mint` since the world began (money created).
    pub minted: f32,
    /// The day whose `revenue_today` / `spending_today` / `shortfall_today` the jurisdictions hold.
    pub books_day: i32,
    /// Day + 1 on which a shortfall was last chronicled (0 = never).
    pub shortfall_noted: i32,
    /// What each jurisdiction's court was before a statute changed it: (statute, jurisdiction, court).
    pub prior_courts: Vec<(StatuteId, JurId, CourtDef)>,
    /// Nesting of event rules firing from within effects (guards against loops).
    #[serde(skip)]
    pub(crate) depth: u8,
}

/// What a statute has cost (negative) or paid (positive) one person.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Impact {
    pub statute: StatuteId,
    /// Coins so far today.
    pub today: f32,
    /// Smoothed coins a day over about a week.
    pub avg: f32,
}

/// Per-person fiscal state (income they have chosen to hide, what they owe).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FiscalState {
    /// Levies (statute, clause) from which they are hiding income this week.
    pub evading: Vec<(StatuteId, u32)>,
    /// Tax hidden so far this week, by levy: (statute, clause, coins).
    pub owed: Vec<(StatuteId, u32, f32)>,
    /// The day each legal status was gained: (status index, day). For statuses that lapse.
    pub status_since: Vec<(u8, i32)>,
    /// Coins lost to or gained from each statute (see `lived_impact`).
    pub impact: Vec<Impact>,
    /// Coins the treasury promised them today and could not pay.
    pub short_today: f32,
}

/// The outcome of someone setting out to do something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// No rule forbids it.
    Lawful,
    /// Forbidden, and they chose to obey. The act does not happen.
    Refrained(StatuteId),
    /// Forbidden; they did it anyway and were not stopped. The act happens.
    Violated(StatuteId),
    /// Forbidden; they tried and were stopped in the act. The act does not happen.
    Stopped(StatuteId),
}
impl Verdict {
    /// Does the act go ahead?
    pub fn proceeds(self) -> bool { matches!(self, Verdict::Lawful | Verdict::Violated(_)) }
}

/// A duty that currently binds a person (from a `Mode::Require` conduct clause).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Duty { pub statute: StatuteId, pub clause: usize }

/// Legal bounds on a price for one buyer / tenant / worker. `min` is 0 when
/// there is no floor and `max` is infinite when there is no ceiling.
/// `statute` / `clause` name the rule that binds (the one `price` breaks, if it breaks one).
#[derive(Clone, Copy, Debug)]
pub struct Bounds { pub min: f32, pub max: f32, pub statute: StatuteId, pub clause: usize }

/// Reserve the next statute id (bills are given their id when introduced, so opinions can refer to them).
pub fn next_id(w: &mut World) -> StatuteId {
    let max = w.statutes.iter().map(|s| s.id.0).chain(w.polity.bills.iter().map(|b| b.statute.id.0)).max().unwrap_or(0);
    StatuteId(max + 1)
}

// ---- time

/// Morning: status gains and losses, transfers, the mint; on the first day of
/// the week, audits, evasion choices and weekly levies. (Event rules with a
/// schedule fire at their own hour from `on_slot`.)
pub fn start_of_day(w: &mut World) {
    index::ensure(w);
    fiscal::open_books(w);
    // Yesterday's tallies have been read by everyone who wanted them.
    for s in w.statutes.iter_mut() {
        s.stats.today_offences = 0;
        s.stats.today_refrained = 0;
    }
    fiscal::fold_impacts(w);
    status::daily(w);
    fiscal::run_mint(w);
    if w.weekday() == 0 {
        fiscal::weekly(w);
    }
    fiscal::pay_transfers(w);
}

/// Night: fold today's offence / compliance counts into each statute's flout
/// rate, and refresh its approval from people's opinions.
pub fn end_of_day(w: &mut World) {
    let day = w.day();
    let mut sums: Vec<(f32, u32)> = vec![(0.0, 0); w.statutes.len()];
    for p in w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE) {
        for (sid, v) in &p.opinions {
            if let Some(i) = w.statutes.iter().position(|s| s.id == *sid) {
                sums[i].0 += *v;
                sums[i].1 += 1;
            }
        }
    }
    for (i, s) in w.statutes.iter_mut().enumerate() {
        if !s.is_active() { continue; }
        let occasions = s.stats.today_offences + s.stats.today_refrained;
        if occasions > 0 {
            let share = s.stats.today_offences as f32 / occasions as f32;
            s.stats.flout_rate = (s.stats.flout_rate * 0.8 + share * 0.2).clamp(0.0, 1.0);
        }
        if sums[i].1 > 0 {
            s.stats.approval = (sums[i].0 / sums[i].1 as f32).clamp(-1.0, 1.0);
        }
    }
}
