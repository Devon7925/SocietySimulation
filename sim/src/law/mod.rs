//! The statute book in motion: checking and describing drafts, enacting and
//! repealing, deciding whether an act is lawful, taxes and transfers, legal
//! statuses, event rules, zoning and districts as law, plans, competences
//! and rights, and the official assessments.
//!
//! STATUS: written. Every function below does what its comment says; the bodies live in the files named in
//! the layout below, ported from v1's `sim/legacy/law/` (and `sim/legacy/assess.rs`) and widened to the v2 format.
//!
//! Layout, as v1: `index` (look-up tables over the clauses in
//! force, rebuilt when the book changes), `validate` / `describe` / `manual`,
//! `enact`, `conduct`, `fiscal`, `status`, `events`, `property`, `impact`,
//! plus `zoning`, `districts`, `plans`, `review` (competences and rights)
//! and `assess`.
//!
//! What this module owns
//! ---------------------
//!  * `World::statutes` (through `enact` / `repeal`; `gov` owns bills);
//!  * `Person::statuses` (`set_status`), `Person::wishes` (`attempt`), `Person::scores`, `Person::fiscal`;
//!  * `Person::income` - written only by `pay_income`;
//!  * `Parcel::zone` (the zoning cache) and, on redistricting, `Parcel::jur` (through `World::assign_district`),
//!    new district jurisdictions and their street places (`Map::streets`);
//!  * each jurisdiction's day books (`revenue_today`, `spending_today`, `shortfall_today`).
//!
//! Money
//! -----
//! Nothing here creates or destroys coin except `Clause::Mint` (through
//! `World::mint(.., Door::Mint)`). Every other movement is a
//! `World::transfer`, and every movement to or from a treasury goes through
//! `treasury_pay` / `treasury_collect` so the books are kept. Two rules for
//! everyone else:
//!
//!  * **All income reaches a person through `pay_income`** - wages (from
//!    `economy`'s payroll), profit, rent (`housing`), interest, transfers,
//!    salaries (`gov`), gig pay. It moves the coin from the payer, withholds
//!    what is due, and writes `Person::income`. Nobody else writes
//!    `Household::money` to pay someone.
//!  * **Every sale, hire, letting and loan asks the law at the moment it
//!    happens**: `attempt` for whether it may be done, `price_bounds` for
//!    limits, `subsidy` and the tax doors (`sale_tax`, `payroll_tax`,
//!    `collect_tariff`, `toll`) for what the treasury adds or takes.
//!
//! Who is bound
//! ------------
//! A statute binds acts done at places within its jurisdiction
//! (`applies_at`), and duties, levies on persons, transfers and statuses
//! bind those who live within it (`subject_to`; those sleeping rough answer
//! only to the town). A clause a court has struck binds nobody
//! (`Statute::clause_binds`).
//!
//! What this module counts on from the others
//! ------------------------------------------
//!  * `enforce::report_offence` counts every offence it is handed on the statute (`stats.offences`,
//!    `today_offences`), as its stub does: this module counts only what it keeps (`refrained`) and the tax
//!    hidden at the moment it is hidden. `enforce::detection_chance` is what every would-be offender fears.
//!  * The doors where each levy base is collected are listed at the head of `fiscal.rs`; a base whose door is
//!    never called is never collected.
//!
//! Cost
//! ----
//! `attempt` is asked for every act of every person. The bans in force are filed by action and, where a ban's
//! `when` pins the act to one good, practice, recipe or craft (`good == "name"` as a conjunct), by that too, so an
//! act is weighed only against the clauses that could bind it; the tables are rebuilt only when the book's stamp
//! changes. An act no ban could touch costs its wish being remembered and one look at the tables (well under a
//! microsecond); one a ban does touch costs that ban's `who` and `when` and the would-be offender's reckoning.
//! Everything that walks people (statuses, transfers, the weekly levies and audits, assessments) runs in the
//! morning; event rules wait for their hour; redistricting and rezoning walk the parcels only on enactment.
use crate::enforce::Trail;
use crate::statute::*;
use crate::types::*;
use serde::{Deserialize, Serialize};

mod assess;
mod conduct;
mod ctx;
mod debt;
mod describe;
mod districts;
mod enact;
mod events;
mod fiscal;
mod impact;
pub mod index;
mod manual;
mod plans;
mod property;
mod review;
mod status;
mod validate;
mod zoning;

pub use assess::examination_sd;
pub use conduct::{attend_place, binding_ban};
pub use fiscal::toll_due;
pub use manual::{manual_examples, Example};
pub use plans::plan_stakes;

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

/// What the law keeps between days, and the look-up tables over the clauses in force (rebuilt, never saved).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LawState {
    /// Which clauses bear on which action, levy base, priced thing, schedule and event: indices only, rebuilt
    /// whenever the statute book no longer matches its stamp (so it heals itself after a load).
    #[serde(skip)]
    pub index: index::Index,
    /// Nesting of event rules firing from within effects (guards against loops).
    #[serde(skip)]
    pub(crate) depth: u8,
    /// Appointments to statuses waiting on the player (see `pending_appointments`).
    pub pending: Vec<PendingAppointment>,
    /// Firms whose manager has decided to keep this week's sales off the books.
    pub off_books: Vec<FirmId>,
    /// The day whose `revenue_today` / `spending_today` / `shortfall_today` the jurisdictions hold.
    pub books_day: i32,
    /// Day + 1 on which a shortfall was last chronicled (0 = never).
    pub shortfall_noted: i32,
    /// What each jurisdiction's court was before a statute changed it: (statute, jurisdiction, court).
    pub prior_courts: Vec<(StatuteId, JurId, CourtDef)>,
    // constitution:
    /// Statutes suspended (`Clause::Suspend`): (the statute suspended, the statute suspending it, the day the
    /// suspension runs out - `i32::MAX` while the suspending statute stands).
    pub suspended: Vec<(StatuteId, StatuteId, i32)>,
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
    /// Coins the law's transfers owed them today (arrears falling due included), paid or not.
    pub owed_today: f32,
    /// Of `short_today`, what is still owed them as arrears (`Shortfall::Arrears`): deferred, not denied.
    pub deferred_today: f32,
    /// Transfers owed them and not yet paid, by statute (`Shortfall::Arrears`); dropped if the statute goes.
    pub arrears: Vec<(StatuteId, f32)>,
    /// The trust that promises of the law left unkept have cost them and that has not been made good (`life`).
    pub let_down: f32,
    /// Income received today, and smoothed over about a week, by kind: wage, profit, rent, interest. (What
    /// they reckon hiding it would save, and what a proposed levy on one kind would take.)
    pub today_kind: [f32; 4],
    pub avg_kind: [f32; 4],
    /// The same over the last day or two (each day's weight halving): what the treasury's clerks read as what
    /// people earn now (`taxable_income`).
    #[serde(default)]
    pub recent_kind: [f32; 4],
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

