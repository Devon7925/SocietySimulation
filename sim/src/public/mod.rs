//! Public things: agencies, works and their upkeep, hazards, and what people
//! pay toward a common thing of their own accord.
//!
//! STATUS: written. Files: `reach` (what reaches each place: works, nuisance, stocks held against a hazard, the
//! town's discoveries; the cache everything reads), `hazards` (strikes and the harm each kind does), `agencies`
//! (each agency's day under its mandate), `subscribe` (what a work is worth to whom, and what they pay toward it),
//! `harness` (a synthetic town built from a generated codex, for measuring what hazards cost and what shields save).
//!
//! What this module owns
//! ---------------------
//!  * `Polity::agencies` - the record of each agency and its mandate (`found_agency`, `dissolve_agency`). The
//!    firm behind an agency is `economy`'s like any firm: this module decides what the agency is *for* each
//!    morning (which lines it should run, what it should buy, build, hand out, lend), `economy` does the hiring,
//!    paying, making and selling.
//!  * `World::public`: what every place is served by (`effect_at`), hazards in progress, subscriptions.
//!  * `Felt::stricken`: what a hazard did to someone today, coin-equivalent, for `life` to fold.
//!
//! How the pieces meet
//! -------------------
//!  * **Budgets.** Each morning an agency's till is topped up from its jurisdiction's treasury, up to its
//!    `budget` (`law::treasury_pay`; what could not be granted is a `law::treasury_shortfall`); an agency with
//!    staff and a budget of 0 is topped up to its payroll instead (`agencies::allotment`). From then on it
//!    pays its way like any firm; staff it cannot pay leave of their own accord (`economy`).
//!  * **Works.** A building of class `Infra` serves everyone within its type's `reach` (0 = the whole town)
//!    with its type's `serves` effects, scaled by its condition, whoever paid for it. `effect_at` is the one
//!    reading everyone uses: `enforce` for `Watch` and `Candour`, `economy` for `Bounty` and `Keeping`,
//!    `housing` and `life` for `Amenity`, `demography` for `Contagion`; `shield_at` for hazards. Recipes'
//!    `nuisance` effects count the same way around the firms that work them, while they are worked.
//!    The cache is rebuilt each morning (`rebuild_reach`), not per reading.
//!  * **Upkeep.** Works decay like any building (`housing` wears them nightly). An agency with an `upkeep` task
//!    spends what `housing::upkeep_cost` says (materials through `economy::procure`, hours as gigs) through
//!    `housing::commission_upkeep`, which repairs what is worked. So does a subscription fund.
//!  * **Subscriptions.** A household or firm may pay toward a work it does not own. Each decides by what the work
//!    is worth to *them* (what it averts and adds where they live and work, by their own reckoning) and, as far
//!    as they care for neighbours (`Pref::Community`, `decide::regard`), to others - and by what one more coin of
//!    theirs buys, when the work's upkeep is shared by everyone who pays. So private provision of a common thing
//!    falls short by however much the town free-rides. Nothing here says that it must, or by how much.
//!  * **Hazards** strike by the codex's seasons and chances (one roll a day per hazard from `World::rng`). What a
//!    strike does it does through the other modules' doors: `housing::damage` (ruin), `life::dose` (sickness,
//!    derangement), `economy::take_stock` / `take_firm_stock` (spoiled or carried off), `World::sink(..,
//!    Door::Loss)` (coin carried off), `demography::die`, a cut to the yields `economy` reads from
//!    `blight_at`. What blunts it is `shield_at` (works, known techs, stocks the state holds against it), a
//!    household's own stock of what blunts it, and, for an incursion, the might the town can field
//!    (`enforce::force_of`, townspeople and their arms). `law::emit_about(Calamity)` when one strikes.
use crate::codex::{Effect, HazardId};
use crate::polity::Agency;
use crate::statute::{AgencyDef, Pricing, Task};
use crate::types::*;
use serde::{Deserialize, Serialize};

mod agencies;
pub mod harness;
mod hazards;
mod monetary;
mod reach;
mod subscribe;

pub use agencies::{agency_loan_terms, allotment};
pub use monetary::{policy_rate, Policy};
pub use hazards::{exposure, strike_rate, Harm};
pub use reach::NUISANCE_REACH;
pub use subscribe::{own_worth, works_reaching};

