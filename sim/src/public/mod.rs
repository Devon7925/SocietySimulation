//! Public things: agencies, works and their upkeep, hazards, and what people
//! pay toward a common thing of their own accord.
//!
//! STATUS: contract and skeleton. Bodies marked REAL already work; bodies
//! marked STUB do the least that is safe. This module is new in v2; the
//! nearest v1 code is the public firms in `sim/legacy/economy/property.rs`
//! and the works crews in `sim/legacy/economy/firms.rs`.
//!
//! What this module owns
//! ---------------------
//!  * `Polity::agencies` - the record of each agency and its mandate (`found_agency`, `dissolve_agency`). The
//!    firm behind an agency is `economy`'s like any firm: this module decides what the agency is *for* each
//!    morning (which lines it should run, what it should buy, build, hand out, lend), `economy` does the hiring,
//!    paying, making and selling.
//!  * `World::public`: what every place is served by (`effect_at`), hazards in progress, subscriptions.
//!
//! How the pieces meet
//! -------------------
//!  * **Budgets.** Each morning an agency's till is topped up from its jurisdiction's treasury, up to its
//!    `budget` (`law::treasury_pay`; what could not be granted is a `law::treasury_shortfall`). From then on it
//!    pays its way like any firm; staff it cannot pay leave of their own accord (`economy`).
//!  * **Works.** A building of class `Infra` serves everyone within its type's `reach` (0 = the whole town)
//!    with its type's `serves` effects, scaled by its condition, whoever paid for it. `effect_at` is the one
//!    reading everyone uses: `enforce` for `Watch` and `Candour`, `economy` for `Bounty` and `Keeping`,
//!    `housing` and `life` for `Amenity`, `demography` for `Contagion`; `shield_at` for hazards. Recipes'
//!    `nuisance` effects count the same way around the firms that work them, while they are worked.
//!    The cache is rebuilt each morning (`rebuild_reach`), not per reading.
//!  * **Upkeep.** Works decay like any building (`housing` wears them nightly). An agency with an `upkeep` task
//!    spends what `housing::upkeep_cost` says (materials through `economy::procure`, hours from its staff) and
//!    calls `housing::repair`. So does a subscription fund.
//!  * **Subscriptions.** A household or firm may pay toward a work it does not own. Each decides by what the work
//!    is worth to *them* (what `effect_at` would be with and without it, through their own wellbeing) and, as far
//!    as they care for neighbours (`Pref::Community`), to others - so private provision of a common thing falls
//!    short by however much the town free-rides. Nothing here may say that it must, or by how much.
//!  * **Hazards** strike by the codex's seasons and chances (one roll a day per hazard from `World::rng`). What a
//!    strike does it does through the other modules' doors: `housing::damage` (ruin), `life::dose` (sickness,
//!    derangement), `economy::take_stock` / `take_firm_stock` (spoiled or carried off), `World::sink(..,
//!    Door::Loss)` (coin carried off), `demography::die`, a cut to the yields `economy` reads from
//!    `blight_at`. What blunts it is `shield_at` (works, known techs) and, for an incursion, the might the town
//!    can field (`enforce::force_of`). `law::emit_about(Calamity)` when one strikes.
use crate::codex::{Effect, HazardId};
use crate::polity::Agency;
use crate::statute::{AgencyDef, Pricing, Task};
use crate::types::*;
use serde::{Deserialize, Serialize};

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
    /// 0..=1: the share of what is exposed that it harms, after whatever blunted it.
    pub severity: f32,
}

/// Coin someone pays, of their own accord, toward the upkeep of a work they do not own.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Subscription {
    pub by: Owner,
    pub building: BuildingId,
    pub per_day: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PublicState {
    /// For each place (by `PlaceId`): the product of every factor of each kind that reaches it. Missing = 1.0.
    pub reach: Vec<[f32; N_PLACE_EFFECTS]>,
    /// For each place and hazard that anything shields: (place, hazard, factor). Sparse.
    pub shields: Vec<(PlaceId, HazardId, f32)>,
    /// Hazards in progress.
    pub strikes: Vec<Strike>,
    pub subscriptions: Vec<Subscription>,
    /// Coin paid in toward each work and not yet spent on it.
    pub funds: Vec<(BuildingId, f32)>,
}

