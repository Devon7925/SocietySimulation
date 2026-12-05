//! Government as institutions: offices and bodies and how they are filled,
//! parties, how bills become law, how townspeople in office legislate, how
//! statutes are challenged in court, and how governments fall.
//!
//! STATUS: contract and skeleton. Bodies marked REAL already work (the
//! constitution's bookkeeping, decrees, salaries, parties, possession);
//! bodies marked STUB do the least that is safe (no elections are held, no
//! bill advances, nobody protests). v1's implementation is in
//! `sim/legacy/gov/` - `constitution`, `selection`, `tally`, `procedure`,
//! `draft`, `unrest` - and carries over, widened as below.
//!
//! Nothing here gives anyone a political view. Whether a person stands for an
//! office, joins a party, how they rank candidates, how they vote on a bill,
//! what they draft, whether they bring a challenge and whether they take to
//! the streets are all worked out from their base preferences, their
//! opinions of the statutes they live under (kept by `life`) and what a
//! change is forecast to do to their wellbeing.
//!
//! What this module owns
//! ---------------------
//!  * `Polity::{jurisdictions (their creation and procedures), offices, bodies, parties, bills, player}`;
//!  * `Person::civic`; `World::gov`.
//!
//! What is new since v1 (types in `statute.rs` / `polity.rs`; the counting is this module's to write)
//! ------------------------------------------------------------------------------------------------
//!  * **Seat groups.** A body is one or more `SeatGroup`s (`BodyDef::seat_groups`), each with its own selection,
//!    constituency (at large, each district, named districts, apportioned by measure), roll, and perhaps
//!    staggered classes. A voter casts one ballot for each group whose roll they are on. Compensatory groups are
//!    filled last, so that the whole body matches that group's list vote (threshold, waiver, overhang as its
//!    `VoteMethod::Proportional` says). `Body::seats` records who sits where; `Body::apportion` how many seats
//!    each district returns (reckon it at creation and every `reapportion_days`; `districts_redrawn` when lines move).
//!  * **Parties** are standing associations (`Polity::parties`, `Civic::party`) with a list order and no creed.
//!    People found and join them when that serves them (a seat is likelier, the platform is one they gain by);
//!    `law::attempt(FoundParty / JoinParty)` applies.
//!  * **Indirect election** through a college (`Selection::Indirect`), appointment with consent, term limits
//!    (`Office::served`, `Body::served`), removal by steps (`OfficeDef::removal`: confidence, impeachment and
//!    trial, recall), early dissolution (`OfficeDef::may_dissolve`), vetoes several bodies must override
//!    (`VetoDef::required`), ratification by districts (`Step::Districts`), decrees confined to named matters.
//!  * **Judicial review.** Where a jurisdiction's court may review, a person burdened by a statute may challenge
//!    it (`bring_challenge`); the judges hear it (`hear_challenge`) and strike what offends, if they will.
//!  * **Lobbying.** A member's vote is an official's discretion like any other: `enforce::offer_bribe`.
//!  * Townspeople's bills are drawn from the wider clause space: the search enumerates over this world's goods,
//!    levy bases, works and hazards, never a fixed list.
//!
//! Forecasts are jobs now: a legislator commissions one in the morning (`forecast::request`, due the next
//! morning) and reads it then; see `forecast.rs`. Inside a fork there is no politics (see `fork_*` below).
use crate::polity::*;
use crate::statute::*;
use crate::types::*;
use crate::{forecast, law};
use serde::{Deserialize, Serialize};

pub mod coalition;
pub mod procedure;
pub mod review;
pub mod select;
pub mod tally;

/// An office or a body: something a person can be seated in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum SeatRef {
    Office(OfficeId),
    Body(BodyId),
}

/// A bill someone would introduce: what a candidate's platform or a drafter's morning comes to.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Proposal {
    pub kind: BillKind,
    pub statute: Statute,
    pub target: Option<StatuteId>,
}

/// One ballot, as the counting methods read it (`tally`, as pure functions over these).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ballot {
    pub voter: PersonId,
    /// Candidates (by number in the election) in order of preference; for approval voting, those approved.
    pub ranking: Vec<u16>,
    /// For a list vote: the list chosen.
    pub list: Option<u16>,
    pub weight: f32,
}

/// A seat the player (or the person they are living as) must fill by choosing someone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingAppointment {
    pub seat: SeatRef,
    /// Name of the office in whose gift the seat lies.
    pub by: String,
    pub since_day: i32,
}

/// What a court made of a challenge.
#[derive(Clone, Debug, PartialEq)]
pub enum Ruling {
    /// It stands.
    Upheld,
    /// These clauses of it are struck (`law::strike` has been called for each).
    Struck(Vec<usize>),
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
    /// Share of adults who were out in protest yesterday. (`forecast` reads this from its forks.)
    pub share_yesterday: f32,
    /// Consecutive days on which a large share was out.
    pub streak: u32,
    /// No new uprising before this day.
    pub quiet_until: i32,
    pub uprising: Option<Uprising>,
    /// Uprisings so far, and how many of them toppled the government.
    pub risings: u32,
    pub toppled: u32,
    /// The statutes people stood out against yesterday, each with the share of adults out against it, largest first.
    pub causes: Vec<(StatuteId, f32)>,
}

/// Extend freely (elections in progress, bill stages, drafting state: see v1's `GovState`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GovState {
    /// Appointments waiting on the player. See [`pending_appointments`] and [`player_appoint`].
    pub appointments: Vec<PendingAppointment>,
    /// Who last held each office that now stands vacant (for inheritance and co-optation).
    pub last_holders: Vec<(OfficeId, Actor)>,
    pub unrest: Unrest,
    /// Elections called and not yet counted.
    pub elections: Vec<select::Election>,
    pub next_election: u32,
    /// Some poll (an election or a vote of the people) is open today.
    pub polls_today: bool,
    /// The earliest slot at which a poll, a sitting, a hearing or an awaited assent falls due (`on_slot` does
    /// nothing before it).
    pub next_due: u32,
    /// Seats nobody would take, not looked at again until the day given (seat, group, day).
    pub retry: Vec<(SeatRef, u8, i32)>,
    /// Nominees a body refused its consent to lately (seat, nominee, day): not named again for a while.
    pub rejected: Vec<(SeatRef, PersonId, i32)>,
    /// Nominees waiting on a body's consent.
    pub confirmations: Vec<select::Confirmation>,
    /// Bills in progress: where they stand beyond `Bill::step`.
    pub bills: Vec<procedure::BillMeta>,
    /// Who each removal bill on record would remove (bill, seat, member). See [`removal_of`].
    pub removals: Vec<(BillId, SeatRef, Option<Actor>)>,
    /// Bodies sent to an early election, and the polling day until which they do not sit.
    pub dissolved: Vec<(BodyId, i32)>,
    /// Bodies sitting today, and the slot each rises.
    pub sittings: Vec<(BodyId, u32)>,
    /// Challenges to statutes waiting to be heard, and courts sitting today.
    pub challenges: Vec<review::Challenge>,
    pub hearings: Vec<review::Hearing>,
    // constitution:
    /// Hereditary offices held by a regent (`OfficeDef::regent`) for a child heir: (office, heir).
    pub regencies: Vec<(OfficeId, PersonId)>,
    /// Governments formed by investiture (`Selection::Investiture`), and those being formed.
    pub coalitions: Vec<coalition::Coalition>,
    pub formations: Vec<coalition::Formation>,
    /// Stand-ins for the deciding functions of `politics` (tests, and any caller that wants to steer people's
    /// minds). Not saved.
    #[serde(skip)]
    pub minds: Minds,
}