/// The things a place can be served (or troubled) by, from works in reach and from what is made nearby.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(usize)]
pub enum PlaceEffect {
    /// Offences here are noticed at this multiple of the usual chance.
    Watch = 0,
    /// Courts and assessments here err at this multiple of their usual error.
    Candour,
    /// Land-work here yields this multiple.
    Bounty,
    /// Stocks kept here perish at this multiple of their usual rate.
    Keeping,
    /// How pleasant it is to live here, as a multiple.
    Amenity,
    /// Sickness passes between people here at this multiple.
    Contagion,
}
pub const N_PLACE_EFFECTS: usize = 6;
impl PlaceEffect {
    /// The place effect a codex effect is, and its factor, if it is one that works on places.
    pub fn of(e: &Effect) -> Option<(PlaceEffect, f32)> {
        match *e {
            Effect::Watch { factor } => Some((PlaceEffect::Watch, factor)),
            Effect::Candour { factor } => Some((PlaceEffect::Candour, factor)),
            Effect::Bounty { factor } => Some((PlaceEffect::Bounty, factor)),
            Effect::Keeping { factor } => Some((PlaceEffect::Keeping, factor)),
            Effect::Amenity { factor } => Some((PlaceEffect::Amenity, factor)),
            Effect::Contagion { factor } => Some((PlaceEffect::Contagion, factor)),
            _ => None,
        }
    }
}

/// A hazard in progress.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Strike {
    pub hazard: HazardId,
    pub began: i32,
    /// The last day it lasts.
    pub until: i32,
    /// Where it fell hardest, and how far it reaches in tiles (0 = the whole town).
    pub centre: (i32, i32),
    pub reach: u16,
    /// 0..=1: the share of what is exposed that it harms, before whatever blunts it where it falls (`shield_at`,
    /// a household's own stocks, the town's might).
    pub severity: f32,
}

/// Coin someone pays, of their own accord, toward the upkeep of a work they do not own.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Subscription {
    pub by: Owner,
    pub building: BuildingId,
    pub per_day: f32,
}

/// Someone sick with a hazard's sickness, and passing it on, until the end of `until`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sick {
    pub person: PersonId,
    pub hazard: HazardId,
    pub until: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PublicState {
    /// For each place (by `PlaceId`): the product of every factor of each kind that reaches it. Missing = 1.0.
    pub reach: Vec<[f32; N_PLACE_EFFECTS]>,
    /// For each place and hazard: the multiple by which harm from it is cut there, `shield[place * hazards + hazard]`.
    /// Missing = 1.0.
    pub shield: Vec<f32>,
    /// How many hazards each place's row of `shield` holds (the codex's count when it was built).
    pub n_hazards: usize,
    /// Places overrun just now (by `PlaceId`).
    pub flooded: Vec<bool>,
    /// Hazards in progress.
    pub strikes: Vec<Strike>,
    pub subscriptions: Vec<Subscription>,
    /// Coin paid in toward each work and not yet spent on it.
    pub funds: Vec<(BuildingId, f32)>,
    // public:
    /// Those sick just now with a hazard's sickness.
    pub sick: Vec<Sick>,
    /// What each hazard has done since the founding, by `HazardId`.
    pub harm: Vec<Harm>,
    /// The firm that holds and spends what is subscribed toward each work no agency keeps up.
    pub fund_firms: Vec<(BuildingId, FirmId)>,
    /// What each work is worth a day to everyone it reaches together, as last reckoned (work, coins a day, day).
    pub worth: Vec<(BuildingId, f32, i32)>,
    /// Coins the state's stocks of what blunts a hazard cover, by jurisdiction: (jur, hazard, factor). Rebuilt daily.
    pub stocks: Vec<(JurId, HazardId, f32)>,
    /// Central banks' policies (`Task::Policy`).
    #[serde(default)]
    pub policies: Vec<Policy>,
}

// ------------------------------------------------------------ agencies

