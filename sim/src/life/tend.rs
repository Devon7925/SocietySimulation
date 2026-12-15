//! Tending: work done with one's own hands for one's own household - growing and gathering on ground one may work,
//! and making at home what the larder lacks - by the same recipes the firms work, at a household's pace
//! (`economy::produce::home`). No coin passes and none is needed: the ground is the household's own, the commons, or
//! another's idle ground worked on shares (`decide::CROP_SHARE`), and the inputs are the larder's. It is weighed
//! like any errand, by what it lays by - by the same measure as buying it (`decide::provision_worth`) - for a slot
//! of their time, against wage work, leisure and idleness. The law has its say as the stint begins (`produce`, and
//! `forage` on ground not their own). So too the house's roof: raised or mended with their own hands
//! (`housing::works_for`), its stuff gathered or made like anything else the house lacks.
use super::errands::{self, Errand};
use super::menu;
use super::plan::Ctx;
use crate::codex::{GoodClass, Recipe};
use crate::types::*;
use serde::{Deserialize, Serialize};

/// What a household has settled it could make for itself, looked into with its shopping (`plan::choose`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Tend {
    pub recipe: RecipeId,
    /// The ground it is worked on (land-work), and where one stands to work it.
    pub parcel: Option<ParcelId>,
    pub place: PlaceId,
    /// The good wanted of it, how much more of it the house wants, and what a unit of it laid by is worth (planner units).
    pub good: GoodId,
    pub want: f32,
    pub worth: f32,
}

/// The longest stint of tending (four hours), and how far back from a good the weighing looks for what makes its
/// inputs (the larder short of grain to grind: the grain grown).
const STINT: u32 = 16;
const DEPTH: u32 = 2;
/// Days of eating a house means to hold, beyond a store laid by in season for the lean stretch ahead.
const HOLD_DAYS: f32 = 4.0;
/// The sustenance a stint of tending ends by, with a meal in the house (where `fed` stops counting them fed): they
/// eat before they go on working for later.
const EAT_FIRST: f32 = 40.0;

/// The share of what is grown on a parcel that the grower keeps.
fn kept_share(w: &World, hh: HouseholdId, parcel: Option<ParcelId>) -> f32 {
    match parcel.map(|p| w.parcels[p.ix()].owner) { Some(Owner::Household(h)) if h != hh => 1.0 - crate::decide::CROP_SHARE, Some(Owner::Firm(_)) => 1.0 - crate::decide::CROP_SHARE, _ => 1.0 }
}

/// Where a recipe can be worked by this household: at home, or for land-work, on its own ground holding the
/// resource and the nearest few parcels of ground open to it (`Index::land`). Bounded by its holdings and three.
fn sites(w: &World, c: &Ctx, r: &Recipe, mut f: impl FnMut(Option<ParcelId>, PlaceId)) {
    let Some((res, per)) = r.site else { if let Some(h) = c.home { f(None, h); } return };
    let has = |p: ParcelId| w.parcels[p.ix()].deposit(res) >= per;
    for &p in w.households[c.hh.ix()].holdings.parcels.iter().take(8) {
        if !has(p) { continue; }
        let pc = &w.parcels[p.ix()];
        f(Some(p), pc.building.map(|b| w.buildings[b.ix()].place).unwrap_or_else(|| w.street_of(pc.jur)));
    }
    let from = c.home.unwrap_or(c.loc);
    let mut near: [(i32, ParcelId, PlaceId); 3] = [(i32::MAX, ParcelId(0), PlaceId(0)); 3];
    for &(p, pl) in w.life.index.land.get(res.ix()).map(|v| v.as_slice()).unwrap_or(&[]) {
        if !has(p) || w.parcels[p.ix()].owner == Owner::Household(c.hh) { continue; }
        let d = super::index::dist(w, from, pl);
        if d < near[2].0 { near[2] = (d, p, pl); near.sort_by_key(|x| x.0); }
    }
    for (d, p, pl) in near { if d < i32::MAX { f(Some(p), pl); } }
}

