//! The standing institutions of government: jurisdictions, offices, bodies,
//! parties, lawmaking procedures, enforcement units, agencies and bills in
//! progress.
//!
//! Nothing here is special to the player. The player begins as the holder of
//! one office and is subject to the same rules as anyone else who holds one:
//! they can be outvoted, replaced when a term ends, or overthrown.
//!
//! This file is data and look-ups only. `gov` seats and unseats, runs
//! elections and bills; `enforce` runs squads; `public` runs agencies; `law`
//! creates all of them when statutes are enacted.
use crate::statute::*;
use crate::types::*;
use serde::{Deserialize, Serialize};

id_type!(PartyId);

/// Someone who can hold office and sponsor bills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Actor {
    Player,
    Person(PersonId),
}

/// A territory with its own statute book, treasury and institutions. The town
/// is the root; districts are a tree under it. A statute binds acts done at
/// places within its jurisdiction, and is enforced only by squads of that
/// jurisdiction or an ancestor.
///
/// A parcel lies in exactly one *lowest-level* district (a jurisdiction with
/// no live children). Redistricting (`Clause::Districts`, carried out by
/// `law`) creates districts, dissolves them and reassigns parcels; ids are
/// never reused.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Jurisdiction {
    pub id: JurId,
    pub name: String,
    pub parent: Option<JurId>,
    /// Coin: moved only by `World::transfer` and the treasury doors of `law` built on it.
    pub treasury: f32,
    /// How ordinary statutes are made here. A district with no proposers has no
    /// legislature of its own and is governed entirely from above.
    pub procedure: ProcedureDef,
    /// How offices, bodies and procedures themselves are changed.
    pub amend: ProcedureDef,
    pub court: CourtDef,
    // The day's books (kept by `law`'s treasury doors, cleared nightly by `stats`).
    pub revenue_today: f32,
    pub spending_today: f32,
    /// Coins it owed today and could not pay.
    pub shortfall_today: f32,
    /// The last week's day books, oldest first: revenue, spending, owed and not paid (`stats` adds each day's as
    /// it clears them).
    #[serde(default)]
    pub books: Vec<[f32; 3]>,
    /// Its notes outstanding (`Clause::Borrow`), each a loan in `World::loans` it is the borrower of.
    #[serde(default)]
    pub debts: Vec<PublicDebt>,
    /// What lenders remember of how it has kept its word to them.
    #[serde(default)]
    pub credit: Credit,
    /// Land and buildings it owns. Kept true by `World::set_parcel_owner` / `set_building_owner`.
    #[serde(default)]
    pub holdings: Holdings,
    /// Merged away or redrawn out of being: nothing lies in it and nothing new may be made in it.
    #[serde(default)]
    pub dissolved: bool,
    // constitution:
    /// Procedures for particular matters (`ProcedureDef::matters`), in the order enacted: a bill any of whose
    /// clauses one covers follows it instead of `procedure` (or `amend`).
    #[serde(default)]
    pub by_matter: Vec<ProcedureDef>,
}
impl Jurisdiction {
    pub fn new(id: JurId, name: &str, parent: Option<JurId>) -> Jurisdiction {
        Jurisdiction { id, name: name.to_string(), parent, treasury: 0.0, procedure: ProcedureDef::default(), amend: ProcedureDef { constitutional: true, ..Default::default() }, court: CourtDef::default(), revenue_today: 0.0, spending_today: 0.0, shortfall_today: 0.0, books: Vec::new(), debts: Vec::new(), credit: Credit::default(), holdings: Holdings::default(), dissolved: false, by_matter: Vec::new() }
    }
}

/// A note a treasury owes: the loan, and the statute and clause it was raised under (whose terms govern it).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublicDebt {
    pub loan: LoanId,
    pub statute: StatuteId,
    pub clause: u32,
    /// What fell due on it and was not paid, carried in arrears: it falls due again once, with the next payment.
    #[serde(default)]
    pub overdue: f32,
}