/// Create an agency of `jur` with this mandate, or replace the mandate of the one already bearing the name.
/// Called by `law::enact` for `Agency`, `Unit`, `Clerks`, `PublicWorks` and `Research` clauses (each turned into
/// an `AgencyDef` first) and by `worldgen` for the founding institutions. Founds the firm
/// (`economy::found_firm`, `FirmKind::Agency(jur)`), records the agency, and sets what it wants in hands
/// (`Firm::wanted` in the crafts its tasks need - a recipe's crafts to operate it, the builder's craft for upkeep
/// and building, common labour for the rest; `Firm::wage` from `def.wage` or the going wage); it has no
/// premises until it is given or leases some (an agency that enforces or clerks works from the landmark
/// watch-house or hall where the jurisdiction owns one). Returns the firm. REAL.
pub fn found_agency(w: &mut World, jur: JurId, def: &AgencyDef, source: Option<StatuteId>) -> FirmId {
    if let Some(a) = w.polity.agencies.iter_mut().find(|a| !a.dissolved && a.jur == jur && a.def.name.eq_ignore_ascii_case(def.name.trim())) {
        a.def = def.clone();
        let firm = a.firm;
        agencies::apply_staffing(w, firm, def);
        return firm;
    }
    let firm = crate::economy::found_firm(w, def.name.trim(), FirmKind::Agency(jur), Vec::new(), None);
    w.polity.agencies.push(Agency { firm, jur, def: def.clone(), dissolved: false, created_by: source });
    agencies::apply_staffing(w, firm, def);
    agencies::seat(w, firm, jur, def);
    firm
}

/// Make a firm already taken into public ownership an agency of `jur` with this mandate: it keeps its name, staff,
/// engagements, premises, lines, stock and till, is recorded as an agency (`Polity::agencies`), and from the next
/// morning is funded (`allotment`) and sets about its tasks like any other. If it is not yet owned by `jur` it is
/// made so (`economy::set_owners`, no coin moves: compensation is the caller's). If it is already an agency, its
/// mandate is replaced. A `def.staff` of 0 is read as "the hands it has". Called by `law` when a statute hands a
/// firm to the state. Returns false for a closed or unknown firm. REAL.
pub fn adopt_firm(w: &mut World, jur: JurId, firm: FirmId, def: &AgencyDef, source: Option<StatuteId>) -> bool {
    if !w.firms.get(firm.ix()).is_some_and(|f| f.open) || jur.ix() >= w.polity.jurisdictions.len() { return false; }
    let mut def = def.clone();
    if def.name.trim().is_empty() { def.name = w.firms[firm.ix()].name.clone(); }
    if def.staff == 0 { def.staff = w.firms[firm.ix()].staff.len() as u32; }
    if w.firms[firm.ix()].kind != FirmKind::Agency(jur) { crate::economy::set_owners(w, firm, FirmKind::Agency(jur), Vec::new()); }
    match w.polity.agencies.iter_mut().find(|a| !a.dissolved && a.firm == firm) {
        Some(a) => { a.jur = jur; a.def = def.clone(); if source.is_some() { a.created_by = source; } }
        None => w.polity.agencies.push(Agency { firm, jur, def: def.clone(), dissolved: false, created_by: source }),
    }
    agencies::apply_staffing(w, firm, &def);
    if w.firms[firm.ix()].sites.is_empty() { agencies::seat(w, firm, jur, &def); }
    true
}

/// The mandate a firm taken by the state carries on with unless told otherwise: run the lines it runs, priced as
/// any firm would, with the hands it has, its payroll funded. Bounded by its lines.
pub fn mandate_of(w: &World, firm: FirmId) -> AgencyDef {
    let f = &w.firms[firm.ix()];
    let mut recipes: Vec<String> = Vec::new();
    for l in &f.lines { let n = w.codex.recipe(l.recipe).name.clone(); if !recipes.contains(&n) { recipes.push(n); } }
    let tasks = if recipes.is_empty() { Vec::new() } else { vec![Task::Operate { recipes, pricing: Pricing::Market }] };
    AgencyDef { name: f.name.clone(), tasks, budget: 0.0, staff: f.staff.len() as u32, wage: 0.0, head: String::new(), eligibility: "is_adult".into() }
}

/// Dissolve an agency by name: its record is closed and its firm shut (`economy::close_firm`; its staff are let
/// go, what it held returns to its jurisdiction). True if one was found. Called by `law` (repeal, `Abolish`). REAL.
pub fn dissolve_agency(w: &mut World, name: &str) -> bool {
    let Some(i) = w.polity.agencies.iter().position(|a| !a.dissolved && a.def.name.eq_ignore_ascii_case(name.trim())) else { return false };
    w.polity.agencies[i].dissolved = true;
    let (firm, jur) = (w.polity.agencies[i].firm, w.polity.agencies[i].jur);
    let left = w.purse(Owner::Firm(firm));
    w.transfer(Owner::Firm(firm), Owner::State(jur), left);
    crate::economy::close_firm(w, firm, "dissolved");
    true
}