/// Stand-ins for the deciding functions of `politics`: where one is set it is asked instead. Institutions never
/// decide a person's view themselves; they ask `politics` (or this).
#[derive(Clone, Copy, Default)]
pub struct Minds {
    pub will_stand: Option<fn(&mut World, PersonId, SeatRef) -> bool>,
    pub rate_candidate: Option<fn(&mut World, PersonId, PersonId, bool) -> f32>,
    pub rate_list: Option<fn(&mut World, PersonId, PartyId) -> f32>,
    pub bill_lean: Option<fn(&mut World, PersonId, BillId) -> f32>,
    /// Would `follower` take up arms behind `commander`?
    pub follows: Option<fn(&World, PersonId, PersonId) -> bool>,
    /// What a seat is worth to a person (for bidding on it, or seizing it).
    pub office_worth: Option<fn(&World, PersonId, SeatRef) -> f32>,
    /// Would this person go out to protest now (`politics::wants_to_protest`)?
    pub protests: Option<fn(&mut World, PersonId) -> bool>,
}
impl std::fmt::Debug for Minds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Minds").field("will_stand", &self.will_stand.is_some()).field("rate_candidate", &self.rate_candidate.is_some()).field("rate_list", &self.rate_list.is_some()).field("bill_lean", &self.bill_lean.is_some()).field("follows", &self.follows.is_some()).field("office_worth", &self.office_worth.is_some()).field("protests", &self.protests.is_some()).finish()
    }
}

/// Would `p` stand for this seat? The player decides for the person they live as (`Overrides::stand`, by the
/// seat's name); everyone else, `politics::will_stand`.
pub(crate) fn stands(w: &mut World, p: PersonId, seat: SeatRef) -> bool {
    if w.polity.player.possessing == Some(p) {
        let name = match seat { SeatRef::Office(o) => w.polity.office(o).def.name.clone(), SeatRef::Body(b) => w.polity.body(b).def.name.clone() };
        return w.polity.player.overrides.stand.iter().any(|(n, v)| *v && n.eq_ignore_ascii_case(&name));
    }
    match w.gov.minds.will_stand { Some(f) => f(w, p, seat), None => politics::will_stand(w, p, seat) }
}
pub(crate) fn rates(w: &mut World, voter: PersonId, cand: PersonId, sitting: bool) -> f32 {
    match w.gov.minds.rate_candidate { Some(f) => f(w, voter, cand, sitting), None => politics::rate_candidate(w, voter, cand, sitting) }
}
pub(crate) fn rates_list(w: &mut World, voter: PersonId, party: PartyId) -> f32 {
    match w.gov.minds.rate_list { Some(f) => f(w, voter, party), None => politics::rate_list(w, voter, party) }
}
pub(crate) fn leans(w: &mut World, p: PersonId, bill: BillId) -> f32 {
    match w.gov.minds.bill_lean { Some(f) => f(w, p, bill), None => politics::bill_lean(w, p, bill) }
}
/// Would `follower` take up arms behind `commander`? `politics::follows`.
pub(crate) fn follows(w: &World, follower: PersonId, commander: PersonId) -> bool {
    match w.gov.minds.follows { Some(f) => f(w, follower, commander), None => politics::follows(w, follower, commander) }
}
/// What a seat is worth to a person: `politics::office_worth`.
pub(crate) fn worth(w: &World, p: PersonId, seat: SeatRef) -> f32 {
    match w.gov.minds.office_worth { Some(f) => f(w, p, seat), None => politics::office_worth(w, p, seat) }
}
/// A name for the chronicle.
pub(crate) fn actor_name(w: &World, a: Actor) -> String {
    match a { Actor::Player => "the player".to_string(), Actor::Person(p) => w.get_person(p).map(|x| x.full_name()).unwrap_or_else(|| "someone".to_string()) }
}
pub(crate) fn actor_persons(a: Actor) -> Vec<PersonId> { match a { Actor::Person(p) => vec![p], Actor::Player => Vec::new() } }

/// Per-person civic state (party, candidacies, protest and revolt intentions). Extend freely.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Civic {
    /// The party they belong to, if any. Mirrors `Party::members`.
    pub party: Option<PartyId>,
    /// Standing at the gathering place in protest right now. (`life` sets it when `Activity::Protest` begins there
    /// and clears it whenever they begin anything else; nobody else writes it.)
    pub protesting: bool,
    /// In open revolt. (This module sets and clears it.)
    pub rebelling: bool,
    /// Seen out in protest at some point today. (`life` sets it with `protesting`; this module clears it in its
    /// morning routine, after `stats` has counted the day before.)
    pub out_today: bool,
    /// Consecutive days on which they were out.
    pub days_out: u32,
    /// The statute they are out against, if it is one in particular.
    pub cause: Option<StatuteId>,
    /// Days in the square that have come to nothing yet (fading while they stay home; cleared when a change they
    /// stood out for comes about): what wears down their heart for it (`decide::protest_weighing`).
    pub vain: f32,
    /// What they have lately done toward changing the law, or keeping it (newest last, at most `MAX_ACTS`): read
    /// by `life` when a change is made, to judge whether what they did counted for anything (`CivicAct`).
    pub acts: Vec<CivicAct>,
}

/// The most civic acts a person keeps in mind.
pub const MAX_ACTS: usize = 16;
/// Days a part taken is remembered: toward a change that has not (yet) come about, or in an election (whose seat's
/// lawmaking counts for the voter while the term lasts, and no longer than this).
pub const ACT_DAYS: i32 = 3 * DAYS_PER_YEAR as i32;