/// Legal bounds on a price for one buyer / tenant / borrower / worker. `min` is 0 when
/// there is no floor and `max` is infinite when there is no ceiling.
/// `statute` / `clause` name the rule that binds (the one `price` breaks, if it breaks one).
#[derive(Clone, Copy, Debug)]
pub struct Bounds { pub min: f32, pub max: f32, pub statute: StatuteId, pub clause: usize }

/// A status on sale that would make an act lawful for someone (see `licence_for`).
#[derive(Clone, Debug)]
pub struct Licence {
    pub statute: StatuteId,
    pub jur: JurId,
    pub status: String,
    pub fee: f32,
}

/// What a property clause did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransferOutcome {
    /// Parcels or firms the selection matched.
    pub matched: u32,
    /// Parcels that changed hands, and to whom; firms likewise.
    pub moved: Vec<(ParcelId, Owner)>,
    pub firms_moved: Vec<(FirmId, Owner)>,
    /// Owners who refused and could not be made to give way.
    pub resisted: u32,
}

/// A production order as it bears on one firm this week (from a `Clause::Plan` in force).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    pub statute: StatuteId,
    pub clause: usize,
    pub good: GoodId,
    /// Units it must sell this week.
    pub quota: f32,
    /// What it must sell them at, if the plan sets a price.
    pub price: Option<f32>,
}

/// Why a statute (or one clause of it) cannot stand.
#[derive(Clone, Debug, PartialEq)]
pub enum Ground {
    /// It does what a right in force says no statute may: the constitutional statute and clause that declare the right, and its name.
    Right { statute: StatuteId, clause: usize, name: String },
    /// It legislates on a matter the level it was enacted at is not competent for (and names the level that is, if any).
    Competence { belongs_to: Option<JurId> },
}

/// One way in which a statute offends a right or exceeds a competence: which clause of it, and on what ground.
/// (The coordinator's note called this `Offence`; that name is `enforce`'s for a crime committed.)
#[derive(Clone, Debug, PartialEq)]
pub struct Offends {
    pub ground: Ground,
    /// The offending clause of the statute examined.
    pub clause_ix: usize,
}

// ------------------------------------------------------------ the drafter's side

/// Check a draft against this world. Returns messages a drafter can act on; empty means it may be proposed.
/// Must check: every expression against the right variable list (`scope::vars_for`); every name against the
/// codex and the polity (goods, recipes, practices, crafts, building types and classes, fields and techs,
/// hazards, districts, offices, bodies, statuses - say which name resolved to nothing and offer near matches);
/// sensible ranges; `Require` only with `Action::may_be_required`; `Right` and `Competence` only in a
/// constitutional statute; compensatory seat groups only with a list vote; and `offends` - a draft outside
/// its level's competence or against a right is refused here (the player is told which right), though the
/// people's representatives may still enact such a thing by amending the constitution first.
///
/// REAL.
pub fn validate(w: &World, s: &Statute) -> Vec<String> { validate::validate(w, s) }

/// Each clause as one exact plain-English sentence: what will mechanically happen, with this world's names.
/// This is what the player reads before enacting.
///
/// REAL.
pub fn describe(w: &World, s: &Statute) -> Vec<String> { describe::describe(w, s) }

/// The complete reference for a drafter, generated for this world: the fixed grammar (every clause with its JSON
/// shape and an example, every variable in every scope: `scope::*_VARS`), plus this world's glossary (goods and
/// what they are, recipes, practices, crafts, building types and classes, fields, hazards, weekday and season
/// names, the coin's name), units and magnitudes (`codex.base_wage`, base prices). It is the system prompt of the
/// drafting model, so it must be accurate to the serde shapes in `statute.rs`.
///
/// REAL.
pub fn manual(w: &World) -> String { manual::manual(w) }

// ------------------------------------------------------------ the statute book

/// Reserve the next statute id (bills are given their id when introduced, so opinions can refer to them). REAL.
pub fn next_id(w: &mut World) -> StatuteId {
    let max = w.statutes.iter().map(|s| s.id.0).chain(w.polity.bills.iter().map(|b| b.statute.id.0)).max().unwrap_or(0);
    StatuteId(max + 1)
}