/// On what terms an agency sells a good, if its mandate says (an `operate` task whose recipes yield it). `economy`
/// asks before pricing anything an agency sells: `Free` and `Set` are not the manager's to change; `Cost` means
/// price to cover; `Market` (or None: no mandate about it) means price as any firm would. REAL.
pub fn pricing_of(w: &World, firm: FirmId, good: GoodId) -> Option<Pricing> {
    let a = w.polity.agency_of(firm)?;
    a.def.tasks.iter().find_map(|t| match t {
        Task::Operate { recipes, pricing } if recipes.iter().any(|r| w.codex.recipe_named(r).is_some_and(|id| w.codex.recipe(id).outputs.iter().any(|(g, _)| *g == good))) => Some(pricing.clone()),
        _ => None,
    })
}

/// The office holder who directs an agency (its `head`), if the office exists and is filled by a townsperson. Once
/// the office named is abolished, whoever holds command in its stead (`Polity::commanding_office`).
pub fn head_of(w: &World, firm: FirmId) -> Option<PersonId> {
    let a = w.polity.agency_of(firm)?;
    let o = w.polity.commanding_office(a.jur, &a.def.head)?;
    match w.polity.office(o).holder { Some(crate::polity::Actor::Person(p)) => Some(p), _ => None }
}

// ------------------------------------------------------------ what a place is served by

/// The multiple of one kind that reaches a place just now: from works in reach that are kept up, from what is
/// made nearby, and from what the town knows (`research`'s standing effects). 1.0 where nothing reaches. Reads a
/// cache: cheap enough to call for every sale, sleep or offence. REAL (reads the cache; `rebuild_reach` fills it).
pub fn effect_at(w: &World, place: PlaceId, kind: PlaceEffect) -> f32 {
    w.public.reach.get(place.ix()).map(|r| r[kind as usize]).filter(|f| *f > 0.0).unwrap_or(1.0)
}

/// The multiple by which harm from a hazard is cut at a place (1.0 = not at all; 0.3 = seven tenths averted):
/// shielding works in reach, anything known town-wide (`TechGrant::Shield`), and stocks the state holds against
/// it. O(1): reads the cache.
pub fn shield_at(w: &World, place: PlaceId, hazard: HazardId) -> f32 {
    let n = w.public.n_hazards;
    if hazard.ix() >= n { return 1.0; }
    w.public.shield.get(place.ix() * n + hazard.ix()).copied().filter(|f| *f > 0.0).unwrap_or(1.0)
}

/// Recompute what reaches every place: walk the standing `Infra` buildings (scaled by condition) and the lines
/// being worked with a `nuisance`, and for each mark the places within reach; fold in `research`'s standing
/// effects and shields, and the stocks agencies hold against hazards; mark the places overrun by an inundation in
/// progress. Called each morning and after a work is built or falls. Walks buildings and firms once, and for each
/// work the places within its reach (found through a coarse grid).
pub fn rebuild_reach(w: &mut World) { reach::rebuild(w) }

/// How hard a blight in progress cuts the yield of land-work drawing on a resource at a parcel (1.0 = not at
/// all). `economy` multiplies it into such recipes' output. Bounded by the strikes in progress.
pub fn blight_at(w: &World, parcel: ParcelId, res: ResourceId) -> f32 { hazards::blight_at(w, parcel, res) }

/// Is a place overrun just now (an inundation in progress there)? Nobody works or lodges there, and `life` does
/// not send people through it. O(1).
pub fn overrun(w: &World, place: PlaceId) -> bool { w.public.flooded.get(place.ix()).copied().unwrap_or(false) }

/// Hazards in progress. REAL.
pub fn strikes(w: &World) -> &[Strike] { &w.public.strikes }

/// Is this person sick just now with a hazard's sickness (and passing it on)? Bounded by those sick.
pub fn is_sick(w: &World, p: PersonId) -> bool { w.public.sick.iter().any(|s| s.person == p) }

// ------------------------------------------------------------ subscriptions