/// How someone took part in the making of law.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActKind {
    /// Cast a ballot on a bill in a vote of the people.
    #[default]
    Ballot,
    /// Voted on a bill as a member of a body, or gave or refused assent to it as an office holder.
    Member,
    /// Signed the petition that put a bill forward.
    Signed,
    /// Drafted and introduced it (or decreed it).
    Drafted,
    /// Stood in the square against a statute.
    Protested,
    /// Rose against the government over a statute.
    Rose,
    /// Voted in the election that filled a seat (`CivicAct::seat`); counts toward what that seat's holders make law.
    Elected,
}

/// One thing a person did toward a change in the law: the change (enacting `sid`, or repealing it), whether they
/// were for it, and when. An election names the seat instead (`sid` unused).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CivicAct {
    pub kind: ActKind,
    pub sid: StatuteId,
    pub repeal: bool,
    pub for_it: bool,
    pub seat: Option<SeatRef>,
    pub day: i32,
}

/// Remember that `p` took part in a change of the law (or an election). The same part in the same change is
/// remembered once, as last taken; the oldest is forgotten past `MAX_ACTS`. Nothing is remembered inside a forecast.
pub fn note_act(w: &mut World, p: PersonId, kind: ActKind, sid: StatuteId, repeal: bool, for_it: bool, seat: Option<SeatRef>) {
    if w.is_fork() { return; }
    let day = w.day();
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    let acts = &mut per.civic.acts;
    // The same part in the same change once; whatever came to nothing is forgotten in time.
    acts.retain(|a| !(a.kind == kind && if kind == ActKind::Elected { a.seat == seat } else { a.sid == sid && a.repeal == repeal }) && day - a.day <= ACT_DAYS);
    if acts.len() >= MAX_ACTS { acts.remove(0); }
    acts.push(CivicAct { kind, sid, repeal, for_it, seat, day });
}

/// The change to the law a bill would make: the statute enacted or repealed, and which (None for a removal).
pub fn change_of(b: &Bill) -> Option<(StatuteId, bool)> {
    match b.kind { BillKind::Enact => Some((b.statute.id, false)), BillKind::Repeal => b.target.map(|t| (t, true)), BillKind::Remove => None }
}

// ------------------------------------------------------------ constitution
// (called by `law::enact`, `worldgen`, and uprisings)

/// Add a jurisdiction under `parent` (or return the live one already bearing the name). The first made without a
/// parent is the town. A new district has no procedure of its own (it is governed from above until a statute
/// gives it one), no treasury and no land: `law::redistrict` or `worldgen` assigns parcels and a street place. REAL.
pub fn create_jurisdiction(w: &mut World, name: &str, parent: Option<JurId>) -> JurId {
    if let Some(j) = w.polity.jurisdictions.iter().find(|j| !j.dissolved && j.name.eq_ignore_ascii_case(name.trim())) { return j.id; }
    w.polity.add_jurisdiction(name.trim(), parent)
}

/// Create or replace (by name) an office in `jur`. `def.holder` says who holds it first: "player", a person's id
/// as a number, "keep" (whoever holds it now stays), or "" (vacant until the selection rule fills it: this
/// module's morning). REAL (the record and the first holder; the selection rule is not yet run).
pub fn apply_office(w: &mut World, jur: JurId, def: &OfficeDef, source: Option<StatuteId>) -> OfficeId {
    let day = w.day();
    let existing = w.polity.offices.iter().position(|o| !o.abolished && o.jur == jur && o.def.name.eq_ignore_ascii_case(def.name.trim()));
    let id = match existing {
        Some(i) => { w.polity.offices[i].def = def.clone(); OfficeId(i as u32) }
        None => {
            let id = OfficeId(w.polity.offices.len() as u32);
            w.polity.offices.push(Office { id, jur, def: def.clone(), holder: None, since_day: day, term_ends: None, abolished: false, created_by: source, served: Vec::new() });
            id
        }
    };
    let who = match def.holder.trim() {
        "keep" => return id,
        "" => if existing.is_some() { return id } else { None },
        "player" => Some(Actor::Player),
        n => n.parse::<u32>().ok().filter(|i| (*i as usize) < w.persons.len()).map(|i| Actor::Person(PersonId(i))),
    };
    seat(w, id, who, "named");
    id
}

/// Create or replace (by name) a body in `jur`. Its seats stand empty until its selection rules fill them
/// (this module's morning: elections are called group by group); replacing a body's definition keeps the
/// members whose seats still exist. REAL (the record only).
pub fn apply_body(w: &mut World, jur: JurId, def: &BodyDef, source: Option<StatuteId>) -> BodyId {
    if let Some(i) = w.polity.bodies.iter().position(|b| !b.abolished && b.jur == jur && b.def.name.eq_ignore_ascii_case(def.name.trim())) {
        let id = BodyId(i as u32);
        w.polity.bodies[i].def = def.clone();
        // Members of groups that no longer exist, or beyond a group's new size, lose their seats (the latest seated first).
        let groups = def.seat_groups();
        let mut gone: Vec<Actor> = Vec::new();
        for (g, group) in groups.iter().enumerate() {
            let mut mine: Vec<Seat> = w.polity.bodies[i].seats.iter().filter(|s| s.group as usize == g).copied().collect();
            mine.sort_by_key(|s| std::cmp::Reverse(s.since_day));
            let over = mine.len().saturating_sub(group.seats as usize);
            gone.extend(mine.iter().take(over).map(|s| s.member));
        }
        gone.extend(w.polity.bodies[i].seats.iter().filter(|s| s.group as usize >= groups.len()).map(|s| s.member));
        for m in gone { select::remove_seat(w, id, m, "the seat was done away with"); }
        select::reapportion(w, id);
        w.gov.elections.retain(|e| !(e.seat == SeatRef::Body(id) && e.phase == select::Phase::Nominations));
        return id;
    }
    let id = BodyId(w.polity.bodies.len() as u32);
    w.polity.bodies.push(Body { id, jur, def: def.clone(), seats: Vec::new(), term_ends: None, abolished: false, created_by: source, apportion: Vec::new(), apportioned_day: w.day(), served: Vec::new() });
    select::reapportion(w, id);
    id
}