/// Put a statute into force. Called by `gov` when a bill passes or is decreed, by `worldgen` for the founding
/// charter, by `forecast` inside a fork, and by a successful rising. Does not ask whether it may be enacted
/// (procedure is `gov`'s, validity is `validate`'s): it enacts.
///
/// Must: give it an id if it has none (`next_id`); resolve `jurisdiction` to `jur`; mark it `Active` with today's
/// date and `passed_by`; push it to `World::statutes`; then apply the clauses that act at once -
///  * `Office` / `Body` / `Procedure` / `Abolish` through `gov::apply_*` / `gov::abolish`;
///  * `Unit` / `Clerks` / `PublicWorks` / `Research` / `Agency`: turn each into an `AgencyDef`
///    (`AgencyDef::from_*`) and call `public::found_agency`; for one with an `enforce` task also
///    `enforce::apply_unit` with the firm that returned;
///  * `Instrument` / `Court` through `enforce::apply_instrument` / setting `Jurisdiction::court` (remembering the old one);
///  * `Zone`: `rezone`. `Districts`: `redistrict`. `Property`: `execute_transfer`. One-off `Mint`. `Repeal`. `Declaration`.
///  * `Status` rules and event rules that fire on enactment; `emit_about(Enactment)`.
///  * `Competence` narrowing: statutes left outside their level's competence lapse (repeal them, "lapsed").
///
/// And rebuild the index.
///
/// REAL.
pub fn enact(w: &mut World, s: Statute, passed_by: &str) -> StatuteId { enact::enact(w, s, passed_by) }

/// Strike a statute from the book. Standing effects of institutional clauses are undone where that is meaningful:
/// an agency or unit it created is dissolved (`public::dissolve_agency`, `enforce::disband`), a court it set
/// reverts, its zones lift (`rezone`); an office or body is not abolished by repealing the statute that made it
/// (that takes `Abolish`), and districts stay as drawn. True if it was in force.
///
/// REAL.
pub fn repeal(w: &mut World, id: StatuteId, how: &str) -> bool { enact::repeal(w, id, how) }

/// Rebuild the look-up tables over the clauses in force. Called by `enact`, `repeal`, after a load (`api`), and by
/// anyone who has changed the statute book by hand (tests). Also registers the names of the statuses and
/// assessments the clauses in force define. REAL.
pub fn rebuild(w: &mut World) { index::rebuild(w) }

/// Does a statute bind acts done at this place? (It is in force and the place lies within its jurisdiction.) REAL.
pub fn applies_at(w: &World, sid: StatuteId, place: PlaceId) -> bool {
    w.statute(sid).is_some_and(|s| s.is_active() && w.polity.within(w.jur_of_place(place), s.jur))
}

/// Is this person among those a jurisdiction's duties, levies, transfers and statuses reach? Those who live within
/// it; a household sleeping rough answers only to the town. REAL.
pub fn subject_to(w: &World, p: PersonId, jur: JurId) -> bool {
    let Some(per) = w.get_person(p) else { return false };
    match w.home_jur_of(per.household) { Some(home) => w.polity.within(home, jur), None => jur == w.polity.town }
}

// ------------------------------------------------------------ conduct

/// How an act of this kind comes to light: in the open, behind doors, or only as a hole in the books.
/// (Out of doors: seen. In a building that is not public: private. Lending, letting, hiring and the like: paper.)
/// REAL.
pub fn trail_for(w: &World, act: &Act) -> Trail { conduct::trail_for(w, act) }

/// Someone is about to do something. THE question every module asks before any act the law might care about, at
/// the moment and place it is done, with a truthful `Act` (see `Act`'s fields: fill in everything that is true).
///
/// Must: append a `Wish` to `Person::wishes` (capped, newest last); find the `Forbid` clauses in force at
/// `act.place` whose `who` holds for `p` and whose `when` holds for the act (`scope::ActScope`); if none,
/// `Lawful`. Otherwise evaluate the fine, ask `enforce::detection_chance`, and let the person choose with
/// `decide::would_break` (gain = `act.value`). Obeying adds the act's value to `Felt::constrained` (and to
/// `Felt::slighted` if the rule singles out a group) and counts `refrained`. Breaking counts an offence and calls
/// `enforce::report_offence`; if that returns true the act was `Stopped`.
///
/// The caller must honour the verdict: go ahead only if `Verdict::proceeds`.
///
/// REAL.
pub fn attempt(w: &mut World, p: PersonId, act: &Act) -> Verdict { conduct::attempt(w, p, act) }

/// Like `attempt` but for someone who will not knowingly break the law (an agency, the scrupulous), and without
/// recording anything: is this act free of any ban? REAL.
pub fn permitted(w: &World, p: PersonId, act: &Act) -> bool { conduct::permitted(w, p, act) }

/// The `Require` rule, if any, that binds this person to `action` right now (a district's duties bind those who
/// live in it). `life` asks at the moments that matter - the hour lessons begin, the morning of a poll, the hour of
/// a summons - then decides with `would_shirk` and reports with `duty_outcome`. REAL.
pub fn duty(w: &World, p: PersonId, action: Action) -> Option<Duty> { conduct::duty(w, p, action) }

/// As `duty`, for the duty to do one particular practice (a compulsory rite, lesson or cure). REAL.
pub fn duty_to_practise(w: &World, p: PersonId, practice: PracticeId) -> Option<Duty> { conduct::duty_to_practise(w, p, practice) }

/// The clause behind a duty. REAL.
pub fn duty_clause(w: &World, duty: Duty) -> Option<&Conduct> {
    match w.statute(duty.statute)?.clauses.get(duty.clause)? { Clause::Conduct(c) => Some(c), _ => None }
}

/// Would the person (or, for a child, their guardian) neglect this duty, given that fulfilling it costs them
/// `cost` coins' worth of time or money? (`decide::would_break` against the sanction and the chance of its being
/// noticed.) REAL.
pub fn would_shirk(w: &mut World, p: PersonId, duty: Duty, cost: f32) -> bool { conduct::would_shirk(w, p, duty, cost) }

/// The person has decided whether to fulfil a duty. Call once per occasion. Fulfilling it adds `cost` to
/// `Felt::constrained`; refusing is an offence handed to `enforce::report_offence`. True if they were stopped or
/// punished on the spot. REAL.
pub fn duty_outcome(w: &mut World, p: PersonId, duty: Duty, fulfilled: bool, cost: f32) -> bool { conduct::duty_outcome(w, p, duty, fulfilled, cost) }