/// A treasury's standing with lenders, and the day's borrowing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Credit {
    /// What it lately failed to pay its lenders, as a share of what fell due (written off counts in full,
    /// arrears half, rescheduling a quarter), fading by a tenth a week: what lenders see of its record.
    pub reneged: f32,
    /// Coins borrowed today.
    pub borrowed_today: f32,
    /// Coins paid to lenders today (interest and principal).
    pub serviced_today: f32,
    /// Day of the last chronicle line about failing its lenders.
    pub noted: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Office {
    pub id: OfficeId,
    pub jur: JurId,
    pub def: OfficeDef,
    pub holder: Option<Actor>,
    pub since_day: i32,
    /// Day on which the holder's term ends and the selection rule runs again.
    pub term_ends: Option<i32>,
    pub abolished: bool,
    pub created_by: Option<StatuteId>,
    /// Terms each person has served or is serving in it (for `OfficeDef::term_limit`).
    #[serde(default)]
    pub served: Vec<(Actor, u32)>,
}
impl Office {
    pub fn terms_of(&self, a: Actor) -> u32 { self.served.iter().find(|(x, _)| *x == a).map(|(_, n)| *n).unwrap_or(0) }
}

/// One seat of a body and who sits in it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seat {
    pub member: Actor,
    /// Which of the body's seat groups it belongs to (index into `BodyDef::seat_groups()`).
    pub group: u8,
    /// The district that returned it, for seats returned by district.
    pub district: Option<JurId>,
    /// Its class, for a group elected in rotation (0 otherwise).
    pub class: u8,
    /// The party whose candidate or list won it (None for one who stood alone).
    pub party: Option<PartyId>,
    pub since_day: i32,
    /// The day this seat next falls to be filled (None = for life, or until removed).
    pub term_ends: Option<i32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Body {
    pub id: BodyId,
    pub jur: JurId,
    pub def: BodyDef,
    /// The seats that are filled. A vacancy is a seat that is not here.
    pub seats: Vec<Seat>,
    /// The day the next election to it falls due: a general one, or the next class's (None = none due).
    pub term_ends: Option<i32>,
    pub abolished: bool,
    pub created_by: Option<StatuteId>,
    /// How many seats of each group each district returns, as last reckoned: (group, district, seats). Kept by
    /// `gov` for groups returned by district or apportioned; what `seats_in("Body")` reads in district scope.
    #[serde(default)]
    pub apportion: Vec<(u8, JurId, u32)>,
    /// The day seats were last apportioned.
    #[serde(default)]
    pub apportioned_day: i32,
    /// Terms each person has served or is serving in it (for `BodyDef::term_limit`).
    #[serde(default)]
    pub served: Vec<(Actor, u32)>,
}
impl Body {
    pub fn members(&self) -> impl Iterator<Item = Actor> + '_ { self.seats.iter().map(|s| s.member) }
    pub fn has_member(&self, a: Actor) -> bool { self.seats.iter().any(|s| s.member == a) }
    pub fn seat_of(&self, a: Actor) -> Option<&Seat> { self.seats.iter().find(|s| s.member == a) }
    /// Seats this district returns to the body, over all its groups (as last apportioned).
    pub fn seats_in(&self, district: JurId) -> u32 { self.apportion.iter().filter(|(_, d, _)| *d == district).map(|(_, _, n)| *n).sum() }
    /// The share of the filled seats held for a party (0 if none are filled).
    pub fn share_of(&self, party: PartyId) -> f32 { if self.seats.is_empty() { 0.0 } else { self.seats.iter().filter(|s| s.party == Some(party)).count() as f32 / self.seats.len() as f32 } }
    pub fn terms_of(&self, a: Actor) -> u32 { self.served.iter().find(|(x, _)| *x == a).map(|(_, n)| *n).unwrap_or(0) }
}