/// Set how laws are made in `jur`: the ordinary procedure, or (if `def.constitutional`) the amending one. REAL.
pub fn apply_procedure(w: &mut World, jur: JurId, def: &ProcedureDef) {
    let Some(j) = w.polity.jurisdictions.get_mut(jur.ix()) else { return };
    if !def.matters.is_empty() {
        // A procedure for particular matters: it replaces the one for the same matters, or (with no proposers and
        // no steps) takes it away.
        let same = |p: &ProcedureDef| p.constitutional == def.constitutional && p.matters == def.matters;
        let empty = def.proposers.is_empty() && def.steps.is_empty();
        match j.by_matter.iter().position(same) {
            Some(i) if empty => { j.by_matter.remove(i); }
            Some(i) => j.by_matter[i] = def.clone(),
            None if empty => {}
            None => j.by_matter.push(def.clone()),
        }
    } else if def.constitutional { j.amend = def.clone(); } else { j.procedure = def.clone(); }
    // Bills on their way under the old procedure begin again under the new.
    procedure::restart_bills(w, jur, def.constitutional);
}

/// Abolish an office, body or party by name (searching `jur` and its ancestors). Holders lose their seats. True
/// if one was found. (Units and agencies by that name are `enforce::disband` / `public::dissolve_agency`: `law`
/// calls all three for an `Abolish` clause.) REAL.
pub fn abolish(w: &mut World, jur: JurId, name: &str) -> bool {
    if let Some(o) = w.polity.office_by_name(jur, name) { end_office(w, o); return true; }
    if let Some(b) = w.polity.body_by_name(jur, name) { end_body(w, b); return true; }
    if let Some(p) = w.polity.party_by_name(name) { dissolve_party(w, p); return true; }
    false
}

fn end_office(w: &mut World, o: OfficeId) {
    if w.polity.office(o).holder.is_some() { seat(w, o, None, "the office was abolished"); }
    w.polity.office_mut(o).abolished = true;
    select::cancel_elections(w, SeatRef::Office(o));
    procedure::drop_removals(w, SeatRef::Office(o));
}
fn end_body(w: &mut World, b: BodyId) {
    let members: Vec<Actor> = w.polity.body(b).members().collect();
    for m in members { select::remove_seat(w, b, m, ""); }
    let name = w.polity.body(b).def.name.clone();
    let body = w.polity.body_mut(b);
    body.abolished = true;
    body.seats.clear();
    body.term_ends = None;
    select::cancel_elections(w, SeatRef::Body(b));
    procedure::drop_removals(w, SeatRef::Body(b));
    w.gov.dissolved.retain(|(x, _)| *x != b);
    w.gov.sittings.retain(|(x, _)| *x != b);
    w.chronicle("politics", format!("The {name} is no more."));
}

/// Put someone in an office (or vacate it with None). `how` is for the chronicle: "elected", "appointed",
/// "named"... Counts the term toward `term_limit`, sets when it ends, remembers who held it before, and tells the
/// player if it was them who lost it. Does not ask whether they are eligible: selection does. REAL.
pub fn seat(w: &mut World, office: OfficeId, holder: Option<Actor>, how: &str) {
    let day = w.day();
    let Some(o) = w.polity.offices.get_mut(office.ix()) else { return };
    if o.abolished { return; }
    let before = o.holder;
    if let Some(prev) = before { if Some(prev) != holder { w.gov.last_holders.retain(|(x, _)| *x != office); w.gov.last_holders.push((office, prev)); } }
    o.holder = holder;
    o.since_day = day;
    o.term_ends = if o.def.term_days > 0 && holder.is_some() { Some(day + o.def.term_days as i32) } else { None };
    if let Some(a) = holder { match o.served.iter_mut().find(|(x, _)| *x == a) { Some(e) => e.1 += 1, None => o.served.push((a, 1)) } }
    let name = o.def.name.clone();
    if before == Some(Actor::Player) && holder != Some(Actor::Player) { w.polity.player.deposed += 1; }
    if before != holder {
        let who = match holder { None => "nobody".to_string(), Some(Actor::Player) => "the player".to_string(), Some(Actor::Person(p)) => w.get_person(p).map(|x| x.full_name()).unwrap_or_default() };
        let persons = match holder { Some(Actor::Person(p)) => vec![p], _ => Vec::new() };
        w.chronicle_about("politics", format!("The office of {name} is now held by {who} ({how})."), persons, None);
    }
}

/// District lines under `under` have been redrawn (called by `law::redistrict`). Bodies with seats returned by
/// those districts keep their sitting members until their next election, which is held on the new lines;
/// apportionments are reckoned again. The offices and bodies of districts that are no more go with them. REAL.
pub fn districts_redrawn(w: &mut World, under: JurId) {
    let gone = |w: &World, j: JurId| w.polity.jurisdictions.get(j.ix()).is_none_or(|x| x.dissolved);
    let offices: Vec<OfficeId> = w.polity.offices.iter().filter(|o| !o.abolished && gone(w, o.jur)).map(|o| o.id).collect();
    for o in offices { end_office(w, o); }
    let bodies: Vec<BodyId> = w.polity.bodies.iter().filter(|b| !b.abolished && gone(w, b.jur)).map(|b| b.id).collect();
    for b in bodies { end_body(w, b); }
    // Bodies returned by districts under the lines redrawn: seats are shared out again, and elections called but not
    // yet polled are called again on the new lines (next morning).
    let by_district = |b: &Body| b.def.seat_groups().iter().any(|g| !matches!(g.constituency, Constituency::AtLarge));
    let live: Vec<BodyId> = w.polity.bodies.iter().filter(|b| !b.abolished && by_district(b) && (w.polity.within(b.jur, under) || w.polity.within(under, b.jur))).map(|b| b.id).collect();
    for b in &live { select::reapportion(w, *b); }
    // An office chosen by a college of districts counts its districts afresh when next it is called.
    let drop: Vec<u32> = w.gov.elections.iter().filter(|e| match e.seat {
        SeatRef::Body(b) => live.contains(&b) && (e.phase == select::Phase::Nominations || e.district.is_some_and(|d| gone(w, d))),
        SeatRef::Office(_) => e.college.is_some() && e.phase == select::Phase::Nominations && e.areas.iter().any(|d| gone(w, *d)),
    }).map(|e| e.id).collect();
    w.gov.elections.retain(|e| !drop.contains(&e.id));
}

// ------------------------------------------------------------ parties