/// The legal limits, if any, on a price asked of or paid to `who` (the buyer, tenant, borrower or worker) at
/// `place`: `Clause::Price` rules for this target in force there whose `who` holds. `price` is what is proposed
/// (so the answer can name the rule it would break). None when no rule applies. Callers: `economy` (every sale
/// and every wage), `housing` (rents), lenders (interest). REAL.
pub fn price_bounds(w: &World, target: Priced, who: PersonId, price: f32, place: PlaceId) -> Option<Bounds> { fiscal::price_bounds(w, target, who, price, place) }

/// A seller, landlord, lender or employer (`offender`: for a firm, its manager) is about to charge or pay `price`
/// where `b` sets a legal limit. `gain` is what breaking the limit is worth to them in coins. `Lawful` if the
/// price is within bounds; `Refrained` if they will keep to the limit (the caller then uses the bound);
/// `Violated` if they go ahead off the books; `Stopped` if they tried and were caught. REAL.
pub fn price_breach(w: &mut World, offender: PersonId, b: &Bounds, target: Priced, price: f32, gain: f32, place: PlaceId) -> Verdict { conduct::price_breach(w, offender, b, target, price, gain, place) }

// ------------------------------------------------------------ land

/// May a building of this type, with so many storeys and units, be put up on this parcel? Reads the parcel's
/// zoning cache. Err names the statute and clause that forbid it. Zoning is not a ban someone weighs breaking:
/// what it refuses is not built - unless whoever administers it is paid to look away (`enforce::offer_bribe`,
/// by `housing`). `housing::build` must ask this, and `attempt(Action::Build)` as well. REAL.
pub fn may_build(w: &World, parcel: ParcelId, kind: BuildingTypeId, storeys: u8, units: u32) -> Result<(), (StatuteId, usize)> {
    zoning::may_build(w, parcel, kind, storeys, units)
}

/// May this recipe be taken up at a building on this parcel (a change of use)? The parcel's zone may cap the
/// nuisance a recipe makes. `economy` asks before a firm adds a line. REAL.
pub fn may_use(w: &World, parcel: ParcelId, recipe: RecipeId) -> Result<(), (StatuteId, usize)> {
    zoning::may_use(w, parcel, recipe)
}

/// Recompute every parcel's `zone` from the `Zone` clauses in force (the tightest of all that cover it: a
/// district's and the town's both bind). Called by `enact` / `repeal` of a statute with a zone, by `redistrict`,
/// and by `worldgen` / `housing` after adding parcels (pass the new ones; None = all). Walks parcels x zone
/// clauses: not for per-slot use. REAL.
pub fn rezone(w: &mut World, only: Option<&[ParcelId]>) { zoning::rezone(w, only) }

/// Carry out a `Districts` clause: create the districts named or needed under `under`, assign every parcel under
/// it to one (`World::assign_district`; `Scheme::Equal` and `Drawn` must give compact, contiguous districts),
/// dissolve districts left empty, give each new district a street place (`World::add_place`, `Map::streets`),
/// re-zone, and tell `gov::districts_redrawn` so that bodies elected by district follow the new lines at their
/// next election. Statutes of a dissolved district lapse. Returns how many parcels changed district. REAL.
pub fn redistrict(w: &mut World, jur: JurId, def: &DistrictsDef, source: Option<StatuteId>) -> u32 { districts::redistrict(w, jur, def, source) }

/// Carry out a change of ownership ordered by statute (`Clause::Property`, `Effect::MoveProperty`). An owner who
/// stands to lose decides for themselves whether to give the thing up (`decide::would_break`); if they refuse, the
/// seizure happens only if some enforcer of the jurisdiction is willing to carry it out. Land moves through
/// `housing::convey` (price 0, compensation paid by `treasury_pay`); firms through `economy::set_owners`. REAL.
pub fn execute_transfer(w: &mut World, sid: StatuteId, what: Holding, select: &str, to: &Recipient, compensation: f32, subject: Option<PersonId>) -> TransferOutcome { property::execute_transfer(w, sid, what, select, to, compensation, subject) }

// ------------------------------------------------------------ plans

/// The production orders binding a firm this week (`Clause::Plan`s in force whose `for` matches it). `economy`
/// reads these each morning: a manager decides, as with any rule, whether the firm complies (`decide::would_break`
/// against the plan's sanction), and reports the week's outcome with `plan_outcome`. REAL.
pub fn orders_for(w: &World, firm: FirmId) -> Vec<Order> { plans::orders_for(w, firm) }

/// A firm's week against one order is over: it delivered so much. A shortfall is an offence by its manager, with
/// a paper trail. REAL.
pub fn plan_outcome(w: &mut World, firm: FirmId, order: &Order, delivered: f32) { plans::plan_outcome(w, firm, order, delivered) }

// ------------------------------------------------------------ competences and rights

/// The ways in which a statute offends a right in force or exceeds the competence of the level it is (or would be)
/// enacted at. Purely mechanical: it compares clauses with clauses and decides nothing. Used by `validate`, by
/// `enact` when competence is narrowed, and by a reviewing court. Whether anyone *brings* a challenge and whether
/// the judges *strike* are people's decisions (`gov::bring_challenge`, `decide::would_strike`).
///
/// What offends: a `Forbid` (or a levy, fee or licence that burdens) reaching conduct a `Protection::Conduct`
/// covers; a condition (`who`, `when`, `filter`...) that reads a variable or status named in a
/// `Protection::Equal`; a sanction beyond the fine a `Protection::Process` allows, in a jurisdiction whose court
/// is not of the kind required; a `Property` clause paying less than a `Protection::Property` requires; a levy
/// above a `LevyCap`; a franchise narrower than a `Protection::Franchise`; any clause on a matter outside the
/// enacting level's competence. REAL.
pub fn offends(w: &World, s: &Statute) -> Vec<Offends> { review::offends(w, s) }