/// The best stint the household could put in for itself now: for each way of eating at home, the kit for it the
/// house lacks, else each good of it the larder lacks for the days it means to hold, each known recipe yielding it, worked where
/// the house may; and where the recipe's inputs are not in the larder, what makes them (`DEPTH` steps back). Best by
/// what a slot of it lays by. Bounded by the ways of eating (a couple of dozen), the recipes yielding each good (a
/// few) and the sites of each (a handful).
pub fn weigh(w: &World, c: &Ctx) -> Option<Tend> {
    if c.age < 12.0 { return None; }
    let per = &w.persons[c.p.ix()];
    let hh = &w.households[c.hh.ix()];
    let n = hh.members.iter().filter(|m| w.persons[m.ix()].present).count().max(1) as f32;
    let per_day = w.codex.want_fall[Want::Sustenance as usize].max(1.0) * 0.85;
    // (Days of meals: a store that can only be eaten a raw handful at a time does not keep a house fed.)
    let days = errands::larder_meals(w, c.hh, 0.5 * w.codex.culture.meal);
    let wt = menu::weights(&per.prefs, false)[Want::Sustenance as usize];
    // Food laid by is for later: pressed on by hunger now only when there is nothing in the house to eat now, and
    // otherwise by how much of the days it means to hold it lacks (a store for a lean season nobody will sell into
    // is eaten as hungrily as any meal).
    let urg = c.urgency[Want::Sustenance as usize];
    let eats = w.life.index.by_want.get(Want::Sustenance as usize).map(|v| v.as_slice()).unwrap_or(&[]);
    let mut best: Option<(f32, Tend)> = None;
    for &id in eats.iter().take(32) {
        let pr = w.codex.practice(id);
        if !errands::feeds_from_larder(w, pr) { continue; }
        let y: f32 = pr.yields.iter().filter(|(x, _)| *x == Want::Sustenance).map(|(_, y)| *y).sum();
        if y < 0.5 * w.codex.culture.meal { continue; }
        let liking = menu::standing_mult(per, pr, menu::vice_of(w, pr));
        // Kit the house lacks for it (a pot worn through): made first, worth the meals it would let them cook
        // over the days they mean to hold.
        if let Some(&k) = pr.kit.iter().find(|g| hh.has(**g) < 0.5) {
            let short = 1.0 - days / HOLD_DAYS;
            if short <= 0.0 { continue; }
            let worth = HOLD_DAYS * n * per_day * (60.0 / per_day).min(1.0) * crate::decide::provision_worth(if days < 1.0 { urg } else { wt * short }, wt, liking, short);
            for &r in w.life.index.makes.get(k.ix()).map(|v| v.as_slice()).unwrap_or(&[]) { consider(w, c, w.codex.recipe(r), k, worth, 1.0 - hh.has(k), 0, &mut best); }
            continue;
        }
        let dear: f32 = pr.inputs.iter().map(|(g, q)| q * w.codex.good(*g).base_price).sum::<f32>().max(1e-6);
        for (g, q) in &pr.inputs {
            if w.codex.good(*g).class == GoodClass::Service { continue; }
            // What a unit of it is worth laid by: its part of a sitting's eating (by what it costs), at the measure
            // of food laid by, for as short as the larder stands of the days it means to hold.
            let part = y / q * (q * w.codex.good(*g).base_price) / dear * (60.0 / per_day).min(1.0);
            for &r in w.life.index.makes.get(g.ix()).map(|v| v.as_slice()).unwrap_or(&[]) {
                let rec = w.codex.recipe(r);
                let hold = hold_days(w, rec);
                let short = 1.0 - days / hold;
                // Short of the days it means to hold, and of what of this good those days take (grain enough in the
                // house, and nothing to cook it with: the want is the fuel).
                let k = n * per_day / y * q;
                let want = ((hold - days) * k).min(hold * k - hh.has(*g));
                if short <= 0.0 || want <= 0.05 { continue; }
                let worth = part * crate::decide::provision_worth(if days < 1.0 { urg } else { wt * short }, wt, liking, short);
                consider(w, c, rec, *g, worth, want, 0, &mut best);
            }
        }
    }
    // The stuff the house's roof wants, worth what having it done is worth to them (`decide::roof_work`).
    if let Some(wk) = crate::housing::works_for(w, c.hh) {
        for (g, want) in wk.wants.iter().take(6) {
            let worth = wk.stuff * crate::economy::market_price(w, *g).max(w.codex.good(*g).base_price) * c.coin;
            for &r in w.life.index.makes.get(g.ix()).map(|v| v.as_slice()).unwrap_or(&[]) { consider(w, c, w.codex.recipe(r), *g, worth, *want, 0, &mut best); }
        }
    }
    // What buyers in town want and cannot have of a good no house uses up itself (a tool a trade works with, a
    // material): made to be sold to whoever bids for it (`economy::market::rebuild_spare`), worth what it would
    // fetch, as much as buyers stand short of and the traders are bringing in, less what is held for sale already.
    for (i, x) in w.econ.wants.iter().enumerate() {
        let g = GoodId(i as u16);
        let asked = x.short + HOLD_DAYS * (x.flow + x.imported);
        if asked <= 0.05 || (w.codex.good(g).class != crate::codex::GoodClass::Service && w.life.index.uses.get(i).is_some_and(|v| v.iter().any(|p| w.codex.practice(*p).inputs.iter().any(|x| x.0 == g)))) { continue; }
        let sp = &w.econ.spare[w.econ.spare.partition_point(|s| s.1 < g)..];
        let want = asked - sp.iter().take_while(|s| s.1 == g).map(|s| s.2).sum::<f32>().max(hh.has(g));
        if want <= 0.05 { continue; }
        let fetch = crate::economy::market_price(w, g);
        let worth = if x.bid > 0.0 { fetch.min(x.bid) } else { fetch } * c.coin;
        for &r in w.life.index.makes.get(i).map(|v| v.as_slice()).unwrap_or(&[]) { consider(w, c, w.codex.recipe(r), g, worth, want, 0, &mut best); }
    }
    best.map(|b| b.1)
}