/// Found a party led by `founder` (who leaves any other). The founder's `law::attempt(FoundParty)` is the
/// caller's. REAL.
pub fn found_party(w: &mut World, founder: PersonId, name: &str) -> PartyId {
    let id = PartyId(w.polity.parties.len() as u32);
    w.polity.parties.push(Party { id, name: name.trim().to_string(), founded_day: w.day(), leader: Some(founder), members: Vec::new(), order: Vec::new(), dissolved: false, charter: None, created_by: None });
    join_party(w, founder, Some(id));
    id
}
/// Join a party (leaving any other), or with None leave. Keeps `Civic::party`, `Party::members` and the list in
/// step; a joiner goes to the foot of the list. The joiner's `law::attempt(JoinParty)` is the caller's. REAL.
pub fn join_party(w: &mut World, p: PersonId, party: Option<PartyId>) {
    if p.ix() >= w.persons.len() || (party.is_some() && w.persons[p.ix()].civic.party == party) { return; }
    if let Some(old) = w.persons[p.ix()].civic.party.take() {
        if let Some(x) = w.polity.parties.get_mut(old.ix()) {
            x.members.retain(|m| *m != p);
            x.order.retain(|m| *m != p);
            if x.leader == Some(p) { x.leader = x.order.first().or(x.members.first()).copied(); }
            // A party its last member has left is no more (unless the law made it: it stands while its statute does).
            if x.members.is_empty() && !x.dissolved && x.created_by.is_none() { x.dissolved = true; x.leader = None; }
        }
    }
    let Some(id) = party else { return };
    let Some(x) = w.polity.parties.get_mut(id.ix()) else { return };
    if x.dissolved { return; }
    x.members.push(p);
    x.order.push(p);
    w.persons[p.ix()].civic.party = Some(id);
}
/// Dissolve a party: every member leaves it. REAL.
pub fn dissolve_party(w: &mut World, id: PartyId) {
    let members = w.polity.parties.get(id.ix()).map(|p| p.members.clone()).unwrap_or_default();
    for m in members { join_party(w, m, None); }
    if let Some(p) = w.polity.parties.get_mut(id.ix()) { p.dissolved = true; p.leader = None; }
}

// ------------------------------------------------------------ lawmaking

/// May this actor introduce a bill in `jur`? They hold a decree power there, hold a proposing office, sit in a
/// proposing body, or an initiative is open to them (the signatures are gathered when they try). REAL.
pub fn can_propose(w: &World, a: Actor, jur: JurId, constitutional: bool) -> bool {
    if w.polity.jurisdictions.get(jur.ix()).is_none() { return false; }
    if w.polity.has_power(a, jur, Power::Decree) { return true; }
    // A district with no proposers of its own is legislated for from above: the right to propose reaches down.
    let Some((_, proc)) = procedure::effective_procedure(w, jur, constitutional) else { return false };
    proc.proposers.iter().any(|p| match p {
        Proposer::Office { name } => w.polity.office_by_name(jur, name).is_some_and(|o| w.polity.office(o).holder == Some(a)),
        Proposer::Body { name } => w.polity.body_by_name(jur, name).is_some_and(|b| w.polity.body(b).has_member(a)),
        Proposer::Initiative { franchise, .. } => match a { Actor::Person(p) => crate::scope::person_bool(w, franchise, p, false), Actor::Player => false },
    })
}

/// May this actor introduce a bill of these clauses in `jur`? As `can_propose`, under the procedure that would
/// govern it (`ProcedureDef::matters`): a procedure for money bills, say, may let fewer propose. REAL.
pub fn can_propose_clauses(w: &World, a: Actor, jur: JurId, constitutional: bool, clauses: &[Clause]) -> bool {
    if w.polity.jurisdictions.get(jur.ix()).is_none() { return false; }
    if w.polity.has_power(a, jur, Power::Decree) { return true; }
    let Some((_, proc)) = procedure::procedure_for(w, jur, constitutional, clauses) else { return false };
    proc.proposers.iter().any(|p| match p {
        Proposer::Office { name } => w.polity.office_by_name(jur, name).is_some_and(|o| w.polity.office(o).holder == Some(a)),
        Proposer::Body { name } => w.polity.body_by_name(jur, name).is_some_and(|b| w.polity.body(b).has_member(a)),
        Proposer::Initiative { franchise, .. } => match a { Actor::Person(p) => crate::scope::person_bool(w, franchise, p, false), Actor::Player => false },
    })
}

/// May this actor decree this statute alone? They hold `Power::Decree` over its jurisdiction in an office whose
/// `decree_matters` (if it names any) cover every clause. REAL.
pub fn may_decree(w: &World, a: Actor, s: &Statute) -> bool {
    w.polity.offices.iter().any(|o| {
        !o.abolished && o.holder == Some(a) && o.def.powers.contains(&Power::Decree) && w.polity.within(s.jur, o.jur)
            && (o.def.decree_matters.is_empty() || s.clauses.iter().all(|c| o.def.decree_matters.iter().any(|m| matter_covers(m, c))))
    })
}
/// Does a matter cover a clause? ("any" covers all; `about` narrows a conduct clause to an action, a levy to a
/// base, and price, subsidy and plan clauses to what they name.) REAL.
pub fn matter_covers(m: &Matter, c: &Clause) -> bool {
    if !(m.clause.eq_ignore_ascii_case("any") || m.clause.eq_ignore_ascii_case(c.kind())) { return false; }
    let about = m.about.trim();
    if about.is_empty() { return true; }
    match c {
        Clause::Conduct(x) => x.action.name().eq_ignore_ascii_case(about) || Action::from_name(about) == Some(x.action),
        Clause::Levy(x) => x.base.name().eq_ignore_ascii_case(about) || x.good.eq_ignore_ascii_case(about),
        Clause::Price(x) => x.target.eq_ignore_ascii_case(about),
        Clause::Subsidy(x) => x.target.eq_ignore_ascii_case(about),
        Clause::Plan(x) => x.good.eq_ignore_ascii_case(about),
        _ => false,
    }
}

