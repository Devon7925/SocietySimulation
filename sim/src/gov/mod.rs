//! Government as institutions: offices and bodies and how they are filled,
//! how bills become law, how townspeople in office legislate, and how
//! governments fall.
//!
//! OWNER: gov agent. Contract in docs/DESIGN.md §Government.
//!
//! Nothing here gives anyone a political view. Whether a person stands for an
//! office, how they rank candidates, how they vote on a bill, what they draft
//! and whether they take to the streets are all worked out from their base
//! preferences, their opinions of the statutes they live under (kept by
//! `life`) and what a change is forecast to do to their wellbeing.
//!
//! * `constitution` - jurisdictions, offices, bodies, procedures; seating and unseating.
//! * `selection`    - every way a seat can be filled; elections.
//! * `tally`        - the voting methods, as pure functions.
//! * `procedure`    - bills: proposing, steps, veto and override, assent.
//! * `draft`        - townspeople searching the space of statutes for bills that serve them.
//! * `unrest`       - protest, uprisings and their settlement.
use crate::polity::*;
use crate::statute::*;
use crate::types::*;
use serde::{Deserialize, Serialize};

mod constitution;
pub mod draft;
mod procedure;
mod selection;
pub mod tally;
mod unrest;
#[cfg(test)]
mod tests;

pub use draft::Proposal;
pub use procedure::{next_sitting, sitting_days, sits_on};
pub use selection::{alignment, office_worth, pending_appointments, player_appoint};
pub use tally::Ballot;
pub use unrest::{grievance, grudges, protest_against, stake_in_change};

/// An office or a body: something a person can be seated in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum SeatRef {
    Office(OfficeId),
    Body(BodyId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElectionPhase {
    /// Names are being put forward; polling is on `poll_day`.
    #[default]
    Nominations,
    /// Polls are open (or will open) on `poll_day`.
    Polling,
    /// Nobody had a majority: the two leaders meet again on `poll_day`.
    SecondRound,
}

/// Someone standing in an election.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub person: PersonId,
    /// What the seat is worth to them (why they stand).
    pub worth: f32,
    /// The bill they would most like to introduce if seated.
    pub platform: Option<Proposal>,
    /// What that bill is forecast to do to each person's wellbeing, by `PersonId` (empty if they have no platform).
    #[serde(default)]
    pub outlook: Vec<f32>,
    /// Whether the outlook has been taken from a forecast yet (until then it is the platform's plain first-order effect).
    #[serde(default)]
    pub foreseen: bool,
    /// For proportional elections: which list they stand on.
    #[serde(default)]
    pub list: u16,
}

/// An election in progress, from the call to the count.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Election {
    pub id: u32,
    pub seat: SeatRef,
    pub jur: JurId,
    /// For bodies elected by ward: the ward this contest is for.
    pub ward: Option<JurId>,
    pub seats: u32,
    /// True if every sitting member is up (end of term) rather than vacancies only.
    pub full: bool,
    pub method: VoteMethod,
    pub franchise: Expr,
    pub weight: Expr,
    pub candidacy: Expr,
    pub called_day: i32,
    pub poll_day: i32,
    pub phase: ElectionPhase,
    pub candidates: Vec<Candidate>,
    /// Lists for a proportional election: candidate numbers in the order they take seats.
    #[serde(default)]
    pub lists: Vec<Vec<u16>>,
    #[serde(default)]
    pub ballots: Vec<Ballot>,
    #[serde(default)]
    pub voted: Vec<PersonId>,
    /// The two candidates (by number) in a second round.
    #[serde(default)]
    pub runoff: Option<(u16, u16)>,
}

/// A seat the player (or the person they are living as) must fill by choosing someone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingAppointment {
    pub seat: SeatRef,
    /// Name of the office in whose gift the seat lies.
    pub by: String,
    pub since_day: i32,
}

/// Where a bill stands beyond its ordinary steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Working through the steps of the procedure.
    #[default]
    Steps,
    /// Every step passed; an office holder may still forbid it.
    Veto,
    /// Vetoed; a body may overrule the veto.
    Override,
}

/// What this module keeps about a bill in progress, beside `polity::Bill`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BillMeta {
    pub bill: BillId,
    pub stage: Stage,
    /// The day the vote of the current step is held (a sitting day or polling day); `i32::MIN` if not yet fixed.
    pub opens_day: i32,
    /// How the last decisive step went ("vote of the Council"): becomes `Statute::passed_by`.
    pub last: String,
}