/// May this level legislate on this clause's matter, by the `Competence` clauses in force? (Anything, if none is in
/// force anywhere.) REAL.
pub fn competent(w: &World, jur: JurId, clause: &Clause) -> bool { review::competent(w, jur, clause) }

/// A court has struck a statute (clause None) or one clause of it: record it (`Statute::struck`, or repeal the
/// whole), undo the standing effects as `repeal` would, chronicle it. Called by `gov::hear_challenge`. REAL.
pub fn strike(w: &mut World, sid: StatuteId, clause: Option<usize>, by: &str) { enact::strike(w, sid, clause, by) }

// ------------------------------------------------------------ the treasury's doors

/// Spend from a treasury to someone: as much of `amount` as is there. Books the spending and, if a statute is
/// named, its `paid_out`. Returns what was paid. A caller who owed more should record the rest with
/// `treasury_shortfall`. REAL.
#[track_caller]
pub fn treasury_pay(w: &mut World, jur: JurId, to: Owner, amount: f32, statute: Option<StatuteId>) -> f32 {
    if jur.ix() >= w.polity.jurisdictions.len() { return 0.0; }
    let paid = w.transfer(Owner::State(jur), to, amount);
    if paid <= 0.0 { return 0.0; }
    w.polity.jurisdictions[jur.ix()].spending_today += paid;
    if let Some(s) = statute.and_then(|sid| w.statute_mut(sid)) { s.stats.paid_out += paid; }
    paid
}

/// Take into a treasury from someone: as much of `amount` as they have. Books the revenue and, if a statute is
/// named, its `revenue`. Returns what was collected. REAL.
#[track_caller]
pub fn treasury_collect(w: &mut World, jur: JurId, from: Owner, amount: f32, statute: Option<StatuteId>) -> f32 {
    if jur.ix() >= w.polity.jurisdictions.len() { return 0.0; }
    let got = w.transfer(from, Owner::State(jur), amount);
    if got <= 0.0 { return 0.0; }
    w.polity.jurisdictions[jur.ix()].revenue_today += got;
    if let Some(s) = statute.and_then(|sid| w.statute_mut(sid)) { s.stats.revenue += got; }
    got
}

/// Record that a jurisdiction owed `amount` today and could not pay it (benefits, wages, compensation). `life`
/// reads `Jurisdiction::shortfall_today` (a broken promise erodes trust). REAL.
pub fn treasury_shortfall(w: &mut World, jur: JurId, amount: f32) {
    if amount.is_nan() || amount <= 0.0 { return; }
    if let Some(j) = w.polity.jurisdictions.get_mut(jur.ix()) { j.shortfall_today += amount; }
}

// ------------------------------------------------------------ income and taxes

/// Pay a person. THE way income reaches anyone. Moves up to `gross` from `payer`'s purse (a firm's till for wages
/// and dividends, a treasury for stipends and salaries, a tenant's or borrower's purse for rent and interest, a
/// gig's poster), withholds the levies on that kind of income due from this person to the treasuries entitled to
/// them (unless they are hiding this income from that levy: then the tax goes with them and is noted in
/// `FiscalState::owed` for the weekly audit), credits the rest to their household, and adds to `Person::income`
/// under `kind` (and `tax`). Returns the net amount their household received. If the payer has less than `gross`,
/// less is paid: compare the return with what you expected and deal with the shortfall yourself.
///
/// REAL.
#[track_caller]
pub fn pay_income(w: &mut World, payer: Owner, p: PersonId, gross: f32, kind: IncomeKind) -> f32 { fiscal::pay_income(w, payer, p, gross, kind) }

/// The tax that would be withheld from a payment of this kind and size to this person, as they stand: what someone
/// weighing an engagement, a letting or a loan reckons with. REAL.
pub fn expected_tax(w: &World, p: PersonId, amount: f32, kind: IncomeKind) -> f32 { fiscal::expected_tax(w, p, amount, kind) }

/// A firm has just sold `value` coins' worth of `good` at `place`: take the sales levies due from its till
/// (through `treasury_collect`), unless its manager keeps the sale off the books. Returns the tax taken. Called
/// by `economy` on every sale, after the buyer has paid. REAL.
pub fn sale_tax(w: &mut World, firm: FirmId, good: GoodId, value: f32, place: PlaceId) -> f32 { fiscal::sale_tax(w, firm, good, value, place) }
/// The rate `sale_tax` would take, for a firm reckoning its price. REAL.
pub fn sale_tax_rate(w: &World, firm: FirmId, good: GoodId) -> f32 { fiscal::sale_tax_rate(w, firm, good) }

/// A firm has just paid `wages` coins in wages: take the payroll levies due from its till. Returns the tax taken.
/// Called by `economy`'s payroll. REAL.
pub fn payroll_tax(w: &mut World, firm: FirmId, wages: f32) -> f32 { fiscal::payroll_tax(w, firm, wages) }
/// The rate `payroll_tax` would take on a wage in this craft. REAL.
pub fn payroll_tax_rate(w: &World, firm: FirmId, skill: SkillId) -> f32 { fiscal::payroll_tax_rate(w, firm, skill) }

// integration:
/// A firm has just booked `profit` coins of profit for the day (what it made over its costs; nothing on a day at a
/// loss): take the `firm_profit` levies due from its till. Returns the tax taken. Called by `economy` at the close
/// of each firm's day. REAL.
pub fn profit_tax(w: &mut World, firm: FirmId, profit: f32) -> f32 { fiscal::profit_tax(w, firm, profit) }
/// The share (0..1) of what this bank owes its depositors that the law says it must keep in its till (the highest
/// `reserve` clause binding it; 0 if none). Banks lend nothing below it. REAL.
pub fn reserve_floor(w: &World, bank: FirmId) -> f32 { fiscal::reserve_floor(w, bank) }