/// What a work is worth to one household a day, in coins: what its `serves` effects do for them where they live
/// and work, by their own reckoning (`own_worth`), plus - as far as they care for neighbours - a share of what it
/// does for those (the town's total as last reckoned, weighed by their regard for strangers, and their friends'
/// part by their regard for those). What they would pay toward it of their own accord follows from this and from
/// how little one more coin of theirs buys when everyone in reach shares the work (`subscribe`'s weekly round).
pub fn worth_to(w: &World, h: HouseholdId, building: BuildingId) -> f32 { subscribe::worth_to(w, h, building) }

/// Start, change or stop (0) what someone pays a day toward a work. The coin is taken each morning into the
/// work's fund and spent on its upkeep. REAL (the record).
pub fn subscribe(w: &mut World, by: Owner, building: BuildingId, per_day: f32) {
    w.public.subscriptions.retain(|s| !(s.by == by && s.building == building));
    if per_day > 0.0 && building.ix() < w.buildings.len() { w.public.subscriptions.push(Subscription { by, building, per_day }); }
}

/// What is paid a day toward a work by subscription, all together.
pub fn subscribed(w: &World, building: BuildingId) -> f32 { w.public.subscriptions.iter().filter(|s| s.building == building).map(|s| s.per_day).sum() }

// ------------------------------------------------------------ time

/// Morning (after `law`, before `economy`): agencies are funded (see the module comment) and set about their
/// mandates for the day (lines to run, stocks to buy, hand-outs, building, upkeep, lending); subscriptions are
/// collected and spent; what reaches each place is reckoned (`rebuild_reach`); hazards roll and strike, and those
/// in progress do their day's harm; weekly, households and firms weigh what they pay toward the works around them.
pub fn start_of_day(w: &mut World) {
    // Bounded by the number of agencies.
    for i in 0..w.polity.agencies.len() {
        let a = &w.polity.agencies[i];
        if a.dissolved { continue; }
        // A hand gone (retired, dead, left town, gone to other work) is sought again: the mandate's complement stands.
        if w.firms.get(a.firm.ix()).is_some_and(|f| f.open && (f.staff.len() as u32) < a.def.staff) { let (firm, def) = (a.firm, a.def.clone()); agencies::apply_staffing(w, firm, &def); }
        let a = &w.polity.agencies[i];
        let budget = agencies::allotment(w, a.firm, &a.def);
        if budget <= 0.0 { continue; }
        let (firm, jur, source) = (a.firm, a.jur, a.created_by);
        let want = (budget - w.purse(Owner::Firm(firm))).max(0.0);
        if want <= 0.0 { continue; }
        let paid = crate::law::treasury_pay(w, jur, Owner::Firm(firm), want, source);
        w.firms[firm.ix()].today.grant += paid;
        if paid + 1e-3 < want { crate::law::treasury_shortfall(w, jur, want - paid); }
    }
    rebuild_reach(w);
    hazards::morning(w);
    agencies::morning(w);
    // (The money's stance and subscriptions to public works are decisions not yet rebuilt: inert until their step.)
}

/// What the agencies of `jur` will ask of its treasury this morning to make up their day's budgets (as
/// `start_of_day` grants them): the first charge on it, which `law` sets aside before paying out benefits. Bounded
/// by the agencies.
pub fn agencies_due(w: &World, jur: JurId) -> f32 {
    w.polity.agencies.iter().filter(|a| !a.dissolved && a.jur == jur).map(|a| (agencies::allotment(w, a.firm, &a.def) - w.purse(Owner::Firm(a.firm))).max(0.0)).sum()
}