/// A standing association that puts up candidates. It has no creed written
/// down anywhere: what a party stands for is whatever serves the people who
/// are in it (design principle 1). (Owner: `gov`.)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Party {
    pub id: PartyId,
    pub name: String,
    pub founded_day: i32,
    pub leader: Option<PersonId>,
    /// Mirrors `Civic::party` on each member.
    pub members: Vec<PersonId>,
    /// Its list, in the order they take seats.
    pub order: Vec<PersonId>,
    pub dissolved: bool,
    // law:
    /// The charter the law gives it (`Clause::Party`): whom it admits, the office that leads it, its organ.
    #[serde(default)]
    pub charter: Option<PartyDef>,
    /// The statute that made it, if the law did (it stands, members or none, while that statute does).
    #[serde(default)]
    pub created_by: Option<StatuteId>,
}

/// An enforcement unit: a watch. (v1 called this `Unit`; a `Unit` is now a
/// unit of a building.) Its people are the staff of the agency firm `firm`,
/// engaged and paid like anyone; what is particular to a watch - postings,
/// shifts, bounties, quotas - is `def`, and is `enforce`'s business.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Squad {
    pub id: SquadId,
    pub jur: JurId,
    pub def: UnitDef,
    pub firm: FirmId,
    pub disbanded: bool,
    pub created_by: Option<StatuteId>,
}

