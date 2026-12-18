//! Tending: work done with one's own hands for one's own household - growing and gathering on ground one may work,
//! and making at home what the house would rather have - by the same recipes the firms work, at a household's pace
//! (`economy::produce::home`). No coin passes and none is needed: the ground is the household's own, the commons, or
//! another's idle ground worked on shares (`decide::CROP_SHARE`), and the inputs are the larder's. A stint is worth
//! what it lays by, as the house holds things (`npu`), less what it uses up of the larder and the wear of the house's
//! tools, less the free hours it takes; set against everything else they might do with the time, buying the same
//! thing included. The law has its say as the stint begins (`produce`, and `forage` on ground not their own). So
//! too the house's roof: raised or mended with their own hands (`housing::works_for`), its stuff gathered or made
//! like anything else.
use super::errands::Errand;
use super::plan::Ctx;
use crate::codex::{GoodClass, Recipe};
use crate::npu::{self, Holding};
use crate::types::*;
use serde::{Deserialize, Serialize};

/// What a household has settled it could make for itself, looked into with its shopping (`plan::choose`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Tend {
    pub recipe: RecipeId,
    /// The ground it is worked on (land-work), and where one stands to work it.
    pub parcel: Option<ParcelId>,
    pub place: PlaceId,
    /// The good wanted of it; how much a stint makes and what a slot of it was worth, when weighed (for the record).
    pub good: GoodId,
    pub want: f32,
    pub worth: f32,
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

/// How the house would use what a stint makes: keep it (worth what it is to them), or sell it to whoever in town
/// bids for it (worth the coin it would fetch, at the price they believe it goes for).
#[derive(Clone, Copy)]
enum Use { Keep, Sell(f32) }

/// A stint of `r` making `good`, here, of at most `most_slots`: its worth a slot of their time (walk there and back
/// included) and its length. None if nothing would come of it.
fn stint(w: &World, c: &Ctx, r: &Recipe, good: GoodId, parcel: Option<ParcelId>, place: PlaceId, most_slots: u32, use_: Use) -> Option<(f32, u32, f32)> {
    let out = r.outputs.iter().find(|(g, _)| *g == good).map(|(_, q)| *q)?;
    let (begun, made, most) = crate::economy::produce::home_rate(w, c.p, r, parcel, place);
    let per_batch = made * out;
    if begun <= 1e-6 || per_batch <= 1e-6 { return None; }
    let slots = most_slots.min((most / begun).floor().min(u32::MAX as f32 / 2.0) as u32);
    if slots < 1 { return None; }
    let batches = begun * slots as f32;
    let made_q = batches * per_batch;
    let l = c.larder(w);
    let mut value = match use_ { Use::Keep => npu::worth_in(w, c.p, l, Holding::Good(good), made_q), Use::Sell(price) => npu::worth_in(w, c.p, l, Holding::Coin, price * made_q) };
    for (g, q) in &r.inputs { value -= npu::cost_in(w, c.p, l, Holding::Good(*g), batches * q * w.codex.thrift(r.id, *g)); }
    let (all, _) = crate::economy::book::batch_hours(r);
    for (g, q) in &r.tools { value -= npu::cost_in(w, c.p, l, Holding::Good(*g), batches * q * (all / crate::codex::gen::planner::STATION_HOURS) / w.codex.good(*g).life_days.max(1.0)); }
    let walk = 2 * c.walk(w, place);
    Some((value / (slots + walk) as f32, slots, made_q))
}

/// The best stint the household could put in for itself now: each good the house's practices use or the town's
/// buyers want, by each known recipe yielding it, worked where the house may. Bounded by the goods (the codex's),
/// the recipes yielding each (a few) and the sites of each (a handful).
pub fn weigh(w: &World, c: &Ctx) -> Option<Tend> {
    if c.age < ALONE_AGE { return None; }
    let most = w.settings.foresight.stint_slots.max(1);
    let mut best: Option<(f32, Tend)> = None;
    let consider = |r: &Recipe, good: GoodId, use_: Use, best: &mut Option<(f32, Tend)>| {
        sites(w, c, r, |parcel, place| {
            let Some((rate, _, made)) = stint(w, c, r, good, parcel, place, most, use_) else { return };
            if rate > 0.0 && best.as_ref().is_none_or(|b| rate > b.0) { *best = Some((rate, Tend { recipe: r.id, parcel, place, good, want: made, worth: rate })); }
        });
    };
    // For the house: whatever its ways of living use (the stuff of its roof among them).
    for g in uses(w) {
        for &r in w.life.index.makes.get(g.ix()).map(|v| v.as_slice()).unwrap_or(&[]) { consider(w.codex.recipe(r), g, Use::Keep, &mut best); }
    }
    // For sale: what buyers in town want of a good no house uses up itself (a tool a trade works with, a material),
    // at the price the house believes it goes for (`economy::market::rebuild_spare`).
    for (i, x) in w.econ.wants.iter().enumerate() {
        let g = GoodId(i as u16);
        if x.short + x.flow + x.imported <= 0.0 { continue; }
        let Some(price) = w.households[c.hh.ix()].belief.price(g).or((x.bid > 0.0).then_some(x.bid)) else { continue };
        for &r in w.life.index.makes.get(i).map(|v| v.as_slice()).unwrap_or(&[]) { consider(w.codex.recipe(r), g, Use::Sell(price), &mut best); }
    }
    best.map(|b| b.1)
}

