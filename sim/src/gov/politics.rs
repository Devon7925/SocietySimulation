//! Politics: what people make of their government and what they do about it. Everything a person decides
//! about government lives here; the institutions that count and carry out those decisions live in the rest of
//! `gov/` (elections and tallies, bill procedure, removals, courts).
//!
//! STATUS: written. v1's sources were `sim/legacy/gov/selection.rs` (`alignment`, `office_worth`, `declare`,
//! `rate`, `form_lists`), `draft.rs` (townspeople's lawmaking by search and forecast), `procedure.rs`
//! (`member_lean`) and `unrest.rs`. The parts live in `politics/`:
//!
//!  * `voters`     - whose wellbeing a person reckons with (`care_set`), how they read a change (`reading`), how
//!                   they rate candidates and lists and lean on bills;
//!  * `office`     - what a seat is worth to someone and whether they stand;
//!  * `parties`    - founding, joining, leaving, list order;
//!  * `draft`      - the search over this world's clause space for a bill that serves the drafter and theirs;
//!                   the drafting morning (forecasts commissioned one morning, read the next); removals and
//!                   challenges;
//!  * `unrest`     - grievance and grudges, protest, the night's tally, risings and what they do.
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
//!    rewrite the constitution through `apply_body` / `apply_procedure` / `apply_office`, or unseat the government
//!    through `gov::seat`; the player may lose power by this road, and then becomes an observer or lives as a
//!    townsperson).
//!
//! Cost
//! ----
//! Nothing here walks everyone for every bill. The morning drafts for at most `draft::DRAFTS_A_DAY` people, each
//! over a bounded search (a few hundred drafts, screened on a care set of about ten and on a fixed sample of the
//! town for yields and counts), and commissions forecasts as jobs to be read the next morning. Parties are
//! reconsidered weekly by a bounded sample. Leans on a bill cache each person's first-order impact once per bill.
//! The night walks everyone once (the protest tally). Protest intentions are reckoned once a person a day.
use super::SeatRef;
use crate::polity::PartyId;
use crate::types::*;
use serde::{Deserialize, Serialize};

mod draft;
mod office;
mod parties;
mod unrest;
mod voters;

pub use draft::{bother, candidates, change_of, draft_for, platform, shortlist, survey};
pub use unrest::{expected_crowd, opposed_statutes, protest_against, rising_terms, weigh, RISING_SHARE, UPRISING_DAYS, UPRISING_SHARE};
/// The statutes a person holds against the government, with how strongly, worst first (`unrest::grudges`).
pub fn grudges_weighed(w: &World, p: PersonId) -> Vec<(StatuteId, f32)> { unrest::grudges(w, p) }
pub use voters::{care_set, reading};
pub use parties::{admits as party_admits, judges as party_judges, lawful as party_lawful, party_law, platform_author, registered as party_registered, vetted};
pub(crate) use parties::{charter as charter_party, enforce as enforce_party_law, unchartered as unchartered_party};

/// A draft a townsperson has sat down to and is waiting on forecasts for (commissioned in the morning, read the
/// next morning).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Drafting {
    pub person: PersonId,
    pub jur: JurId,
    /// The finalists, each with the forecast commissioned for it (None if none could be had today).
    pub offered: Vec<(super::Proposal, Option<crate::forecast::JobId>)>,
    /// The slot from which the forecasts may be read.
    pub due: u32,
}

/// A candidate's platform: the bill they would most like to carry in the seat they stand for.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Platform {
    pub person: PersonId,
    pub jur: JurId,
    pub day: i32,
    pub proposal: Option<super::Proposal>,
    /// What it is worth to them, in wellbeing, by their own first reading.
    pub value: f32,
    pub job: Option<crate::forecast::JobId>,
}

/// What politics keeps per person, reckoned at most once a day.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mood {
    /// The day `grievance`, `cause` and `stake` were reckoned for (-1: never).
    pub day: i32,
    pub grievance: f32,
    pub cause: Option<StatuteId>,
    pub cause_weight: f32,
    pub stake: f32,
    /// Times they went out to protest today.
    pub stints: u8,
}

/// Each person's first-order impact of one bill (coins a day, None until reckoned): voters' leans read it, so that
/// a referendum costs one reckoning a person and not one a person for every voter who cares for them.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ImpactCache {
    pub key: u64,
    pub day: i32,
    pub vals: Vec<Option<f32>>,
    // integration:
    /// Everyone's first-order flow of the bill (`voters::flows`), reckoned at once when the entry is made: the
    /// town-wide parts of the reckoning are then worked out once, not once a person.
    #[serde(default)]
    pub direct: Vec<f32>,
}

/// Counts of what townspeople did about their government, for reports and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    pub drafts_begun: u32,
    pub forecasts_asked: u32,
    pub introduced: u32,
    pub repeals_introduced: u32,
    pub refused: u32,
    pub nothing_worth_it: u32,
    pub removals_moved: u32,
    pub challenges: u32,
    pub parties_founded: u32,
    pub joined: u32,
    pub left: u32,
    pub stood: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PoliticsState {
    pub drafting: Vec<Drafting>,
    /// When each townsperson last sat down to draft.
    pub drafted: Vec<(PersonId, i32)>,
    /// Drafts someone weighed and found wanting, and when (not weighed again for a while).
    pub weighed: Vec<(PersonId, u64, i32)>,
    pub platforms: Vec<Platform>,
    /// Indexed by `PersonId` (grown as needed).
    pub moods: Vec<Mood>,
    /// Saved with the world: a value is kept from the moment it was first reckoned that day, and reckoning it
    /// again later (after a load) could give another, so a reloaded town would lean otherwise than the original.
    pub impacts: Vec<ImpactCache>,
    /// The statutes a rising in progress means to strike.
    pub programme: Vec<StatuteId>,
    /// The last day the parties were reconsidered.
    pub party_day: i32,
    /// Platform searches made today (`office::SEARCHES_A_DAY`): the day and the count.
    pub searches: (i32, u32),
    /// Protests remarked in the chronicle: the statute, the day, how many were out.
    pub noted: Vec<(StatuteId, i32, u32)>,
    pub tally: Tally,
}