/// Introduce a bill: to enact `s`, to repeal `target`, or (kind `Remove`) to remove the holder of a seat by the
/// steps its definition gives. With a decree power that reaches it, it becomes law at once; otherwise it starts
/// down the jurisdiction's procedure (the amending one if the statute is constitutional): steps in order, then
/// any veto and its overrides. Gives the statute its id, commissions a forecast for it (`forecast::request`,
/// kept with `forecast::store` when it arrives so that `life::form_opinions` can read it), and has `life`
/// form first opinions. Err explains why it cannot be introduced.
/// REAL.
pub fn introduce(w: &mut World, mut s: Statute, sponsor: Actor, kind: BillKind, target: Option<StatuteId>) -> Result<BillId, String> {
    if w.is_fork() { return Err("no bills are introduced inside a forecast".into()); }
    if kind == BillKind::Remove { return Err("a removal is moved with move_removal, naming the seat".into()); }
    s.jur = w.polity.jur_by_name(&s.jurisdiction).ok_or_else(|| format!("there is no jurisdiction called \"{}\"", s.jurisdiction))?;
    let constitutional = s.is_constitutional();
    // What the bill is about, for the procedure it follows: the statute, or for a repeal the one it would strike.
    let about: Vec<Clause> = match (kind, target.and_then(|t| w.statute(t))) { (BillKind::Repeal, Some(t)) => t.clauses.clone(), _ => s.clauses.clone() };
    if !can_propose_clauses(w, sponsor, s.jur, constitutional, &about) { return Err(format!("you have no right to propose {} in {}", if constitutional { "changes to the constitution" } else { "laws" }, w.polity.jur_name(s.jur))); }
    if kind == BillKind::Repeal && !target.and_then(|t| w.statute(t)).is_some_and(|x| x.is_active()) { return Err("there is no such statute in force".into()); }
    if kind == BillKind::Enact { s.id = law::next_id(w); }
    // What its transfers can be expected to leave unpaid, as the treasury's books show today: read with it by all
    // who weigh it, and carried into force as its record until payments show otherwise.
    if kind == BillKind::Enact { s.stats.unpaid = law::expected_unpaid(w, &s); }
    s.sponsor = Some(sponsor);
    s.proposed_day = w.day();
    let id = BillId(w.polity.next_bill.max(1));
    w.polity.next_bill = id.0 + 1;
    let mut bill = Bill { id, kind, statute: s.clone(), target, sponsor, jur: s.jur, constitutional, step: 0, state: BillState::Queued, introduced_day: w.day(), history: Vec::new(), forecast: None };
    if let (Actor::Person(p), Some((sid, repeal))) = (sponsor, change_of(&bill)) { note_act(w, p, ActKind::Drafted, sid, repeal, true, None); }
    if may_decree(w, sponsor, &s) {
        match kind {
            BillKind::Enact => { law::enact(w, s, "decree"); }
            _ => { if let Some(t) = target { law::repeal(w, t, "decree"); } }
        }
        bill.state = BillState::Passed;
        bill.history.push("Decreed.".to_string());
        w.polity.bills.push(bill);
        return Ok(id);
    }
    if procedure::procedure_for(w, s.jur, constitutional, &about).is_none() { return Err(format!("there is no way to make laws in {}", w.polity.jur_name(s.jur))); }
    bill.history.push("Introduced.".to_string());
    w.polity.bills.push(bill);
    // One whose only right to propose is an initiative must first find enough who would sign it.
    let (by_seat, initiative) = {
        let proc = procedure::procedure_for(w, s.jur, constitutional, &about).map(|(_, p)| p).unwrap_or_default();
        let seat = proc.proposers.iter().any(|p| match p {
            Proposer::Office { name } => w.polity.office_by_name(s.jur, name).is_some_and(|o| w.polity.office(o).holder == Some(sponsor)),
            Proposer::Body { name } => w.polity.body_by_name(s.jur, name).is_some_and(|b| w.polity.body(b).has_member(sponsor)),
            Proposer::Initiative { .. } => false,
        });
        let init = proc.proposers.iter().find_map(|p| match p { Proposer::Initiative { franchise, signatures } => Some((franchise.clone(), *signatures)), _ => None });
        (seat, init)
    };
    if let (false, Some((franchise, share))) = (by_seat, initiative) {
        if let Err(e) = procedure::signatures(w, id, &franchise, share) {
            w.polity.bills.retain(|b| b.id != id);
            return Err(e);
        }
        if let Some(b) = w.polity.bills.iter_mut().find(|b| b.id == id) { b.history.push("Enough signed it to put it forward.".to_string()); }
    }
    procedure::begin(w, id, None);
    recompute_due(w);
    Ok(id)
}

/// The player (or the person they are playing) answers a pending assent / veto decision. STUB: nothing is pending.
pub fn player_assent(w: &mut World, bill: BillId, approve: bool) -> Result<(), String> {
    procedure::player_assent(w, bill, approve)?;
    recompute_due(w);
    Ok(())
}
/// Is `p` entitled to vote in the step this bill is at? REAL.
pub fn may_vote(w: &World, p: PersonId, bill: BillId) -> bool { procedure::may_vote(w, p, bill) }
/// Is there anything open today that `p` may vote on (bills or elections) and has not yet? `life` asks when
/// planning a person's day; if so it walks them to where the poll is held (`poll_place`) with `Activity::Vote`
/// and calls `cast_ballots` on arrival. REAL: cheap when no poll is open today.
pub fn has_ballot(w: &World, p: PersonId) -> bool {
    if !w.gov.polls_today { return false; }
    select::has_ballot(w, p) || procedure::has_ballot(w, p)
}
/// Where ballots are cast in a jurisdiction: a hall of the landmark type that it (or the town) owns; failing
/// one, the town's heart. REAL.
pub fn poll_place(w: &World, jur: JurId) -> PlaceId {
    let kind = w.codex.landmarks.hall;
    w.polity.chain(jur).into_iter().find_map(|j| w.polity.jurisdictions.get(j.ix())?.holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).find(|b| b.standing && b.kind == kind).map(|b| b.place)).unwrap_or(w.map.heart)
}
/// Record the ballots `p` is entitled to cast, in person at the poll (called by `life` when someone arrives to
/// vote): one for each open bill step they may vote in, one for each seat group of each open election whose roll
/// they are on - by their own opinions and forecasts, or the player's overrides if the player is living as them. REAL.
pub fn cast_ballots(w: &mut World, p: PersonId) {
    if !w.gov.polls_today || p.ix() >= w.persons.len() { return; }
    select::cast(w, p);
    procedure::cast(w, p);
}
/// Where and until when a person's seat requires them now (a body sitting, a hearing): `life` sends them with
/// `Activity::Attend`. REAL: cheap when nothing sits today.
pub fn summons(w: &World, p: PersonId) -> Option<(PlaceId, u32)> {
    if w.gov.sittings.is_empty() && w.gov.hearings.is_empty() { return None; }
    procedure::summons(w, p)
}

/// Move to remove whoever holds a seat (for a body, the named member), by the steps its definition gives
/// (`OfficeDef::removal` / `BodyDef::removal`). The mover must be among `removal_by`. Runs as a bill of kind
/// `Remove`; if every step passes, the seat is vacated (`seat(.., None, "removed")`) and its selection runs
/// again. REAL.
pub fn move_removal(w: &mut World, mover: Actor, target: SeatRef, member: Option<Actor>) -> Result<BillId, String> {
    let id = procedure::move_removal(w, mover, target, member)?;
    recompute_due(w);
    Ok(id)
}

/// Who a removal bill would remove: the seat, and who holds it (for a body, the member). Kept while the bill is on
/// record. REAL.
pub fn removal_of(w: &World, bill: BillId) -> Option<(SeatRef, Option<Actor>)> {
    w.gov.removals.iter().find(|(b, _, _)| *b == bill).map(|(_, s, m)| (*s, *m))
}