/// The day's close: the sick who have run their course are well again; hazards that have run their course end.
pub fn end_of_day(w: &mut World) { hazards::evening(w); }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn an_agency_is_a_firm_with_a_mandate_and_a_budget() {
        let (mut w, t) = tiny_world();
        let before = w.coin();
        let def = AgencyDef { name: "Wardens".into(), tasks: vec![Task::Upkeep { works: vec![] }], budget: 12.0, staff: 2, wage: 0.0, head: "Sovereign".into(), eligibility: "is_adult".into() };
        let firm = found_agency(&mut w, TOWN, &def, None);
        assert!(w.firm(firm).is_agency() && w.firm(firm).wanted.iter().map(|(_, n)| *n).sum::<u16>() == 2);
        assert_eq!(found_agency(&mut w, TOWN, &AgencyDef { staff: 3, ..def.clone() }, None), firm); // replaced by name
        assert_eq!(w.polity.agency_of(firm).unwrap().def.staff, 3);
        assert!(head_of(&w, firm).is_none()); // the player holds that office, and is nobody in town
        start_of_day(&mut w);
        assert!((w.purse(Owner::Firm(firm)) - 12.0).abs() < 12.0); // granted, then spent as it saw fit
        assert!(dissolve_agency(&mut w, "wardens") && !dissolve_agency(&mut w, "wardens"));
        assert!(!w.firm(firm).open && w.purse(Owner::Firm(firm)) == 0.0);
        assert!((w.coin() - before - w.flows.net()).abs() < 1e-2);
        // The founding agency is still there.
        assert!(w.polity.agency_of(t.agency).is_some());
    }

    #[test]
    fn an_agency_with_staff_and_no_budget_is_paid_its_payroll() {
        let (mut w, _) = tiny_world();
        let def = AgencyDef { name: "Clerks".into(), tasks: vec![Task::Clerk], budget: 0.0, staff: 3, wage: 0.0, head: String::new(), eligibility: "is_adult".into() };
        let firm = found_agency(&mut w, TOWN, &def, None);
        let owed = allotment(&w, firm, &def);
        assert!(owed > 0.0, "three hands at the going wage");
        let (a, b) = w.work_hours();
        let going = w.stats.median_wage.max(w.codex.base_wage);
        assert!(owed <= 3.0 * going.max(w.stats.wage.iter().copied().fold(0.0, f32::max)) * (b - a) + 1e-3);
        let before = w.purse(Owner::Firm(firm));
        start_of_day(&mut w);
        assert!(w.firm(firm).today.grant > 0.0 || w.purse(Owner::Firm(firm)) > before, "granted its payroll");
        // No staff and no budget: no grant.
        assert_eq!(allotment(&w, firm, &AgencyDef { staff: 0, ..def }), 0.0);
    }

    #[test]
    fn a_firm_taken_by_the_state_becomes_an_agency_and_keeps_its_hands() {
        let (mut w, t) = tiny_world();
        let firm = t.works;
        assert!(!w.firm(firm).staff.is_empty() && !w.firm(firm).lines.is_empty());
        let staff = w.firm(firm).staff.clone();
        let lines = w.firm(firm).lines.len();
        let def = mandate_of(&w, firm);
        assert!(adopt_firm(&mut w, TOWN, firm, &def, None));
        assert_eq!(w.firm(firm).kind, FirmKind::Agency(TOWN));
        assert!(w.firm(firm).shares.is_empty());
        assert_eq!(w.firm(firm).staff, staff, "its hands stay");
        assert!(staff.iter().all(|p| w.person(*p).jobs.iter().any(|j| j.firm == firm)), "on their engagements");
        assert_eq!(w.firm(firm).lines.len(), lines);
        assert!(w.polity.agency_of(firm).is_some());
        // Adopted again: one record, mandate replaced.
        assert!(adopt_firm(&mut w, TOWN, firm, &AgencyDef { budget: 5.0, ..def.clone() }, None));
        assert_eq!(w.polity.agencies.iter().filter(|a| a.firm == firm && !a.dissolved).count(), 1);
        assert_eq!(w.polity.agency_of(firm).unwrap().def.budget, 5.0);
        // Funded and run like any other agency.
        let before = w.coin();
        start_of_day(&mut w);
        assert!(w.firm(firm).today.grant > 0.0 || w.purse(Owner::Firm(firm)) >= 5.0 - 1e-3, "topped up to its allotment");
        assert!((w.coin() - before - w.flows.net()).abs() < 1e-2);
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }

    #[test]
    fn places_are_served_by_what_reaches_them() {
        let (mut w, t) = tiny_world();
        assert_eq!(effect_at(&w, t.hall_place, PlaceEffect::Amenity), 1.0);
        rebuild_reach(&mut w);
        w.public.reach[t.hall_place.ix()][PlaceEffect::Watch as usize] = 1.5;
        assert_eq!(effect_at(&w, t.hall_place, PlaceEffect::Watch), 1.5);
        assert_eq!(shield_at(&w, t.hall_place, HazardId(0)), 1.0);
        assert_eq!(PlaceEffect::of(&Effect::Keeping { factor: 0.5 }), Some((PlaceEffect::Keeping, 0.5)));
        assert_eq!(PlaceEffect::of(&Effect::Heal { points: 1.0 }), None);
    }
}