// ------------------------------------------------------------ agencies

/// Create an agency of `jur` with this mandate, or replace the mandate of the one already bearing the name.
/// Called by `law::enact` for `Agency`, `Unit`, `Clerks`, `PublicWorks` and `Research` clauses (each turned into
/// an `AgencyDef` first) and by `worldgen` for the founding institutions. Founds the firm
/// (`economy::found_firm`, `FirmKind::Agency(jur)`), records the agency, and sets what it wants in hands
/// (`Firm::wanted` in the craft its tasks need; `Firm::wage` from `def.wage` or the going wage); it has no
/// premises until it is given or leases some (an agency that enforces or clerks works from the landmark
/// watch-house or hall where the jurisdiction owns one). Returns the firm. REAL (the firm and the record; wanted
/// hands in common labour).
pub fn found_agency(w: &mut World, jur: JurId, def: &AgencyDef, source: Option<StatuteId>) -> FirmId {
    if let Some(a) = w.polity.agencies.iter_mut().find(|a| !a.dissolved && a.jur == jur && a.def.name.eq_ignore_ascii_case(def.name.trim())) {
        a.def = def.clone();
        let firm = a.firm;
        apply_staffing(w, firm, def);
        return firm;
    }
    let firm = crate::economy::found_firm(w, def.name.trim(), FirmKind::Agency(jur), Vec::new(), None);
    w.polity.agencies.push(Agency { firm, jur, def: def.clone(), dissolved: false, created_by: source });
    apply_staffing(w, firm, def);
    firm
}
fn apply_staffing(w: &mut World, firm: FirmId, def: &AgencyDef) {
    let common = w.codex.common;
    let wage = if def.wage > 0.0 { def.wage } else { w.stats.median_wage.max(w.codex.base_wage) };
    let f = &mut w.firms[firm.ix()];
    let short = (def.staff as usize).saturating_sub(f.staff.len()) as u16;
    f.wanted.retain(|(s, _)| *s != common);
    if short > 0 { f.wanted.push((common, short)); }
    f.set_wage(common, wage);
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

/// The office holder who directs an agency (its `head`), if the office exists and is filled by a townsperson.
pub fn head_of(w: &World, firm: FirmId) -> Option<PersonId> {
    let a = w.polity.agency_of(firm)?;
    if a.def.head.trim().is_empty() { return None; }
    let o = w.polity.office_by_name(a.jur, &a.def.head)?;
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
/// shielding works in reach and anything known town-wide (`TechGrant::Shield`). REAL (reads the cache).
pub fn shield_at(w: &World, place: PlaceId, hazard: HazardId) -> f32 {
    w.public.shields.iter().filter(|(p, h, _)| *p == place && *h == hazard).map(|(_, _, f)| *f).product()
}

/// Recompute what reaches every place: walk the standing `Infra` buildings (scaled by condition) and the lines
/// being worked with a `nuisance`, and for each mark the places within reach; then fold in `research`'s standing
/// effects. Called each morning and after a work is built or falls. May walk buildings x places-in-reach.
/// STUB: fills the cache with what the town knows town-wide and nothing local.
pub fn rebuild_reach(w: &mut World) {
    let mut base = [1.0f32; N_PLACE_EFFECTS];
    for e in crate::research::standing_effects(w) { if let Some((k, f)) = PlaceEffect::of(&e) { base[k as usize] *= f; } }
    w.public.reach = vec![base; w.places.len()];
    w.public.shields.clear();
}

/// How hard a blight in progress cuts the yield of land-work drawing on a resource at a parcel (1.0 = not at
/// all). `economy` multiplies it into such recipes' output. STUB: 1.0.
pub fn blight_at(_w: &World, _parcel: ParcelId, _res: ResourceId) -> f32 { 1.0 }

/// Is a place overrun just now (an inundation in progress there)? Nobody works or lodges there, and `life` does
/// not send people through it. STUB: no.
pub fn overrun(_w: &World, _place: PlaceId) -> bool { false }

/// Hazards in progress. REAL.
pub fn strikes(w: &World) -> &[Strike] { &w.public.strikes }

// ------------------------------------------------------------ subscriptions

/// What a work is worth to one household a day, in coins: what its `serves` effects do for them where they live
/// and work, by their own wellbeing, plus - as far as they care for neighbours - a share of what it does for
/// those. What they would pay toward it of their own accord is this, less what they reckon others will pay
/// anyway. STUB: 0.
pub fn worth_to(_w: &World, _h: HouseholdId, _building: BuildingId) -> f32 { 0.0 }

/// Start, change or stop (0) what someone pays a day toward a work. The coin is taken each morning into the
/// work's fund and spent on its upkeep. REAL (the record).
pub fn subscribe(w: &mut World, by: Owner, building: BuildingId, per_day: f32) {
    w.public.subscriptions.retain(|s| !(s.by == by && s.building == building));
    if per_day > 0.0 && building.ix() < w.buildings.len() { w.public.subscriptions.push(Subscription { by, building, per_day }); }
}

// ------------------------------------------------------------ time

/// Morning (after `law`, before `economy`): agencies are funded (see the module comment) and set about their
/// mandates for the day (lines to run, stocks to buy, hand-outs, building, lending; an agency's manager, like
/// any official, may be bought: `enforce::offer_bribe` where it lets a contract or decides who is served);
/// subscriptions are collected and spent; hazards roll and strike, and those in progress do their day's harm;
/// `rebuild_reach`. STUB: funds the agencies and rebuilds the reach.
pub fn start_of_day(w: &mut World) {
    // Bounded by the number of agencies.
    for i in 0..w.polity.agencies.len() {
        let a = &w.polity.agencies[i];
        if a.dissolved || a.def.budget <= 0.0 { continue; }
        let (firm, jur, budget, source) = (a.firm, a.jur, a.def.budget, a.created_by);
        let want = (budget - w.purse(Owner::Firm(firm))).max(0.0);
        if want <= 0.0 { continue; }
        let paid = crate::law::treasury_pay(w, jur, Owner::Firm(firm), want, source);
        w.firms[firm.ix()].today.grant += paid;
        if paid + 1e-3 < want { crate::law::treasury_shortfall(w, jur, want - paid); }
    }
    rebuild_reach(w);
}

/// The day's close: hazards that have run their course end. STUB: ends them.
pub fn end_of_day(w: &mut World) {
    let day = w.day();
    w.public.strikes.retain(|s| s.until > day);
}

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
        assert!(w.firm(firm).is_agency() && w.firm(firm).wants(w.codex.common) == 2);
        assert_eq!(found_agency(&mut w, TOWN, &AgencyDef { staff: 3, ..def.clone() }, None), firm); // replaced by name
        assert_eq!(w.polity.agency_of(firm).unwrap().def.staff, 3);
        assert!(head_of(&w, firm).is_none()); // the player holds that office, and is nobody in town
        start_of_day(&mut w);
        assert_eq!(w.purse(Owner::Firm(firm)), 12.0);
        start_of_day(&mut w);
        assert_eq!(w.purse(Owner::Firm(firm)), 12.0); // topped up, not piled up
        assert!(dissolve_agency(&mut w, "wardens") && !dissolve_agency(&mut w, "wardens"));
        assert!(!w.firm(firm).open && w.purse(Owner::Firm(firm)) == 0.0);
        assert!((w.coin() - before).abs() < 1e-3);
        // The founding agency is still there.
        assert!(w.polity.agency_of(t.agency).is_some());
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