/// Take a member's seat on a body away now (an overthrow, say), with `how` for the chronicle. The seat is filled
/// again by the body's own rules (a list seat by the next on the list at once; others at the next review). REAL.
pub fn unseat(w: &mut World, body: BodyId, member: Actor, how: &str) {
    if let Some(s) = select::remove_seat(w, body, member, how) { select::refill_seat(w, body, s, match member { Actor::Person(p) => Some(p), _ => None }); }
}

/// Run a vacant office's selection now: an election is called, a lot drawn, an appointment asked for. Nothing if
/// it is held or chosen by no rule (fixed, or by force). REAL.
pub fn fill_vacancy(w: &mut World, office: OfficeId) {
    if w.is_fork() { return; }
    select::fill_office_now(w, office);
}

/// The holder of an office that `may_dissolve` a body sends it to an early election: every seat's term ends on a
/// polling day a few days off, and the body does not sit meanwhile. REAL.
pub fn dissolve(w: &mut World, by: Actor, body: BodyId) -> Result<(), String> { procedure::dissolve(w, by, body) }

// ------------------------------------------------------------ judicial review

/// A person burdened by a statute considers challenging it in a court that may review (the court of the
/// statute's jurisdiction or one above). They do so if `law::offends` finds a ground (a challenge with none is
/// thrown out at once) and it is worth it to them (`decide::would_challenge`: what the statute costs them,
/// against the cost and bother of the suit). Called by `politics` (weekly) for a few of those a statute bears
/// on hardest, never for everyone. True if a challenge was lodged; it is heard by
/// `hear_challenge` at the court's next sitting. A filing fee goes to the court's treasury. REAL.
pub fn bring_challenge(w: &mut World, challenger: PersonId, sid: StatuteId) -> bool { review::bring_challenge(w, challenger, sid) }

/// The reviewing court of `jur` hears a challenge to a statute. For each way it offends (`law::offends`), each
/// judge who sits decides whether to strike (`decide::would_strike`: their own view of the statute, how bound
/// they feel by the constitution, what the power that appoints or may remove them might do; and they may be
/// bought: `enforce::offer_bribe`); a clause is struck if most of them would (`law::strike`). None if `jur` has no
/// court that may review, or if the player is its judge (the challenge then waits on `player_rule`). The challenger and the statute's sponsor may each try to buy judges. REAL.
pub fn hear_challenge(w: &mut World, jur: JurId, sid: StatuteId) -> Option<Ruling> { review::hear_challenge(w, jur, sid) }
// integration:
/// The player rules on a challenge before a court whose judge they are (a court of one judge, the player holding
/// that judge's office; such a court does not rule by itself, and the challenge waits on the player): `strike`
/// strikes every clause that offends (`law::strike`), or else the statute stands. Err if the player is not that
/// court's judge, no challenge to `sid` is before it, the statute is no longer in force, or there is nothing to
/// strike. REAL.
pub fn player_rule(w: &mut World, jur: JurId, sid: StatuteId, strike: bool) -> Result<(), String> { review::player_rule(w, jur, sid, strike) }

// ------------------------------------------------------------ what people make of their government
// Lives in `politics.rs` (its own engineer): alignment, office_worth, grievance, grudges, wants_to_protest, and
// the deciding functions the institutions call. Re-exported here so callers write `gov::alignment` etc.
pub mod politics;
pub use politics::{alignment, grievance, grudges, office_worth, wants_to_protest};
pub use politics::{party_admits, party_judges, party_law, party_lawful, party_registered, platform_author, vetted};
pub(crate) use politics::{charter_party, enforce_party_law, unchartered_party};

// ------------------------------------------------------------ the player

/// Seats waiting on the player to fill. REAL.
pub fn pending_appointments(w: &World) -> &[PendingAppointment] { &w.gov.appointments }
/// The player names someone to a seat that is theirs to fill (subject to any body's consent). REAL.
pub fn player_appoint(w: &mut World, seat: SeatRef, person: PersonId) -> Result<(), String> { select::player_appoint(w, seat, person) }

/// Start or stop living as a townsperson. Err if not allowed (the player holds office, the person is dead...). REAL (as v1).
pub fn possess(w: &mut World, p: Option<PersonId>) -> Result<(), String> {
    let Some(p) = p else {
        w.polity.player.possessing = None;
        w.polity.player.overrides = Overrides::default();
        return Ok(());
    };
    if let Some(o) = w.polity.offices_of(Actor::Player).first() { return Err(format!("you still hold the office of {}", w.polity.office(*o).def.name)); }
    if let Some(b) = w.polity.bodies_of(Actor::Player).first() { return Err(format!("you still sit on the {}", w.polity.body(*b).def.name)); }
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
        if w.persons.get(p.ix()).map(|x| !x.present || !x.alive).unwrap_or(true) {
            w.polity.player.possessing = None;
            w.polity.player.overrides = Overrides::default();
        }
    }
}

/// Salaries of offices and seats, a day's worth, from each jurisdiction's treasury through `law::pay_income`
/// (what cannot be paid is a `law::treasury_shortfall`). Bounded by the number of seats.
fn pay_salaries(w: &mut World) {
    let mut due: Vec<(JurId, PersonId, f32)> = Vec::new();
    for o in w.polity.offices.iter().filter(|o| !o.abolished && o.def.salary > 0.0) { if let Some(Actor::Person(p)) = o.holder { due.push((o.jur, p, o.def.salary)); } }
    for b in w.polity.bodies.iter().filter(|b| !b.abolished && b.def.salary > 0.0) { for s in &b.seats { if let Actor::Person(p) = s.member { due.push((b.jur, p, b.def.salary)); } } }
    for (jur, p, amount) in due {
        let paid = law::pay_income(w, Owner::State(jur), p, amount, IncomeKind::Wage);
        if paid > 0.0 { w.polity.jurisdictions[jur.ix()].spending_today += paid; }
        if paid + 1e-3 < amount { law::treasury_shortfall(w, jur, amount - paid); }
    }
}

// ------------------------------------------------------------ time