/// The duty on bringing a good in from outside (`import`) or sending it out, as a fraction of its value. REAL.
pub fn tariff_rate(w: &World, import: bool, good: GoodId) -> f32 { fiscal::tariff_rate(w, import, good) }
/// Goods worth `value` have just crossed with the outside traders on `payer`'s account: take the duty from them.
/// Returns the duty taken. Called by `economy` when it deals with the traders. REAL.
pub fn collect_tariff(w: &mut World, payer: Owner, import: bool, good: GoodId, value: f32) -> f32 { fiscal::collect_tariff(w, payer, import, good, value) }

/// A person is about to enter a place: the toll due there, if any (0 when there is none, which must cost almost
/// nothing to find out: `life` asks on every arrival). The person weighs paying, going elsewhere or slipping
/// through as with any rule; this takes the toll from their household if they pay. Returns what was paid. REAL.
pub fn toll(w: &mut World, p: PersonId, place: PlaceId) -> f32 { fiscal::toll(w, p, place) }

/// An estate is passing: take the inheritance levies from the deceased's household before the heirs divide it.
/// Returns the tax taken. Called by `demography`. REAL.
pub fn inheritance_tax(w: &mut World, deceased: PersonId, estate: f32) -> f32 { fiscal::inheritance_tax(w, deceased, estate) }

/// What income levies reach of a person's income, coins a day by kind (wage, profit, rent, interest), as the
/// treasury's clerks would reckon it: their record over the last week or over the last day or two, whichever is
/// less (or for someone newly engaged, what their engagements will pay). REAL.
pub fn taxable_income(w: &World, p: PersonId) -> [f32; 4] { fiscal::books_income(w, p) }

/// The share of a price the treasury would pay for this buyer / tenant / borrower / worker (0..=1). REAL.
pub fn subsidy_rate(w: &World, who: PersonId, target: Priced) -> f32 { fiscal::subsidy_rate(w, who, target) }
/// A sale, a day's rent, a week's interest or a wage of `gross` coins is being settled for `who`: pay the
/// treasury's share to `to` (the seller, landlord, lender; for a wage subsidy, the employer). Returns what the
/// treasury paid; the buyer owes the rest. When the treasury is short it pays what it can. REAL.
pub fn subsidy(w: &mut World, who: PersonId, target: Priced, gross: f32, to: Owner) -> f32 { fiscal::subsidy(w, who, target, gross, to) }

/// What a statute has in fact cost (-) or paid (+) this person, in coins a day (a smoothed record of taxes
/// taken, transfers and subsidies received, fines). `life` forms opinions from it. REAL.
pub fn lived_impact(w: &World, p: PersonId, sid: StatuteId) -> f32 { fiscal::lived_impact(w, p, sid) }

/// The first-order effect of a statute (in force or proposed) on one person, in coins a day, on their present
/// record: what its levies would take, its transfers pay, its bans stop (by replaying `Person::wishes`:
/// `scope::WishScope`), its duties demand. No knock-on effects: those are what forecasts are for. Used to
/// pre-screen drafts, and as the whole of foresight inside a fork. REAL.
pub fn direct_impact(w: &World, p: PersonId, s: &Statute) -> f32 { impact::direct_impact(w, p, s) }

/// The share of what a statute's transfers promise that the treasury can be expected not to pay, 0..=1, as its
/// clerks would reckon it from the books: what is promised a day (on a sample of those it names) against what the
/// treasury can bear (`headroom`), what the statutes it strikes now cost, and what its own levies would raise
/// (what they ask on the same sample, what is levied on property no more than people have in hand, times
/// `levy_yield_factor`). 0 for a statute with no recurring transfer. Bills are given it
/// when introduced (`StatuteStats::unpaid`); first-order readings of a transfer count only the rest. REAL.
pub fn expected_unpaid(w: &World, s: &Statute) -> f32 { impact::expected_unpaid(w, s) }

/// What the treasury of `jur` can bear in new spending a day, as its books show (`Jurisdiction::books`), reckoned
/// with prudence: what it takes in (`takings`) less what it lays out and owes and cannot pay (over the last week,
/// or the last few days if that is more), plus its reserve spread over a few years (a cushion, not an income: what
/// the law promises is meant to last). Negative when it is already failing its promises or living off its reserve. REAL.
pub fn headroom(w: &World, jur: JurId) -> f32 {
    let j = w.polity.jur(jur);
    let reserve = j.treasury.max(0.0) / (RESERVE_YEARS * DAYS_PER_YEAR as f32);
    let outlays = if j.books.is_empty() { j.spending_today + j.shortfall_today } else { books_mean(&j.books, DAYS_PER_WEEK as usize, |d| d[1] + d[2]).max(books_mean(&j.books, RECENT_DAYS, |d| d[1] + d[2])) };
    takings(w, jur) - outlays + reserve + debt::credit_per_day(w, jur)
}

/// The years over which a treasury's reserve is reckoned to help pay for what it is asked to take on (`headroom`).
pub(crate) const RESERVE_YEARS: f32 = 4.0;

/// What the treasury of `jur` owes on its notes (`Clause::Borrow`), principal and interest run up. REAL.
pub fn public_debt(w: &World, jur: JurId) -> f32 { debt::owed(w, jur, None) }

/// What falls due each week on the notes of `jur`. REAL.
pub fn debt_service(w: &World, jur: JurId) -> f32 { debt::weekly_service(w, jur) }

/// How likely a lender (`who`, or the ordinary one) reckons it that the treasury of `jur` will fail to pay what it
/// owes (its record with lenders, the weight of its debts on its takings, their trust in it). REAL.
pub fn public_default_risk(w: &World, jur: JurId, who: Option<PersonId>) -> f32 { debt::default_risk(w, jur, who, 0.0) }