/// A body of the state with a mandate, and the firm that is its hands. One
/// record per agency, whatever clause made it (`Agency`, `Unit`, `Clerks`,
/// `PublicWorks`, `Research`): `law::enact` turns them all into an
/// `AgencyDef` and calls `public::found_agency`. (Owner: `public`.)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Agency {
    pub firm: FirmId,
    pub jur: JurId,
    pub def: AgencyDef,
    pub dissolved: bool,
    pub created_by: Option<StatuteId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Instrument {
    pub jur: JurId,
    pub def: InstrumentDef,
    pub created_by: Option<StatuteId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BillState {
    /// Waiting for the current step to open.
    Queued,
    /// A body, the people or the districts are voting; polls close at `closes` (absolute slot).
    Voting { closes: u32, yes: f32, no: f32, voted: Vec<PersonId> },
    /// Waiting on an office holder's assent or veto.
    Assent { office: OfficeId, due: u32 },
    Passed,
    Failed { reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillKind {
    Enact,
    Repeal,
    /// A motion to remove the holder of an office, or a member of a body, by the steps its definition gives (`target_seat`).
    Remove,
}

/// What a forecast says a change would do, in brief.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ForecastSummary {
    pub horizon_days: u32,
    /// Mean change in wellbeing across adults.
    pub mean_delta: f32,
    pub share_better: f32,
    pub share_worse: f32,
    /// Plain-language observations ("the price of ashmel +12%", "treasury -40 a day").
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bill {
    pub id: BillId,
    pub kind: BillKind,
    /// The draft to enact, or (for a repeal) a copy of the statute to strike.
    pub statute: Statute,
    pub target: Option<StatuteId>,
    pub sponsor: Actor,
    pub jur: JurId,
    /// True if it must follow the amending procedure.
    pub constitutional: bool,
    /// Index of the current step in the procedure.
    pub step: usize,
    pub state: BillState,
    pub introduced_day: i32,
    /// What happened to it so far, in plain words.
    pub history: Vec<String>,
    pub forecast: Option<ForecastSummary>,
}

/// Choices the player makes for the townsperson they are playing as. `None`
/// leaves the person to decide for themselves.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Overrides {
    /// How to vote on each open bill.
    pub votes: Vec<(BillId, bool)>,
    /// Whether to stand in the next election for an office (by name).
    pub stand: Vec<(String, bool)>,
    pub protest: Option<bool>,
    pub rebel: Option<bool>,
    pub emigrate: Option<bool>,
    // integration:
    /// How to mark the ballot in an election for a seat (by the office's or body's name): the candidates in order
    /// of preference, counted as the method counts any ballot (under approval, those listed are approved; a list
    /// vote goes to the list of the first listed who stands on one). Candidates not standing are passed over; a seat not named here, or
    /// none of whose named stand, is voted as the person would.
    #[serde(default)]
    pub ballots: Vec<(String, Vec<PersonId>)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlayerState {
    /// The townsperson the player is living as, if any. While this is set the
    /// player has that person's rights and no others.
    pub possessing: Option<PersonId>,
    pub overrides: Overrides,
    /// Times the player has been removed from office.
    pub deposed: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Polity {
    pub jurisdictions: Vec<Jurisdiction>,
    /// The root jurisdiction (the town).
    pub town: JurId,
    pub offices: Vec<Office>,
    pub bodies: Vec<Body>,
    #[serde(default)]
    pub parties: Vec<Party>,
    pub squads: Vec<Squad>,
    #[serde(default)]
    pub agencies: Vec<Agency>,
    pub instruments: Vec<Instrument>,
    pub bills: Vec<Bill>,
    pub player: PlayerState,
    pub next_bill: u32,
}

impl Polity {
    pub fn jur(&self, id: JurId) -> &Jurisdiction { &self.jurisdictions[id.ix()] }
    pub fn jur_mut(&mut self, id: JurId) -> &mut Jurisdiction { &mut self.jurisdictions[id.ix()] }
    pub fn office(&self, id: OfficeId) -> &Office { &self.offices[id.ix()] }
    pub fn office_mut(&mut self, id: OfficeId) -> &mut Office { &mut self.offices[id.ix()] }
    pub fn body(&self, id: BodyId) -> &Body { &self.bodies[id.ix()] }
    pub fn body_mut(&mut self, id: BodyId) -> &mut Body { &mut self.bodies[id.ix()] }
    pub fn party(&self, id: PartyId) -> Option<&Party> { self.parties.get(id.ix()) }
    pub fn jur_name(&self, id: JurId) -> &str { self.jurisdictions.get(id.ix()).map(|j| j.name.as_str()).unwrap_or("") }

    // ---- the tree of jurisdictions
    /// Add a jurisdiction. The first made without a parent is the town.
    pub fn add_jurisdiction(&mut self, name: &str, parent: Option<JurId>) -> JurId {
        let id = JurId(self.jurisdictions.len() as u32);
        if parent.is_none() && self.jurisdictions.is_empty() { self.town = id; }
        self.jurisdictions.push(Jurisdiction::new(id, name, parent));
        id
    }
    /// Find a live jurisdiction by name; "" means the town.
    pub fn jur_by_name(&self, name: &str) -> Option<JurId> {
        if name.trim().is_empty() { return Some(self.town); }
        self.jurisdictions.iter().find(|j| !j.dissolved && j.name.eq_ignore_ascii_case(name.trim())).map(|j| j.id)
    }
    /// The live jurisdictions directly under `jur`, in id order.
    pub fn children(&self, jur: JurId) -> Vec<JurId> { self.jurisdictions.iter().filter(|j| !j.dissolved && j.parent == Some(jur)).map(|j| j.id).collect() }
    /// Has it no live children? (Parcels lie only in such.)
    pub fn is_leaf(&self, jur: JurId) -> bool { !self.jurisdictions.iter().any(|j| !j.dissolved && j.parent == Some(jur)) }
    /// The lowest-level districts at or under `jur`, in id order. For the town: every district parcels can lie in.
    pub fn leaves_under(&self, jur: JurId) -> Vec<JurId> {
        self.jurisdictions.iter().filter(|j| !j.dissolved && self.is_leaf(j.id) && self.within(j.id, jur)).map(|j| j.id).collect()
    }
    /// The town's lowest-level districts (what v1 called the wards). If the town has no districts at all, the town itself.
    pub fn districts(&self) -> Vec<JurId> { self.leaves_under(self.town) }
    /// `jur` and its ancestors, nearest first.
    pub fn chain(&self, jur: JurId) -> Vec<JurId> {
        let mut out = vec![jur];
        let mut cur = self.jurisdictions.get(jur.ix()).and_then(|j| j.parent);
        // Bounded by the depth of the tree (and by 16, should a save be malformed).
        while let Some(j) = cur {
            if out.len() >= 16 || out.contains(&j) { break; }
            out.push(j);
            cur = self.jurisdictions.get(j.ix()).and_then(|x| x.parent);
        }
        out
    }
    /// Is `inner` the same as, or inside, `outer`?
    pub fn within(&self, inner: JurId, outer: JurId) -> bool { self.chain(inner).contains(&outer) }
    /// How many levels below the town (the town is 0).
    pub fn depth(&self, jur: JurId) -> usize { self.chain(jur).len() - 1 }

    // ---- look-ups by name
    /// A live office by name, searching `jur` first and then its ancestors, then anywhere.
    pub fn office_by_name(&self, jur: JurId, name: &str) -> Option<OfficeId> {
        for j in self.chain(jur) {
            if let Some(o) = self.offices.iter().find(|o| !o.abolished && o.jur == j && o.def.name.eq_ignore_ascii_case(name.trim())) { return Some(o.id); }
        }
        self.offices.iter().find(|o| !o.abolished && o.def.name.eq_ignore_ascii_case(name.trim())).map(|o| o.id)
    }
    pub fn body_by_name(&self, jur: JurId, name: &str) -> Option<BodyId> {
        for j in self.chain(jur) {
            if let Some(b) = self.bodies.iter().find(|b| !b.abolished && b.jur == j && b.def.name.eq_ignore_ascii_case(name.trim())) { return Some(b.id); }
        }
        self.bodies.iter().find(|b| !b.abolished && b.def.name.eq_ignore_ascii_case(name.trim())).map(|b| b.id)
    }
    pub fn party_by_name(&self, name: &str) -> Option<PartyId> { self.parties.iter().find(|p| !p.dissolved && p.name.eq_ignore_ascii_case(name.trim())).map(|p| p.id) }
    pub fn squad_by_name(&self, name: &str) -> Option<SquadId> { self.squads.iter().find(|s| !s.disbanded && s.def.name.eq_ignore_ascii_case(name.trim())).map(|s| s.id) }
    pub fn agency_by_name(&self, name: &str) -> Option<&Agency> { self.agencies.iter().find(|a| !a.dissolved && a.def.name.eq_ignore_ascii_case(name.trim())) }
    /// The agency a firm is the hands of, if it is one.
    pub fn agency_of(&self, firm: FirmId) -> Option<&Agency> { self.agencies.iter().find(|a| !a.dissolved && a.firm == firm) }
    /// The squad a firm is the hands of, if it is a watch.
    pub fn squad_of_firm(&self, firm: FirmId) -> Option<&Squad> { self.squads.iter().find(|s| !s.disbanded && s.firm == firm) }

    // ---- who holds what
    /// Offices currently held by an actor.
    pub fn offices_of(&self, a: Actor) -> Vec<OfficeId> { self.offices.iter().filter(|o| !o.abolished && o.holder == Some(a)).map(|o| o.id).collect() }
    pub fn bodies_of(&self, a: Actor) -> Vec<BodyId> { self.bodies.iter().filter(|b| !b.abolished && b.has_member(a)).map(|b| b.id).collect() }
    pub fn holds_any(&self, a: Actor) -> bool { self.offices.iter().any(|o| !o.abolished && o.holder == Some(a)) || self.bodies.iter().any(|b| !b.abolished && b.has_member(a)) }
    /// The office that directs a watch or agency naming `name` as its head: that office while it stands; once it is
    /// abolished (or if it never was), the live office nearest above `jur` holding `Power::Command` - the command of
    /// the watch passes with the power to command it. None for a unit that names no head.
    pub fn commanding_office(&self, jur: JurId, name: &str) -> Option<OfficeId> {
        if name.trim().is_empty() { return None; }
        if let Some(o) = self.office_by_name(jur, name) { return Some(o); }
        self.chain(jur).into_iter().find_map(|j| self.offices.iter().find(|o| !o.abolished && o.jur == j && o.def.powers.contains(&Power::Command)).map(|o| o.id))
    }
    pub fn has_power(&self, a: Actor, jur: JurId, power: Power) -> bool {
        self.offices.iter().any(|o| !o.abolished && o.holder == Some(a) && o.def.powers.contains(&power) && self.within(jur, o.jur))
    }
    /// The actor the player currently acts as for civic purposes.
    pub fn player_actor(&self) -> Actor {
        match self.player.possessing { Some(p) => Actor::Person(p), None => Actor::Player }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Polity {
        let mut p = Polity::default();
        let town = p.add_jurisdiction("Town", None);
        let north = p.add_jurisdiction("North", Some(town));
        let _south = p.add_jurisdiction("South", Some(town));
        p.add_jurisdiction("Upper North", Some(north));
        p.add_jurisdiction("Lower North", Some(north));
        p
    }

    #[test]
    fn districts_are_a_tree() {
        let mut p = tree();
        let (town, north, south, upper, lower) = (JurId(0), JurId(1), JurId(2), JurId(3), JurId(4));
        assert_eq!(p.town, town);
        assert_eq!(p.children(town), vec![north, south]);
        assert!(!p.is_leaf(north) && p.is_leaf(south) && p.is_leaf(upper));
        assert_eq!(p.districts(), vec![south, upper, lower]);
        assert_eq!(p.leaves_under(north), vec![upper, lower]);
        assert_eq!(p.chain(lower), vec![lower, north, town]);
        assert!(p.within(upper, north) && p.within(upper, town) && !p.within(upper, south) && !p.within(north, upper));
        assert_eq!((p.depth(town), p.depth(lower)), (0, 2));
        assert_eq!(p.jur_by_name(" lower north "), Some(lower));
        assert_eq!(p.jur_by_name(""), Some(town));
        // Merging the two halves of the north away leaves the north itself a lowest-level district again.
        p.jur_mut(upper).dissolved = true;
        p.jur_mut(lower).dissolved = true;
        assert_eq!(p.districts(), vec![north, south]);
        assert_eq!(p.jur_by_name("Lower North"), None);
    }

    #[test]
    fn offices_are_found_nearest_first_and_powers_reach_downward() {
        let mut p = tree();
        let def = |name: &str, powers: Vec<Power>| OfficeDef { name: name.into(), powers, selection: Selection::Fixed, term_days: 0, term_limit: 0, salary: 0.0, eligibility: "is_adult".into(), holder: String::new(), removal: vec![], removal_by: vec![], may_dissolve: vec![], decree_matters: vec![], regent: String::new(), serves_with: String::new() };
        p.offices.push(Office { id: OfficeId(0), jur: JurId(0), def: def("Reeve", vec![Power::Decree]), holder: Some(Actor::Player), since_day: 0, term_ends: None, abolished: false, created_by: None, served: vec![(Actor::Player, 1)] });
        p.offices.push(Office { id: OfficeId(1), jur: JurId(1), def: def("Reeve", vec![Power::Command]), holder: Some(Actor::Person(PersonId(5))), since_day: 0, term_ends: None, abolished: false, created_by: None, served: vec![] });
        assert_eq!(p.office_by_name(JurId(3), "reeve"), Some(OfficeId(1))); // the north's own, from within the north
        assert_eq!(p.office_by_name(JurId(2), "Reeve"), Some(OfficeId(0)));
        assert!(p.has_power(Actor::Player, JurId(4), Power::Decree));
        assert!(p.has_power(Actor::Person(PersonId(5)), JurId(3), Power::Command));
        assert!(!p.has_power(Actor::Person(PersonId(5)), JurId(2), Power::Command)); // the north's reeve has no writ in the south
        assert_eq!(p.office(OfficeId(0)).terms_of(Actor::Player), 1);
        assert_eq!(p.player_actor(), Actor::Player);
        p.player.possessing = Some(PersonId(9));
        assert_eq!(p.player_actor(), Actor::Person(PersonId(9)));
    }

    #[test]
    fn a_watch_whose_head_is_abolished_answers_to_whoever_holds_command() {
        let mut p = tree();
        let def = |name: &str, powers: Vec<Power>| OfficeDef { name: name.into(), powers, selection: Selection::Fixed, term_days: 0, term_limit: 0, salary: 0.0, eligibility: "is_adult".into(), holder: String::new(), removal: vec![], removal_by: vec![], may_dissolve: vec![], decree_matters: vec![], regent: String::new(), serves_with: String::new() };
        let office = |id: u32, jur: u32, name: &str, powers: Vec<Power>| Office { id: OfficeId(id), jur: JurId(jur), def: def(name, powers), holder: Some(Actor::Person(PersonId(id))), since_day: 0, term_ends: None, abolished: false, created_by: None, served: vec![] };
        p.offices.push(office(0, 0, "Sovereign", vec![Power::Decree, Power::Command]));
        p.offices.push(office(1, 0, "Clerk of the Works", vec![Power::Appoint]));
        p.offices.push(office(2, 0, "Mayor", vec![Power::Appoint, Power::Command]));
        p.offices.push(office(3, 1, "Reeve", vec![Power::Command]));
        // While it stands, the office named heads the watch; one that names nobody has no head.
        assert_eq!(p.commanding_office(JurId(0), "Sovereign"), Some(OfficeId(0)));
        assert_eq!(p.commanding_office(JurId(0), ""), None);
        // Abolished, its command passes to the nearest office that holds command: the north's reeve for a northern
        // watch, the mayor for the town's - never an office without the power.
        p.offices[0].abolished = true;
        assert_eq!(p.commanding_office(JurId(0), "Sovereign"), Some(OfficeId(2)));
        assert_eq!(p.commanding_office(JurId(3), "Sovereign"), Some(OfficeId(3)));
        assert_eq!(p.commanding_office(JurId(2), "Sovereign"), Some(OfficeId(2)));
        p.offices[2].abolished = true;
        assert_eq!(p.commanding_office(JurId(0), "Sovereign"), None);
    }

    #[test]
    fn a_body_knows_its_seats() {
        let seat = |m: u32, group: u8, district: Option<JurId>, party: Option<PartyId>| Seat { member: Actor::Person(PersonId(m)), group, district, class: 0, party, since_day: 0, term_ends: Some(84) };
        let def: BodyDef = serde_json::from_str(r#"{"name": "House", "seats": 4}"#).unwrap();
        let b = Body {
            id: BodyId(0), jur: JurId(0), def, term_ends: Some(84), abolished: false, created_by: None,
            seats: vec![seat(1, 0, Some(JurId(1)), Some(PartyId(0))), seat(2, 0, Some(JurId(2)), None), seat(3, 1, None, Some(PartyId(0)))],
            apportion: vec![(0, JurId(1), 1), (0, JurId(2), 1), (1, JurId(1), 2)], apportioned_day: 0, served: vec![],
        };
        assert!(b.has_member(Actor::Person(PersonId(2))) && !b.has_member(Actor::Player));
        assert_eq!(b.members().count(), 3);
        assert_eq!((b.seats_in(JurId(1)), b.seats_in(JurId(2)), b.seats_in(JurId(3))), (3, 1, 0));
        assert!((b.share_of(PartyId(0)) - 2.0 / 3.0).abs() < 1e-6);
        let text = serde_json::to_string(&b).unwrap();
        let back: Body = serde_json::from_str(&text).unwrap();
        assert_eq!(back.seats, b.seats);
    }
}