/// Morning (not in forks): terms ending and selections due (elections called, lots drawn, appointments asked
/// for, apportionments reckoned); salaries; sessions of bodies; bills advancing; forecasts commissioned
/// yesterday read (`forecast::take`) and new ones commissioned; townspeople drafting; challenges lodged and
/// heard. REAL.
pub fn start_of_day(w: &mut World) {
    if w.is_fork() { return; }
    release_the_departed(w);
    crate::engine::probe("gov: release_the_departed");
    pay_salaries(w);
    crate::engine::probe("gov: pay_salaries");
    select::morning(w);
    crate::engine::probe("gov: select::morning");
    procedure::morning(w);
    crate::engine::probe("gov: procedure::morning");
    review::morning(w);
    crate::engine::probe("gov: review::morning");
    politics::morning(w);
    procedure::prune(w);
    recompute_due(w);
}
/// Every slot (not in forks): polls closing, sittings rising, hearings ending, assents falling due. Costs one
/// comparison when nothing is due.
pub fn on_slot(w: &mut World) {
    if w.slot < w.gov.next_due || w.is_fork() { return; }
    select::close_due(w);
    procedure::close_due(w);
    review::close_due(w);
    recompute_due(w);
}
/// When `on_slot` next has anything to do, and whether any poll is still open today.
fn recompute_due(w: &mut World) {
    let now = w.slot;
    let day = w.day();
    let elections = w.gov.elections.iter().filter(|e| e.phase != select::Phase::Nominations && e.closes > 0).map(|e| e.closes);
    let bills = w.polity.bills.iter().filter_map(|b| match b.state { BillState::Voting { closes, .. } => Some(closes), BillState::Assent { due, .. } => Some(due), _ => None });
    let hearings = w.gov.hearings.iter().map(|h| h.closes);
    let next = elections.chain(bills).chain(hearings).min().unwrap_or(u32::MAX);
    let polls = w.gov.elections.iter().any(|e| e.phase != select::Phase::Nominations && e.poll_day == day && e.by_body.is_none() && e.closes > now)
        || w.gov.bills.iter().any(|m| !m.roll.is_empty() && w.polity.bills.iter().any(|b| b.id == m.bill && matches!(b.state, BillState::Voting { closes, .. } if closes > now)));
    w.gov.next_due = next;
    w.gov.polls_today = polls;
}
/// Night (not in forks): protest and unrest tallies, uprisings and their outcome. STUB.
pub fn end_of_day(w: &mut World) {
    if w.is_fork() { return; }
    release_the_departed(w);
    politics::night(w);
}
/// Inside a forecast there is no politics - no bills, no elections, no risings - but the parts of government
/// that are only people being paid and people standing in protest go on, so that a forecast shows what an empty
/// treasury or a hated rule does to them. `forecast` calls these as it runs a fork ahead: after the first slot of
/// each day, after every slot, and after the last slot of each day (when `Unrest::share_yesterday` must be set).
pub fn fork_morning(w: &mut World) { pay_salaries(w); }
pub fn fork_slot(_w: &mut World) {}
pub fn fork_night(w: &mut World) { politics::fork_night(w); }

/// Keep the forecast module's summary on the bill it was commissioned for (a convenience for this module's
/// morning and for the API). REAL.
pub fn attach_forecast(w: &mut World, bill: BillId, f: &forecast::Forecast) {
    if let Some(b) = w.polity.bills.iter_mut().find(|b| b.id == bill) { b.forecast = Some(f.summary.clone()); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn the_sovereign_decrees_and_others_may_not() {
        let (mut w, t) = tiny_world();
        assert!(can_propose(&w, Actor::Player, TOWN, false) && can_propose(&w, Actor::Player, SOUTH, true));
        assert!(!can_propose(&w, Actor::Person(t.tenant), TOWN, false));
        let s = ban(Action::Protest, "is_night", 3.0);
        let bill = introduce(&mut w, s.clone(), Actor::Player, BillKind::Enact, None).unwrap();
        assert_eq!(w.polity.bills.iter().find(|b| b.id == bill).unwrap().state, BillState::Passed);
        let sid = w.statutes.last().unwrap().id;
        assert!(w.statute(sid).unwrap().is_active() && w.statute(sid).unwrap().passed_by == "decree");
        assert!(introduce(&mut w, s.clone(), Actor::Person(t.tenant), BillKind::Enact, None).is_err());
        introduce(&mut w, s, Actor::Player, BillKind::Repeal, Some(sid)).unwrap();
        assert!(!w.statute(sid).unwrap().is_active());
        // A decree confined to some matters reaches only those.
        w.polity.offices[t.sovereign.ix()].def.decree_matters = vec![Matter { clause: "conduct".into(), about: "protest".into() }];
        assert!(may_decree(&w, Actor::Player, &ban(Action::Protest, "true", 1.0)));
        assert!(!may_decree(&w, Actor::Player, &ban(Action::Buy, "true", 1.0)));
    }

    #[test]
    fn offices_bodies_and_parties_keep_their_books() {
        let (mut w, t) = tiny_world();
        let def: OfficeDef = serde_json::from_value(serde_json::json!({"name": "Reeve", "term_days": 28, "term_limit": 2, "salary": 3.0, "holder": t.owner.0.to_string()})).unwrap();
        let o = apply_office(&mut w, NORTH, &def, None);
        assert_eq!(w.polity.office(o).holder, Some(Actor::Person(t.owner)));
        assert_eq!(w.polity.office(o).term_ends, Some(w.day() + 28));
        assert_eq!(w.polity.office(o).terms_of(Actor::Person(t.owner)), 1);
        assert_eq!(apply_office(&mut w, NORTH, &OfficeDef { holder: "keep".into(), ..def.clone() }, None), o);
        assert_eq!(w.polity.office(o).terms_of(Actor::Person(t.owner)), 1);
        let before = w.coin();
        w.mint(Owner::State(NORTH), 10.0, Door::Mint);
        start_of_day(&mut w);
        assert_eq!(w.person(t.owner).income.wage, 3.0);
        assert!((w.coin() - before - 10.0).abs() < 1e-3);
        let body: BodyDef = serde_json::from_str(r#"{"name": "Moot", "seats": 3}"#).unwrap();
        let b = apply_body(&mut w, TOWN, &body, None);
        assert!(w.polity.body(b).seats.is_empty());
        let party = found_party(&mut w, t.owner, "The Ninefold");
        join_party(&mut w, t.tenant, Some(party));
        assert_eq!(w.polity.parties[party.ix()].order, vec![t.owner, t.tenant]);
        join_party(&mut w, t.owner, None);
        assert_eq!(w.polity.parties[party.ix()].leader, Some(t.tenant));
        assert!(abolish(&mut w, TOWN, "the ninefold") && w.person(t.tenant).civic.party.is_none());
        assert!(abolish(&mut w, NORTH, "Reeve") && abolish(&mut w, TOWN, "Moot") && !abolish(&mut w, TOWN, "Moot"));
        // Unseating the player counts.
        seat(&mut w, t.sovereign, Some(Actor::Person(t.owner)), "risen");
        assert_eq!(w.polity.player.deposed, 1);
        assert!(possess(&mut w, Some(t.child)).is_err() && possess(&mut w, Some(t.tenant)).is_ok());
    }
}
