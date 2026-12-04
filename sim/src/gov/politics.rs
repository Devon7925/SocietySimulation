//! Politics: what people make of their government and what they do about it. Everything a person decides
//! about government lives here; the institutions that count and carry out those decisions live in the rest of
//! `gov/` (elections and tallies, bill procedure, removals, courts).
//!
//! STATUS: contract. Every function is a STUB that does the least that is safe. v1's sources are
//! `sim/legacy/gov/selection.rs` (`alignment`, `office_worth`, `declare`, `rate`, `form_lists`), `draft.rs`
//! (townspeople's lawmaking by search and forecast), `procedure.rs` (`member_lean`) and `unrest.rs`.
//!
//! The boundary with the institutions
//! ----------------------------------
//!  * The institutions call `will_stand`, `rate_candidate`, `rate_list` and `bill_lean` when they need a
//!    person's choice; they never decide a person's view themselves. A lean or rating is never scripted. It comes
//!    from the person's base preferences, their opinions of statutes (`life`), forecasts of what a bill does to
//!    them (`forecast`), alignment with the candidate, and what they would be paid to think (`enforce::offer_bribe`
//!    is the institutions' to call, before a vote).
//!  * The institutions call `morning` and `night` from `gov::start_of_day` / `end_of_day`, and `fork_night` in
//!    forecasts. Politics introduces bills only through `gov::introduce` and moves removals only through
//!    `gov::move_removal`, and starts challenges only through `gov::bring_challenge`.
//!  * Parties: founding, joining, leaving and list order are decided here (`gov::found_party`, `gov::join_party`
//!    do the bookkeeping, after `law::attempt(FoundParty / JoinParty)`).
//!  * Unrest: protest intentions (`wants_to_protest`, called by `life`), the night's tally into
//!    `GovState::unrest`, uprisings and what a successful one does (it may repeal statutes through `law::repeal`,
//!    rewrite the constitution through `law::enact`, or unseat the government through `gov::seat`; the player may
//!    lose power by this road, and then becomes an observer or lives as a townsperson).
use super::SeatRef;
use crate::polity::PartyId;
use crate::types::*;

/// How closely a person's views of the standing statutes match another's (-1..=1): part of how a voter ranks a
/// candidate. STUB: 0.
pub fn alignment(_w: &World, _voter: PersonId, _candidate: PersonId) -> f32 { 0.0 }
/// What holding a seat would be worth to a person, in wellbeing: the salary, the standing, what they could do
/// with it. Why anyone stands. STUB: 0.
pub fn office_worth(_w: &World, _p: PersonId, _seat: SeatRef) -> f32 { 0.0 }
/// How much a person holds against the government just now (0 = nothing): statutes they have found bad to live
/// under, a life gone worse under a government they do not find rightful. STUB: 0.
pub fn grievance(_w: &World, _p: PersonId) -> f32 { 0.0 }
/// The statutes a person holds against the government, worst first. STUB: none.
pub fn grudges(_w: &World, _p: PersonId) -> Vec<StatuteId> { Vec::new() }
/// Does this person mean to go and protest today? Called by `life` in the daytime; `life` then runs
/// `law::attempt(Protest)`, walks them to the town's heart (`Map::heart`) with `Activity::Protest` and keeps
/// `Civic::protesting` true while they stand there. During an uprising `Civic::rebelling` is set by this module
/// and `life` sends such people there with `Activity::Rebel`. STUB: no.
pub fn wants_to_protest(_w: &mut World, _p: PersonId) -> bool { false }

/// Will this eligible person stand for this seat at the election now called? STUB: no.
pub fn will_stand(_w: &mut World, _p: PersonId, _seat: SeatRef) -> bool { false }
/// How much this voter likes this candidate (any real number; higher is better; the institutions rank by it).
/// `sitting` is whether the candidate holds the seat now. STUB: 0.
pub fn rate_candidate(_w: &mut World, _voter: PersonId, _candidate: PersonId, _sitting: bool) -> f32 { 0.0 }
/// How much this voter likes this party's list. STUB: 0.
pub fn rate_list(_w: &mut World, _voter: PersonId, _party: PartyId) -> f32 { 0.0 }
/// How this person leans on the question now put on this bill (a vote in a body, a referendum, an assent or
/// veto, an override): > 0 for, < 0 against, near 0 indifferent (the institutions treat |lean| below their own
/// threshold as abstaining). STUB: 0.
pub fn bill_lean(_w: &mut World, _p: PersonId, _bill: BillId) -> f32 { 0.0 }

/// Morning (not in forks), after the institutions' own morning: parties form, join, leave and order their
/// lists; holders of proposing seats (and initiative signers) draft and introduce bills; those burdened bring
/// challenges; movers move removals. STUB.
pub fn morning(_w: &mut World) {}
/// Night (not in forks): the day's protest tally, grudges, uprisings and their outcome. STUB.
pub fn night(_w: &mut World) {}
/// Night inside a forecast: the protest tally only (`Unrest::share_yesterday` must be set), no risings. STUB.
pub fn fork_night(_w: &mut World) {}