/// Issue notes now under a borrowing clause in force (statute, clause index) for up to `want` coins, as far as its
/// limit allows and lenders will. What was raised. REAL.
pub fn borrow_now(w: &mut World, sid: StatuteId, clause: usize, want: f32) -> f32 {
    let Some(s) = w.statute(sid) else { return 0.0 };
    let jur = s.jur;
    let Some(Clause::Borrow(b)) = s.clauses.get(clause).cloned() else { return 0.0 };
    if !s.clause_binds(clause) { return 0.0; }
    debt::issue(w, jur, sid, clause as u32, &b, want)
}

/// What the treasury of `jur` takes in a day, reckoned with prudence: over the last week, or over the last few
/// days if that is less (with what levies by the week bring in a day added to those few days, as it comes in one
/// day in seven). REAL.
pub fn takings(w: &World, jur: JurId) -> f32 {
    let j = w.polity.jur(jur);
    if j.books.is_empty() { return j.revenue_today; }
    let week = DAYS_PER_WEEK as i32;
    let day = w.day();
    let weekly: f32 = w.statutes.iter().filter(|s| s.is_active() && s.jur == jur && s.clauses.iter().any(|c| matches!(c, Clause::Levy(l) if collected_weekly(l.base))))
        .map(|s| s.stats.revenue / (day - s.enacted_day.unwrap_or(day)).max(week) as f32).sum();
    books_mean(&j.books, week as usize, |d| d[0]).min(books_mean(&j.books, RECENT_DAYS, |d| d[0]) + weekly)
}

/// Is a levy on this base collected once a week (on wealth, land, buildings, heads, vacancy, nuisance), rather than
/// as the income, sale or wage it falls on is paid? REAL.
pub fn collected_weekly(b: LevyBase) -> bool {
    matches!(b, LevyBase::Wealth | LevyBase::LandValue | LevyBase::BuildingValue | LevyBase::Head | LevyBase::Vacancy | LevyBase::Nuisance)
}

/// The mean of a day's figure over the last `k` days of a treasury's books (as many as there are).
fn books_mean(books: &[[f32; 3]], k: usize, f: fn(&[f32; 3]) -> f32) -> f32 {
    if books.is_empty() { return 0.0; }
    let k = books.len().min(k).max(1);
    books[books.len() - k..].iter().map(f).sum::<f32>() / k as f32
}

/// What the treasury of `jur` has lately been paid of what the levies in force there ask on people's present
/// records (`takings` over what they ask, on a sample, 0.05..=1; where none is in force, what the jurisdiction it
/// lies in finds, and 0.8 at the top before any levy): evasion, what
/// people cannot pay, and records that run ahead of what is earned, all in one. What a new levy is expected to
/// raise is what it asks times this. REAL.
pub fn levy_yield_factor(w: &World, jur: JurId) -> f32 { impact::levy_yield_factor(w, jur) }

/// The last few days of the books, against which the week's are checked (`headroom`).
const RECENT_DAYS: usize = 3;

// integration:
/// `direct_impact` for everyone at once, by person index (0 for those not present): what is town-wide in the
/// reckoning (who a selector picks, what others want to steal, what land and firms a property rule moves) is
/// worked out once rather than once a person. For callers that would otherwise ask for each person in turn. REAL.
pub fn direct_impacts(w: &World, s: &Statute) -> Vec<f32> { impact::direct_impacts(w, s) }
/// `direct_impacts` for these people only, in the order given. REAL.
pub fn direct_impacts_of(w: &World, s: &Statute, who: &[PersonId]) -> Vec<f32> { impact::direct_impacts_of(w, s, who.iter().copied()) }

/// What holding a legal status would be worth to a person, in coins a day (what it would let them do or spare
/// them paying, by `direct_impact` with and without). REAL.
pub fn status_value(w: &World, p: PersonId, status: &str) -> f32 { impact::status_value(w, p, status) }

// ------------------------------------------------------------ statuses

/// Give or take a legal status by name (registering the name if new). True if anything changed. REAL.
pub fn set_status(w: &mut World, p: PersonId, name: &str, on: bool) -> bool {
    if p.ix() >= w.persons.len() { return false; }
    let Some(ix) = (if on { w.status_ix_or_add(name) } else { w.status_ix(name) }) else { return false };
    if w.persons[p.ix()].has_status(ix) == on { return false; }
    let day = w.day();
    let per = &mut w.persons[p.ix()];
    per.set_status(ix, on);
    per.fiscal.status_since.retain(|(i, _)| *i as usize != ix);
    if on { per.fiscal.status_since.push((ix as u8, day)); }
    true
}

/// The cheapest status on sale to `p` that would make `act` lawful for them, if the act is forbidden to them as
/// they stand. For decisions where a person knows what they mean to do and reckons the fee into it (taking up a
/// trade, building). REAL.
pub fn licence_for(w: &mut World, p: PersonId, act: &Act) -> Option<Licence> { status::licence_for(w, p, act) }
/// `p` pays the fee and holds the status. False (and nothing paid) if the household cannot find the coin. REAL.
pub fn buy_licence(w: &mut World, p: PersonId, l: &Licence) -> bool { status::buy_licence(w, p, l) }

/// Statuses waiting on the player to confer. REAL.
pub fn pending_appointments(w: &World) -> &[PendingAppointment] { &w.law.pending }
/// The player confers a status that is theirs to give. Returns how many were appointed. REAL.
pub fn resolve_appointment(w: &mut World, statute: StatuteId, clause: usize, people: &[PersonId]) -> Result<u32, String> { status::resolve_appointment(w, statute, clause, people) }

// ------------------------------------------------------------ event rules

/// Something has happened to someone: fire the event rules that listen for it, with them as `subject`. Called by
/// whoever makes it happen: `demography` (Birth, Death, Marriage, ComingOfAge, Immigration), `enforce`
/// (Conviction), `economy` (Hire, Closure), `housing` (Eviction), `gov` (Election). REAL.
pub fn emit(w: &mut World, event: EventKind, subject: PersonId) { emit_about(w, event, Some(subject)) }
/// As `emit`, for events with no one person at their centre (Enactment, Discovery, Calamity). REAL.
pub fn emit_about(w: &mut World, event: EventKind, subject: Option<PersonId>) { events::emit_about(w, event, subject) }