/// The days of eating a house means to hold when making by a recipe: `HOLD_DAYS`, and in its season (making at or
/// above its year's mean) enough to carry the house through the lean stretch ahead (`book::carry_stretch`).
fn hold_days(w: &World, r: &Recipe) -> f32 {
    let mut d = HOLD_DAYS;
    if crate::economy::book::season_now(w, r) >= crate::economy::book::season_mean(w, r) {
        if let Some((stretch, _)) = crate::economy::book::carry_stretch(w, r) { d = d.max(stretch.min(DAYS_PER_YEAR as f32)); }
    }
    d
}

/// A recipe yielding `good` (worth `worth` a unit, `want` units wanted) at each site the house may work it, weighed
/// against buying it (`decide::made_worth`, `decide::worth_making`): kept in `best` if a slot of it lays by more than
/// what is there; where the larder lacks its inputs, what makes the input most lacking is weighed instead, each unit
/// of it worth what it would make.
fn consider(w: &World, c: &Ctx, r: &Recipe, good: GoodId, worth: f32, want: f32, depth: u32, best: &mut Option<(f32, Tend)>) {
    let Some(out) = r.outputs.iter().find(|(g, _)| *g == good).map(|(_, q)| *q) else { return };
    let hh = &w.households[c.hh.ix()];
    // Weighed against buying it, where it is sold and the purse holds what is wanted of it.
    let (price, reserve) = (bought_at(w, c, good, want), crate::economy::reservation_wage(w, c.p));
    let worth = crate::decide::made_worth(worth, price, c.coin);
    let mut short_of: Option<(GoodId, f32, f32)> = None;
    sites(w, c, r, |parcel, place| {
        let (begun, made, most) = crate::economy::produce::home_rate(w, c.p, r, parcel, place);
        let per_batch = made * out * kept_share(w, c.hh, parcel);
        if begun <= 0.0 || per_batch <= 1e-6 { return; }
        if most < begun * 2.0 {
            // Not a stint's work of inputs in the larder: what it lacks most.
            if let Some((g, q)) = r.inputs.iter().min_by(|a, b| (hh.has(a.0) / a.1).total_cmp(&(hh.has(b.0) / b.1))) {
                let q = (q * w.codex.thrift(r.id, *g)).max(1e-6);
                short_of = Some((*g, worth * per_batch / q, want / per_batch * q - hh.has(*g)));
            }
            return;
        }
        let u = begun * per_batch;
        if !crate::decide::worth_making(u * SLOTS_PER_HOUR as f32, price, reserve) { return; }
        let slots = ((want / u).ceil() as u32).clamp(2, STINT).min((most / begun) as u32);
        let walk = c.walk(w, place) as f32;
        let rate = worth * u * slots as f32 / (slots as f32 + 1.5 * walk);
        if best.as_ref().is_none_or(|b| rate > b.0) { *best = Some((rate, Tend { recipe: r.id, parcel, place, good, want, worth })); }
    });
    if let (Some((g, unit, need)), true) = (short_of, depth + 1 < DEPTH && short_of.is_some_and(|s| s.2 > 0.05)) {
        for &r2 in w.life.index.makes.get(g.ix()).map(|v| v.as_slice()).unwrap_or(&[]) {
            if r2 != r.id { consider(w, c, w.codex.recipe(r2), g, unit, need, depth + 1, best); }
        }
    }
}

/// What a unit of a good costs to buy, where someone sells it and the purse holds `want` of it.
fn bought_at(w: &World, c: &Ctx, good: GoodId, want: f32) -> Option<f32> {
    errands::offer(w, c.p, good).map(|o| o.price).filter(|p| w.households[c.hh.ix()].money >= p * want)
}