/// Which ward a member of a ward-elected body sits for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WardSeat {
    pub body: BodyId,
    pub ward: JurId,
    pub member: Actor,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Uprising {
    pub began_day: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Unrest {
    /// Adults seen protesting at the last hourly look.
    pub out_now: u32,
    /// Share of adults who were out in protest yesterday.
    pub share_yesterday: f32,
    /// Consecutive days on which a large share was out.
    pub streak: u32,
    /// No new uprising before this day.
    pub quiet_until: i32,
    pub uprising: Option<Uprising>,
    /// Uprisings so far, and how many of them toppled the government.
    pub risings: u32,
    pub toppled: u32,
    /// The statutes people stood in the plaza against yesterday, each with the share of adults out against it, largest first.
    pub causes: Vec<(StatuteId, f32)>,
    /// Protests already remarked on in the chronicle: the statute, the day, and how many were out.
    pub noted: Vec<(StatuteId, i32, u32)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GovState {
    pub elections: Vec<Election>,
    pub next_election: u32,
    /// Appointments waiting on the player. See [`pending_appointments`] and [`player_appoint`].
    pub appointments: Vec<PendingAppointment>,
    pub bill_meta: Vec<BillMeta>,
    /// Who last held each office that now stands vacant (for inheritance and co-optation).
    pub last_holders: Vec<(OfficeId, Actor)>,
    pub ward_seats: Vec<WardSeat>,
    /// Seats that could not be filled: do not try again before the given day.
    pub retry: Vec<(SeatRef, Option<JurId>, i32)>,
    /// The day each townsperson last sat down to draft a bill.
    pub drafted: Vec<(PersonId, i32)>,
    /// Those at their drafting today, each some way through it (see `draft::on_slot`).
    pub drafting: Vec<draft::Drafting>,
    /// Drafts weighed and found not worth carrying: who weighed what (`draft::key_of`), and on which day.
    pub weighed: Vec<(PersonId, u64, i32)>,
    pub unrest: Unrest,
}

/// Per-person civic state (candidacies, how they voted, protest and revolt intentions).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Civic {
    /// Standing in the plaza in protest right now.
    pub protesting: bool,
    /// In open revolt.
    pub rebelling: bool,
    /// Seen out in protest at some point today.
    #[serde(default)]
    pub out_today: bool,
    /// Consecutive days on which they were out.
    #[serde(default)]
    pub days_out: u32,
    /// The level of wellbeing they have grown used to (a slow average), against which a fall is felt.
    #[serde(default)]
    pub accustomed: f32,
    #[serde(default)]
    pub accustomed_set: bool,
    /// Times they have gone out to protest today.
    #[serde(default)]
    pub stints_today: u8,
    /// The statute they are out against, if it is one in particular.
    #[serde(default)]
    pub cause: Option<StatuteId>,
}

// ---- constitution (called by `law::enact`, `worldgen`, and uprisings)
/// Add a jurisdiction (or return the one already bearing the name). The first
/// one made without a parent becomes the town. This does not make a ward:
/// a ward also needs a street place, so whoever lays out the map registers
/// wards in `Polity::wards` itself.
pub fn create_jurisdiction(w: &mut World, name: &str, parent: Option<JurId>) -> JurId { constitution::create_jurisdiction(w, name, parent) }
/// Create or replace (by name) an office in `jur`.
pub fn apply_office(w: &mut World, jur: JurId, def: &OfficeDef, source: Option<StatuteId>) -> OfficeId { constitution::apply_office(w, jur, def, source) }
pub fn apply_body(w: &mut World, jur: JurId, def: &BodyDef, source: Option<StatuteId>) -> BodyId { constitution::apply_body(w, jur, def, source) }
pub fn apply_procedure(w: &mut World, jur: JurId, def: &ProcedureDef) { constitution::apply_procedure(w, jur, def) }
/// Abolish an office or body by name. True if one was found.
pub fn abolish(w: &mut World, jur: JurId, name: &str) -> bool { constitution::abolish(w, jur, name) }
/// Put someone in an office (or vacate it with None). `how` is for the chronicle: "elected", "appointed"...
pub fn seat(w: &mut World, office: OfficeId, holder: Option<Actor>, how: &str) { constitution::seat(w, office, holder, how) }

// ---- lawmaking
/// May this actor introduce a bill in `jur`? (They hold a proposing office, sit
/// in a proposing body, hold a decree power, or an initiative is open to them.)
pub fn can_propose(w: &World, a: Actor, jur: JurId, constitutional: bool) -> bool { procedure::can_propose(w, a, jur, constitutional) }
/// Introduce a bill. With a decree power it becomes law at once; otherwise it
/// starts down the jurisdiction's procedure. Err explains why it cannot be introduced.
pub fn introduce(w: &mut World, s: Statute, sponsor: Actor, kind: BillKind, target: Option<StatuteId>) -> Result<BillId, String> { procedure::introduce(w, s, sponsor, kind, target) }
/// The player (or the person they are playing) answers a pending assent / veto decision.
pub fn player_assent(w: &mut World, bill: BillId, approve: bool) -> Result<(), String> { procedure::player_assent(w, bill, approve) }
/// Is `p` entitled to vote in the step this bill is at?
pub fn may_vote(w: &World, p: PersonId, bill: BillId) -> bool { procedure::may_vote(w, p, bill) }
/// Record a ballot cast in person at the town hall (called by `life` when someone goes to vote).
pub fn cast_ballots(w: &mut World, p: PersonId) {
    if w.is_fork() || p.ix() >= w.persons.len() { return; }
    procedure::cast(w, p);
    selection::cast(w, p);
}
/// Is there anything open today that `p` may vote on (bills or elections) and has not yet?
pub fn has_ballot(w: &World, p: PersonId) -> bool {
    if w.is_fork() || p.ix() >= w.persons.len() { return false; }
    procedure::has_ballot(w, p) || selection::has_ballot(w, p)
}

// ---- unrest
/// Does this person mean to go and protest today? Called by `life` in the
/// daytime; `life` then runs `law::attempt(Protest)`, walks them to the plaza
/// with `Activity::Protest` and keeps `Civic::protesting` true while they stand there.
/// During an uprising `Civic::rebelling` is set by this module and `life`
/// sends such people to the plaza with `Activity::Rebel`.
pub fn wants_to_protest(w: &mut World, p: PersonId) -> bool { unrest::wants_to_protest(w, p) }

// ---- player
/// Start or stop living as a townsperson. Err if not allowed (the player holds office, the person is dead...).
pub fn possess(w: &mut World, p: Option<PersonId>) -> Result<(), String> {
    let Some(p) = p else {
        w.polity.player.possessing = None;
        w.polity.player.overrides = Overrides::default();
        return Ok(());
    };
    if let Some(o) = w.polity.offices_of(Actor::Player).first() {
        return Err(format!("you still hold the office of {}", w.polity.office(*o).def.name));
    }
    if let Some(b) = w.polity.bodies_of(Actor::Player).first() {
        return Err(format!("you still sit on the {}", w.polity.body(*b).def.name));
    }
    let Some(per) = w.persons.get(p.ix()) else { return Err("there is no such person".into()) };
    if !per.alive { return Err(format!("{} is dead", per.full_name())); }
    if !per.present { return Err(format!("{} has left the town", per.full_name())); }
    if !w.is_adult(p) { return Err(format!("{} is still a child", per.full_name())); }
    w.polity.player.possessing = Some(p);
    w.polity.player.overrides = Overrides::default();
    Ok(())
}

/// The player's life as a townsperson ends when that person dies or leaves.
fn release_the_departed(w: &mut World) {
    if let Some(p) = w.polity.player.possessing {
        let gone = w.persons.get(p.ix()).map(|x| !x.present || !x.alive).unwrap_or(true);
        if gone {
            w.polity.player.possessing = None;
            w.polity.player.overrides = Overrides::default();
        }
    }
}

// ---- time
/// Morning: terms ending, selections due, sessions of bodies, townspeople drafting bills, bills advancing.
pub fn start_of_day(w: &mut World) {
    if w.is_fork() { return; }
    release_the_departed(w);
    selection::morning(w);
    constitution::pay_salaries(w);
    procedure::morning(w);
    draft::morning(w);
    procedure::prune(w);
}
/// Every slot: polls closing, assents falling due.
pub fn on_slot(w: &mut World) {
    if w.is_fork() { return; }
    procedure::on_slot(w);
    selection::on_slot(w);
    draft::on_slot(w);
    unrest::on_slot(w);
}
/// Inside a forecast there is no politics - no bills, no elections, no risings -
/// but the parts of government that are only people being paid and people
/// standing in the plaza go on, so that a forecast shows what an empty
/// treasury or a hated rule does to them. `forecast` calls these as it runs
/// a fork ahead: after the first slot of each day, after every slot, and
/// after the last slot of each day.
pub fn fork_morning(w: &mut World) { constitution::pay_salaries(w); }
pub fn fork_slot(w: &mut World) { unrest::on_slot(w); }
pub fn fork_night(w: &mut World) { unrest::tally(w); }
/// Night: protest and unrest tallies, uprisings and their outcome.
pub fn end_of_day(w: &mut World) {
    if w.is_fork() { return; }
    release_the_departed(w);
    unrest::end_of_day(w);
}