// ------------------------------------------------------------ assessments

/// How far off an official test is likely to be (standard deviation of its error), given what is spent on each
/// examination and how good the town is at keeping records (`Capability::Records`). REAL.
pub fn error_sd(w: &World, cost: f32) -> f32 {
    (0.34 - 0.03 * cost.max(0.0)).clamp(0.07, 0.34) / (1.0 + 0.25 * w.codex.level(crate::codex::Capability::Records) as f32)
}

// ------------------------------------------------------------ time

/// Morning (called by the engine after `demography`): open the day's books; clear yesterday's per-statute tallies;
/// status gains and losses; the mint; transfers; assessments (clerks examine whoever is due: see
/// `sim/legacy/assess.rs`); on the first day of the week, audits, the choice to hide income, and the weekly levies
/// (wealth, land value, building value, head, vacancy, nuisance - reckoned per owner from `Holdings`, never by
/// walking all parcels per person). A day's work over people is allowed here; nothing per slot.
/// REAL.
pub fn start_of_day(w: &mut World) {
    index::ensure(w);
    enact::lapses(w);
    w.law.books_day = w.day();
    for s in w.statutes.iter_mut() {
        s.stats.today_offences = 0;
        s.stats.today_refrained = 0;
    }
    fiscal::fold_day(w);
    debt::fold_day(w);
    status::daily(w);
    fiscal::run_mint(w);
    if w.weekday() == 0 { fiscal::weekly(w); }
    debt::planned(w);
    debt::service(w, DebtService::First);
    fiscal::pay_transfers(w);
    debt::service(w, DebtService::Last);
    assess::daily(w);
}

/// Every slot: event rules with a schedule fire at their own hour. Must cost nothing when none is due (keep the
/// next due slot). REAL.
pub fn on_slot(w: &mut World) { events::on_slot(w) }

/// Night: fold today's offence / compliance counts into each statute's flout rate, and refresh its approval from
/// people's opinions. REAL (as v1).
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
        if sums[i].1 > 0 { s.stats.approval = (sums[i].0 / sums[i].1 as f32).clamp(-1.0, 1.0); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn the_treasury_doors_move_coin_and_keep_books() {
        let (mut w, t) = tiny_world();
        let before = w.coin();
        let h = w.person(t.tenant).household;
        let had = w.household(h).money;
        let paid = treasury_pay(&mut w, TOWN, Owner::Household(h), 30.0, None);
        assert_eq!(paid, 30.0);
        assert_eq!(w.household(h).money, had + 30.0);
        assert_eq!(w.polity.jur(TOWN).spending_today, 30.0);
        let got = treasury_collect(&mut w, TOWN, Owner::Household(h), 1e9, None);
        assert_eq!(got, had + 30.0); // only what they have
        assert!((w.coin() - before).abs() < 1e-3);
        // A treasury cannot pay what it has not got.
        let all = w.polity.jur(TOWN).treasury;
        assert_eq!(treasury_pay(&mut w, TOWN, Owner::Household(h), all + 50.0, None), all);
    }

    #[test]
    fn income_reaches_a_household_through_one_door() {
        let (mut w, t) = tiny_world();
        let before = w.coin();
        let firm = Owner::Firm(t.works);
        let till = w.purse(firm);
        let net = pay_income(&mut w, firm, t.tenant, 5.0, IncomeKind::Wage);
        assert_eq!(net, 5.0);
        assert_eq!(w.person(t.tenant).income.wage, 5.0);
        assert_eq!(w.purse(firm), till - 5.0);
        assert!((w.coin() - before).abs() < 1e-3);
    }

    #[test]
    fn statutes_enter_and_leave_the_book() {
        let (mut w, t) = tiny_world();
        let good = a_consumable(&w);
        let when = format!("good == \"{}\"", w.codex.good(good).name);
        let id = enact(&mut w, ban(Action::Consume, &when, 5.0), "decree");
        assert!(w.statute(id).unwrap().is_active());
        assert!(applies_at(&w, id, t.hall_place));
        assert!(subject_to(&w, t.tenant, TOWN));
        let again = enact(&mut w, ban(Action::Protest, "true", 1.0), "decree");
        assert_ne!(id, again);
        strike(&mut w, again, Some(0), "the court");
        assert!(!w.statute(again).unwrap().clause_binds(0));
        assert!(repeal(&mut w, id, "decree") && !repeal(&mut w, id, "decree"));
        assert!(!applies_at(&w, id, t.hall_place));
    }

    #[test]
    fn zoning_binds_building_through_the_cache() {
        let (mut w, t) = tiny_world();
        let house = w.codex.landmarks.house;
        assert!(may_build(&w, t.vacant_parcel, house, 1, 1).is_ok());
        w.parcel_mut(t.vacant_parcel).zone = ZoneRules { max_storeys: Some(1), by: Some((StatuteId(7), 2)), ..Default::default() };
        assert_eq!(may_build(&w, t.vacant_parcel, house, 2, 1), Err((StatuteId(7), 2)));
        assert!(may_build(&w, t.vacant_parcel, house, 1, 1).is_ok());
    }

    #[test]
    fn statuses_are_set_by_name() {
        let (mut w, t) = tiny_world();
        assert!(set_status(&mut w, t.tenant, "licensed", true));
        assert!(!set_status(&mut w, t.tenant, "licensed", true));
        assert!(crate::scope::person_bool(&w, "has(\"licensed\")", t.tenant, false));
        assert!(set_status(&mut w, t.tenant, "licensed", false));
        assert!(!set_status(&mut w, t.tenant, "never_heard_of", false));
        assert!(error_sd(&w, 0.5) > error_sd(&w, 5.0));
    }
}