/// How closely a person's views of the standing statutes match another's (-1..=1): part of how a voter ranks a
/// candidate. Their opinions where they have them (`life`); where they have none, what the statute has done to
/// each of them as recorded (`law::lived_impact`) - two people a levy both pay see it alike.
pub fn alignment(w: &World, voter: PersonId, candidate: PersonId) -> f32 { voters::alignment(w, voter, candidate) }
/// What holding a seat would be worth to a person, in wellbeing: the salary against their usual income, the
/// standing, what they could do with it (the bill they would carry), less the bother and the danger.
/// Why anyone stands.
pub fn office_worth(w: &World, p: PersonId, seat: SeatRef) -> f32 { office::office_worth(w, p, seat) }
/// How much a person holds against the government just now (0 = nothing): statutes they have found bad to live
/// under, a life gone worse under a government they do not find rightful.
pub fn grievance(w: &World, p: PersonId) -> f32 { unrest::grievance(w, p) }
// integration:
/// Would `follower` take up arms behind `commander` (to seize an office by force, or to hold it)? Their regard for
/// the commander, and what the cause asks of them: behind one who holds office, their loyalty to the government
/// as it stands (`unrest::loyalty`: pay, duty, trust, wages owed) and their taste for order, against the grievance
/// they hold; behind one who holds none, that grievance and their nerve for a gamble, against that loyalty.
pub fn follows(w: &World, follower: PersonId, commander: PersonId) -> bool { unrest::follows(w, follower, commander) }
/// The statutes a person holds against the government, worst first.
pub fn grudges(w: &World, p: PersonId) -> Vec<StatuteId> { unrest::grudges(w, p).into_iter().map(|(s, _)| s).collect() }
/// Does this person mean to go and protest today? Called by `life` in the daytime; `life` then runs
/// `law::attempt(Protest)`, walks them to the town's heart (`Map::heart`) with `Activity::Protest` and keeps
/// `Civic::protesting` true while they stand there. During an uprising `Civic::rebelling` is set by this module
/// and `life` sends such people there with `Activity::Rebel`.
pub fn wants_to_protest(w: &mut World, p: PersonId) -> bool {
    match w.gov.minds.protests { Some(f) => f(w, p), None => unrest::wants_to_protest(w, p) }
}

/// Will this eligible person stand for this seat at the election now called? When the seat is worth more to them
/// than the bother and the risk, weighed by how likely they are to win it.
pub fn will_stand(w: &mut World, p: PersonId, seat: SeatRef) -> bool { office::will_stand(w, p, seat) }
/// How much this voter likes this candidate (any real number; higher is better; the institutions rank by it).
/// `sitting` is whether the candidate holds the seat now.
pub fn rate_candidate(w: &mut World, voter: PersonId, candidate: PersonId, sitting: bool) -> f32 { voters::rate_candidate(w, voter, candidate, sitting) }
/// How much this voter likes this party's list.
pub fn rate_list(w: &mut World, voter: PersonId, party: PartyId) -> f32 { voters::rate_list(w, voter, party) }
/// How this person leans on the question now put on this bill (a vote in a body, a referendum, an assent or
/// veto, an override): > 0 for, < 0 against, near 0 indifferent (the institutions treat |lean| below their own
/// threshold as abstaining). Within -1..=1.
pub fn bill_lean(w: &mut World, p: PersonId, bill: BillId) -> f32 { voters::bill_lean(w, p, bill) }

/// Morning (not in forks), after the institutions' own morning: parties form, join, leave and order their
/// lists; holders of proposing seats (and initiative signers) draft and introduce bills; those burdened bring
/// challenges; movers move removals.
pub fn morning(w: &mut World) {
    if w.is_fork() { return; }
    unrest::morning(w);
    crate::engine::probe("gov: unrest::morning");
    parties::morning(w);
    crate::engine::probe("gov: parties::morning");
    draft::morning(w);
    crate::engine::probe("gov: draft::morning");
}
/// Night (not in forks): the day's protest tally, grudges, uprisings and their outcome.
pub fn night(w: &mut World) {
    if w.is_fork() { return; }
    unrest::night(w);
}
/// Night inside a forecast: the protest tally only (`Unrest::share_yesterday` must be set), no risings.
pub fn fork_night(w: &mut World) { unrest::fork_night(w); }

/// The person's day-cache, reckoned afresh on a new day.
pub(crate) fn mood_mut(w: &mut World, p: PersonId) -> &mut Mood {
    let n = w.persons.len();
    if w.politics.moods.len() < n { w.politics.moods.resize(n, Mood { day: -1, ..Default::default() }); }
    &mut w.politics.moods[p.ix()]
}