/// Tending as this person would do it now, if the household has settled on something to make: its worth a slot,
/// at their own pace, for as long as the house wants of it, the larder and the land allow and they have free (at
/// most `STINT`), by day.
pub fn option(w: &World, c: &Ctx, avail: u32) -> Option<(Errand, f32)> {
    if c.age < 12.0 || c.in_bed_hours || c.hour < w.rise_hour() || c.hour > 21.0 { return None; }
    // With a meal in the house, they work until it is time to eat, not past it: no longer than they would stay fed.
    let meal = errands::larder_meals(w, c.hh, 0.5 * w.codex.culture.meal) > 0.0;
    let fall = w.codex.want_fall[Want::Sustenance as usize] / SLOTS_PER_DAY as f32;
    let fed_for = if meal { ((c.levels[Want::Sustenance as usize] - EAT_FIRST) / fall.max(1e-3)).max(0.0) as u32 } else { u32::MAX };
    let raise = works_option(w, c, avail, fed_for);
    let Some(t) = w.life.hh.get(c.hh.ix())?.tend else { return raise };
    let r = w.codex.recipe(t.recipe);
    let Some(out) = r.outputs.iter().find(|(g, _)| *g == t.good).map(|(_, q)| *q) else { return raise };
    let (begun, made, most) = crate::economy::produce::home_rate(w, c.p, r, t.parcel, t.place);
    let u = begun * made * out * kept_share(w, c.hh, t.parcel);
    if u <= 1e-6 || !crate::decide::worth_making(u * SLOTS_PER_HOUR as f32, bought_at(w, c, t.good, t.want), crate::economy::reservation_wage(w, c.p)) { return raise; }
    let walk = c.walk(w, t.place);
    let slots = ((t.want / u).ceil() as u32).clamp(2, STINT).min((most / begun.max(1e-6)) as u32).min(avail.saturating_sub(walk + 1)).min(fed_for.saturating_sub(2 * walk));
    if slots < 2 { return raise; }
    let rate = t.worth * u * slots as f32 / (slots as f32 + 1.5 * walk as f32);
    if raise.is_some_and(|x| x.1 > rate) { return raise; }
    Some((Errand::Tend { recipe: t.recipe, parcel: t.parcel, place: t.place, slots }, rate))
}

/// Builder-hours a slot of this person's own work puts into the house's roof: plain work (cutting, carrying,
/// daubing, thatching), not the builder's craft, at their vigour and a household's pace (`economy::produce::HOME_PACE`).
fn hands_per_slot(w: &World, p: PersonId) -> f32 { w.persons[p.ix()].vigour(w.slot) * crate::economy::produce::HOME_PACE / SLOTS_PER_HOUR as f32 }

/// A stint on the house's roof (`housing::works_for`), worth what an hour of it is worth to the house, as much of it
/// as this person does in a slot: no longer than the work wants, they have free, or (`fed_for`) they stay fed.
fn works_option(w: &World, c: &Ctx, avail: u32, fed_for: u32) -> Option<(Errand, f32)> {
    let wk = crate::housing::works_for(w, c.hh)?;
    let e = hands_per_slot(w, c.p);
    if e <= 1e-6 || wk.hours <= 0.05 { return None; }
    let walk = c.walk(w, wk.place);
    let slots = ((wk.hours / e).ceil() as u32).clamp(2, STINT).min(avail.saturating_sub(walk + 1)).min(fed_for.saturating_sub(2 * walk));
    if slots < 2 { return None; }
    let rate = wk.hour * e * c.coin * slots as f32 / (slots as f32 + 1.5 * walk as f32);
    Some((Errand::Raise { parcel: wk.parcel, place: wk.place, slots }, rate))
}

/// A stint on the house's roof is over: its hours go in (`housing::hands`).
pub fn raised(w: &mut World, p: PersonId, parcel: ParcelId, slots: u32) {
    let hours = hands_per_slot(w, p) * slots as f32;
    crate::housing::hands(w, w.persons[p.ix()].household, parcel, hours);
}

/// The stint is over: what it made goes to the larder (`economy::produce::home`), and the house wants that much
/// less of it.
pub fn done(w: &mut World, p: PersonId, recipe: RecipeId, parcel: Option<ParcelId>, place: PlaceId, slots: u32) {
    let kept = crate::economy::produce::home(w, p, recipe, parcel, place, slots);
    let hh = w.persons[p.ix()].household;
    if let Some(m) = w.life.hh.get_mut(hh.ix()) {
        if let Some(t) = m.tend.as_mut().filter(|t| t.recipe == recipe) { t.want -= kept; if t.want <= 0.05 { m.tend = None; } }
    }
}