/// The goods the town's ways of living use (inputs and kit of known practices) and the stuff of roofs: what a house
/// might lay by.
fn uses(w: &World) -> Vec<GoodId> {
    let c = &w.codex;
    let mut used = vec![false; c.goods.len()];
    for pr in c.practices.iter().filter(|p| c.practice_known(p.id)) {
        for (g, _) in &pr.inputs { used[g.ix()] = true; }
        for g in &pr.kit { used[g.ix()] = true; }
    }
    for bt in c.buildings.iter() { for (g, _) in bt.materials.iter() { if let Some(u) = used.get_mut(g.ix()) { *u = true; } } }
    (0..c.goods.len()).filter(|i| used[*i] && c.goods[*i].class != GoodClass::Service).map(|i| GoodId(i as u16)).collect()
}

/// Tending as this person would do it now, if the household has settled on something to make: its worth a slot,
/// at their own pace, for as long as the larder and the land allow and they have free, out of their night.
pub fn option(w: &World, c: &Ctx, avail: u32) -> Option<(Errand, f32, u32)> {
    if c.age < ALONE_AGE || c.in_bed_hours { return None; }
    let most = w.settings.foresight.stint_slots.max(1);
    let raise = works_option(w, c, avail, most);
    let Some(t) = w.life.hh.get(c.hh.ix())?.tend else { return raise };
    let r = w.codex.recipe(t.recipe);
    let walk = c.walk(w, t.place);
    let room = avail.saturating_sub(walk + 1).min(most);
    let use_ = if w.econ.wants.get(t.good.ix()).is_some_and(|x| x.short + x.flow + x.imported > 0.0) && !uses(w).contains(&t.good) {
        match w.households[c.hh.ix()].belief.price(t.good).or(w.econ.wants.get(t.good.ix()).map(|x| x.bid).filter(|b| *b > 0.0)) { Some(p) => Use::Sell(p), None => return raise }
    } else { Use::Keep };
    let Some((rate, slots, _)) = stint(w, c, r, t.good, t.parcel, t.place, room, use_) else { return raise };
    if rate <= 0.0 || raise.is_some_and(|x| x.1 > rate) { return raise; }
    Some((Errand::Tend { recipe: t.recipe, parcel: t.parcel, place: t.place, slots }, rate, slots + 2 * walk))
}

/// Builder-hours a slot of this person's own work puts into the house's roof: plain work (cutting, carrying,
/// daubing, thatching), not the builder's craft, at their vigour and a household's pace (`economy::produce::HOME_PACE`).
fn hands_per_slot(w: &World, p: PersonId) -> f32 { w.persons[p.ix()].vigour(w.slot) * crate::economy::produce::HOME_PACE / SLOTS_PER_HOUR as f32 }

/// A stint on the house's roof (`housing::works_for`), worth what its hours are worth to the house less the worth
/// of the stuff they use up, a slot at a time: no longer than the work wants or they have free.
fn works_option(w: &World, c: &Ctx, avail: u32, most: u32) -> Option<(Errand, f32, u32)> {
    let wk = crate::housing::works_for(w, c.hh)?;
    let e = hands_per_slot(w, c.p);
    if e <= 1e-6 || wk.hours <= 0.05 { return None; }
    let walk = c.walk(w, wk.place);
    let slots = ((wk.hours / e).ceil() as u32).min(most).min(avail.saturating_sub(walk + 1));
    if slots < 1 { return None; }
    let hours = e * slots as f32;
    let value = wk.worth_hour * hours - wk.uses_hour.iter().map(|(g, q)| npu::cost_in(w, c.p, c.larder(w), Holding::Good(*g), q * hours)).sum::<f32>();
    let rate = value / (slots + 2 * walk) as f32;
    (rate > 0.0).then_some((Errand::Raise { parcel: wk.parcel, place: wk.place, slots }, rate, slots + 2 * walk))
}

/// A stint on the house's roof is over: its hours go in (`housing::hands`).
pub fn raised(w: &mut World, p: PersonId, parcel: ParcelId, slots: u32) {
    let hours = hands_per_slot(w, p) * slots as f32;
    crate::housing::hands(w, w.persons[p.ix()].household, parcel, hours);
}

/// The stint is over: what it made goes to the larder (`economy::produce::home`); what to make next is weighed
/// afresh.
pub fn done(w: &mut World, p: PersonId, recipe: RecipeId, parcel: Option<ParcelId>, place: PlaceId, slots: u32) {
    let hh = w.persons[p.ix()].household;
    made(w, p, hh, recipe, parcel, place, slots);
    if let Some(m) = w.life.hh.get_mut(hh.ix()) { m.quiet_until = 0; }
}

/// A stint of `p`'s worked for household `hh` (their own, or another's for goods): what it made goes to that
/// house's larder, from its larder's inputs (`economy::produce::home`). What it made of its first good.
pub fn made(w: &mut World, p: PersonId, hh: HouseholdId, recipe: RecipeId, parcel: Option<ParcelId>, place: PlaceId, slots: u32) -> f32 {
    let kept = crate::economy::produce::home(w, p, hh, recipe, parcel, place, slots);
    if w.codex.recipe(recipe).site.is_some() {
        w.life.gathered += slots as f32;
        if let Some(&(g, _)) = w.codex.recipe(recipe).outputs.first() {
            let pts = w.codex.practices.iter().filter(|x| w.codex.practice_known(x.id) && x.inputs.first().is_some_and(|(i, _)| *i == g)).map(|x| x.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum::<f32>() / x.inputs[0].1.max(1e-3)).fold(0.0f32, f32::max);
            w.life.gathered_pts += kept * pts;
            if let Some(x) = w.life.gathered_by.get_mut(g.ix()) { *x += kept; }
        }
    }
    kept
}
