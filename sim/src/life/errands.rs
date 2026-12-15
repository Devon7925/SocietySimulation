//! Errands: what a person does for the household or for themselves that is not a practice - buying what the
//! house's practices use (kit included, saved up for), looking for work or a gig, looking for a roof, asking kin
//! for food, taking what is not theirs. Each is valued in the planner's units (what it would let them do or spare
//! them) and set beside the practices; none is done because a rule says so.
//!
//! The neighbouring modules are reached through the few wrappers at the top: `economy` and `housing` in a real
//! game, `standin` while they are being written (`LifeState::standin`).
use super::menu::{self, hash01};
use super::plan::{flag, Ctx};
use super::{set_out, standin, Intent, Mark};
use crate::codex::{GoodClass, Practice, Venue};
use crate::economy::{self, Offer, Opening};
use crate::enforce::Trail;
use crate::law::Verdict;
use crate::statute::{Act, Action};
use crate::types::*;

// ------------------------------------------------------------ the neighbours

pub fn offer(w: &World, p: PersonId, g: GoodId) -> Option<Offer> { if w.life.standin { standin::offer(w, p, g) } else { economy::offer(w, p, g) } }
pub fn offer_at(w: &World, p: PersonId, g: GoodId, at: BuildingTypeId) -> Option<Offer> { if w.life.standin { standin::offer_at(w, p, g, at) } else { economy::offer_at(w, p, g, at) } }
fn buy(w: &mut World, p: PersonId, f: FirmId, g: GoodId, qty: f32, max: f32) -> f32 { if w.life.standin { standin::buy(w, p, f, g, qty, max) } else { economy::buy(w, p, f, g, qty, max) } }
pub fn buy_service(w: &mut World, p: PersonId, f: FirmId, g: GoodId) -> bool { if w.life.standin { standin::buy_service(w, p, f, g) } else { economy::buy_service(w, p, f, g) } }
fn best_gig(w: &World, p: PersonId) -> Option<GigId> { if w.life.standin { standin::best_gig(w, p) } else { economy::best_gig(w, p) } }
fn best_opening(w: &World, p: PersonId) -> Option<Opening> { if w.life.standin { standin::best_opening(w, p) } else { economy::best_opening(w, p) } }
fn apply_for(w: &mut World, p: PersonId, o: &Opening) -> bool { if w.life.standin { standin::apply_for(w, p, o) } else { economy::apply_for(w, p, o) } }
fn seek_home(w: &mut World, h: HouseholdId) -> bool { if w.life.standin { standin::seek(w, h) } else { crate::housing::seek(w, h) } }
fn steal_from(w: &mut World, p: PersonId, f: FirmId, g: GoodId, q: f32) -> f32 { if w.life.standin { standin::steal(w, p, f, g, q) } else { economy::steal(w, p, f, g, q) } }

/// Is someone serving at a firm's premises at a place just now? (Nobody sells from an empty shop.)
pub fn serving(w: &World, f: FirmId, place: PlaceId) -> bool {
    if w.life.standin { return standin::serving(w, f, place); }
    match w.place_building(place) { Some(b) => economy::any_staff_present(w, f, b), None => true }
}

// ------------------------------------------------------------ options

/// A handful of errands with their worth (no allocation per waking).
#[derive(Default)]
pub struct Few { items: [Option<(Errand, f32)>; 6], n: usize }
impl Few {
    fn push(&mut self, x: (Errand, f32)) { if self.n < 6 { self.items[self.n] = Some(x); self.n += 1; } }
    pub fn iter(&self) -> impl Iterator<Item = (Errand, f32)> + '_ { self.items[..self.n].iter().flatten().copied() }
}

/// An errand as the planner weighs it.
#[derive(Clone, Copy, Debug)]
pub enum Errand {
    Shop { firm: FirmId, place: PlaceId, good: GoodId, qty: f32 },
    SeekWork { place: PlaceId },
    TakeGig { gig: GigId },
    SeekHome { place: PlaceId },
    Ask { place: PlaceId },
    /// Taking food to someone they care for, at their home.
    Give { to: PersonId, place: PlaceId },
    Steal { from: Mark, place: PlaceId, good: Option<GoodId>, value: f32 },
    Tend { recipe: RecipeId, parcel: Option<ParcelId>, place: PlaceId, slots: u32 },
    /// Work with their own hands on the house's roof: raising it, or mending it (`housing::works_for`).
    Raise { parcel: ParcelId, place: PlaceId, slots: u32 },
}

/// The errands open to them now, each with its worth per slot. A fixed handful, never a search.
pub fn options(w: &World, c: &Ctx, avail: u32) -> Few {
    let mut out = Few::default();
    let per = &w.persons[c.p.ix()];
    let flags = per.mind.flags;
    let need = c.need;
    if c.age >= 12.0 && !c.in_bed_hours {
        if let Some((e, r)) = shop_option(w, c, avail, need) { out.push((e, r)); }
    }
    if c.age >= ADULT_AGE {
        if flags & flag::SOUGHT_WORK == 0 { if let Some(x) = work_option(w, c, avail) { out.push(x); } }
        if flags & flag::SOUGHT_HOME == 0 { if let Some(x) = home_option(w, c, avail) { out.push(x); } }
    }
    if c.age >= 10.0 && flags & flag::ASKED == 0 && !c.in_bed_hours && !can_eat(w, c) {
        if let Some(x) = ask_option(w, c, avail) { out.push(x); }
    }
    if c.age >= ADULT_AGE && !c.in_bed_hours { if let Some(x) = give_option(w, c, avail) { out.push(x); } }
    if let Some(x) = super::tend::option(w, c, avail) { out.push(x); }
    if c.age >= 12.0 && flags & flag::STOLE == 0 {
        if let Some(x) = theft_option(w, c, avail, need) { out.push(x); }
    }
    out
}

/// Can they eat something from the larder (by a practice on their shortlist) without going out to buy?
pub fn can_eat(w: &World, c: &Ctx) -> bool {
    let per = &w.persons[c.p.ix()];
    let hh = &w.households[c.hh.ix()];
    per.mind.menu.iter().any(|e| {
        let pr = w.codex.practice(e.practice);
        !e.kit_missing && pr.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 5.0)
            && matches!(pr.venue, Venue::Home | Venue::Anywhere)
            && pr.inputs.iter().all(|(g, q)| w.codex.good(*g).class == GoodClass::Service || hh.has(*g) >= *q)
    })
}

/// A practice that feeds someone from the larder (done at home or anywhere, from goods, needing no counter). A house
/// without a roof cooks over a fire where it lies out of doors (`plan::hearth`).
pub(super) fn feeds_from_larder(w: &World, pr: &Practice) -> bool {
    matches!(pr.venue, Venue::Anywhere | Venue::Home) && !pr.inputs.is_empty()
        && pr.inputs.iter().all(|(g, _)| w.codex.good(*g).class != GoodClass::Service)
}

/// The good of a practice's inputs that the rest go with (the one that costs most): what makes it this meal.
fn principal(w: &World, pr: &Practice) -> Option<GoodId> {
    pr.inputs.iter().max_by(|a, b| (a.1 * w.codex.good(a.0).base_price).total_cmp(&(b.1 * w.codex.good(b.0).base_price))).map(|(g, _)| *g)
}

/// Days of the household's eating the larder holds: each food good at the most a known way of eating it at home
/// gets from a unit as the larder stands, as far as its other goods go (grain with nothing to cook it is eaten
/// raw), against what the household's people need in a day (all of it: a house that lays in less goes short).
/// Bounded by the practices that answer hunger (a couple of dozen) and their goods.
pub fn larder_days(w: &World, hh: HouseholdId) -> f32 { larder_meals(w, hh, 0.0) }

/// `larder_days`, counting only ways of eating that give at least `least` points a sitting (meals, not handfuls).
pub fn larder_meals(w: &World, hh: HouseholdId, least: f32) -> f32 {
    let h = &w.households[hh.ix()];
    let n = h.members.iter().filter(|m| w.persons[m.ix()].present).count().max(1) as f32;
    let daily = n * w.codex.want_fall[Want::Sustenance as usize].max(1.0);
    let eats = w.life.index.by_want.get(Want::Sustenance as usize).map(|v| v.as_slice()).unwrap_or(&[]);
    // (good, points a unit) for each good that is some practice's principal: a short list.
    let mut ppu: [(GoodId, f32); 16] = [(GoodId(0), 0.0); 16];
    let mut k = 0;
    for &id in eats.iter().take(32) {
        let pr = w.codex.practice(id);
        if !feeds_from_larder(w, pr) || pr.kit.iter().any(|g| h.has(*g) < 0.5) { continue; }
        let Some(g) = principal(w, pr) else { continue };
        let q = pr.inputs.iter().find(|(x, _)| *x == g).map(|(_, q)| *q).unwrap_or(1.0).max(1e-3);
        let y: f32 = pr.yields.iter().filter(|(x, _)| *x == Want::Sustenance).map(|(_, y)| *y).sum();
        // As far as its other goods go (grain with fuel for a sitting is not a store of hot meals).
        let usable = pr.inputs.iter().filter(|(x, _)| *x != g).map(|(x, qx)| h.has(*x) / qx.max(1e-6) * q).fold(h.has(g), f32::min);
        if y < least || usable < q { continue; }
        let pts = usable * y / q;
        match ppu[..k].iter_mut().find(|(x, _)| *x == g) { Some(e) => e.1 = e.1.max(pts), None => if k < ppu.len() { ppu[k] = (g, pts); k += 1; } }
    }
    ppu[..k].iter().map(|(_, v)| v).sum::<f32>() / daily
}

/// What the household would most gain by buying, of whatever its ways of living use (food, the stuff of other
/// practices, kit it lacks), and from whom: for each good someone they know of sells, the amount whose worth to
/// them most exceeds what the coin is worth to them - halving down from all the purse would buy - and the best of
/// those. ((good, net worth, quantity), (firm, where, price), None). Bounded by the goods the town's ways use.
pub fn shopping(w: &World, c: &Ctx) -> (Option<(GoodId, f32, f32)>, Option<(FirmId, PlaceId, f32)>, Option<PracticeId>) {
    let hh = &w.households[c.hh.ix()];
    let mut best: Option<(f32, GoodId, f32, Offer)> = None;
    for g in wanted_goods(w) {
        let Some(o) = offer(w, c.p, g) else { continue };
        if !(o.price > 0.0) { continue; }
        let unit = crate::npu::use_qty(w, g);
        let mut q = (hh.money / o.price).max(0.0);
        // Halving down to a fraction of a single use (the grid over amounts: at most a few dozen steps).
        while q >= 0.25 * unit && q > 0.0 {
            let net = crate::npu::worth(w, c.p, crate::npu::Holding::Good(g), q) - crate::npu::cost(w, c.p, crate::npu::Holding::Coin, o.price * q);
            if net > 0.0 && best.as_ref().is_none_or(|b| net > b.0) { best = Some((net, g, q, o)); }
            q *= 0.5;
        }
    }
    match best {
        Some((net, g, q, o)) => (Some((g, net, q)), Some((o.firm, o.place, o.price)), None),
        None => (None, None, None),
    }
}

/// Goods a household might buy: the inputs and kit of the ways of living it knows. (Bounded by the codex.)
fn wanted_goods(w: &World) -> impl Iterator<Item = GoodId> + '_ {
    let c = &w.codex;
    let mut used = vec![false; c.goods.len()];
    for pr in c.practices.iter().filter(|p| c.practice_known(p.id)) {
        for (g, _) in &pr.inputs { used[g.ix()] = true; }
        for g in &pr.kit { used[g.ix()] = true; }
    }
    (0..c.goods.len()).filter(move |i| used[*i] && c.goods[*i].class != GoodClass::Service).map(|i| GoodId(i as u16))
}

/// What buying is worth a slot of their time, the walk there and back and the business of buying with it.
fn shop_option(w: &World, c: &Ctx, avail: u32, need: Option<(GoodId, f32, f32)>) -> Option<(Errand, f32)> {
    let (good, net, qty) = need?;
    // Someone else of the house is out buying already.
    if w.life.hh.get(c.hh.ix()).is_some_and(|h| h.shop_until > c.slot) { return None; }
    let o = c.need_offer.map(|(firm, place, price)| Offer { firm, place, price })?;
    if !serving(w, o.firm, o.place) { return None; }
    let walk = c.walk(w, o.place);
    let back = c.home.map(|h| c.walk_between(w, o.place, h)).unwrap_or(0);
    if walk + SHOP_SLOTS > avail { return None; }
    Some((Errand::Shop { firm: o.firm, place: o.place, good, qty }, net / (walk + SHOP_SLOTS + back) as f32))
}

/// The slots buying takes at the counter (`carry_out`).
const SHOP_SLOTS: u32 = 2;

/// Work: a day's hire worth what its pay is worth to them, less the free hours it takes; looking about for work
/// worth what the old reckoning made of it (`decide::legacy_worth`), until work is rebuilt on measured worth.
fn work_option(w: &World, c: &Ctx, avail: u32) -> Option<(Errand, f32)> {
    if c.in_bed_hours { return None; }
    let (from, to) = w.work_hours();
    if c.hour < from - 1.0 || c.hour > to - 2.0 { return None; }
    let per = &w.persons[c.p.ix()];
    let hh = &w.households[c.hh.ix()];
    if let Some(g) = best_gig(w, c.p) {
        let gig = w.gig(g)?;
        let start = gig.day as u32 * SLOTS_PER_DAY + gig.from as u32;
        let walk = c.walk(w, gig.place);
        if start + gig.slots as u32 > c.slot + walk && start <= c.slot + avail.min(4 * SLOTS_PER_HOUR) {
            let value = crate::npu::worth(w, c.p, crate::npu::Holding::Coin, gig.pay) - crate::npu::free_slot(w, c.p) * gig.slots as f32;
            if value > 0.0 { return Some((Errand::TakeGig { gig: g }, value / (gig.slots as f32 + walk as f32))); }
        }
    }
    if c.age >= ELDER_AGE + 10.0 { return None; }
    let cushion = crate::decide::cushion(w, hh);
    let short = (1.0 - hh.money / cushion.max(1e-3)).clamp(0.0, 1.0);
    let idle = per.jobs.is_empty();
    if c.age >= ELDER_AGE && short < 0.6 { return None; }
    let keen = 0.4 + per.prefs[Pref::Diligence] + 0.5 * per.prefs[Pref::Wealth];
    let worth = (60.0 * short + if idle { 20.0 } else { 0.0 }) * keen;
    let browse = !idle && short < 0.3 && (hash01(c.p.0, 0x5eec, (w.day() / DAYS_PER_WEEK as i32) as u32) * DAYS_PER_WEEK as f32) as u32 == w.weekday();
    let worth = if browse { worth.max(10.0 * keen) } else { worth };
    if !idle && short < 0.3 && !browse { return None; }
    if worth <= 1.0 { return None; }
    let place = w.map.heart;
    let walk = c.walk(w, place);
    if walk + 4 > avail { return None; }
    Some((Errand::SeekWork { place }, crate::decide::legacy_worth(w, c.p, worth) / (4.0 + walk as f32)))
}

/// A roof: for a house sleeping rough, worth what a roof over them is to each of them a day, as long as they look
/// ahead; for a house on a nightly bed or a guest's, what the old reckoning made of it (`decide::legacy_worth`),
/// until housing is rebuilt on measured worth.
fn home_option(w: &World, c: &Ctx, avail: u32) -> Option<(Errand, f32)> {
    let hh = &w.households[c.hh.ix()];
    // The eldest adult answers for the house's roof.
    if c.in_bed_hours || w.head_of(c.hh) != Some(c.p) { return None; }
    let worth = match hh.housing {
        Housing::Rough => {
            let members: Vec<PersonId> = hh.members.iter().copied().filter(|m| w.persons[m.ix()].present).collect();
            members.iter().map(|m| {
                let wt = crate::npu::weights(&w.persons[m.ix()].prefs);
                let g = super::roof_slope(w, *m, 0.0);
                (0..N_PARTS).map(|j| wt[j] * g[j]).sum::<f32>() / (1.0 - crate::npu::delta(w, *m)).max(1e-6)
            }).sum::<f32>()
        }
        Housing::Nightly { .. } => crate::decide::legacy_worth(w, c.p, 12.0 * (0.6 + 0.4 * w.persons[c.p.ix()].prefs[Pref::Comfort])),
        Housing::Guest { since, .. } => if w.day() - since > 7 { crate::decide::legacy_worth(w, c.p, 8.0 * (0.6 + 0.4 * w.persons[c.p.ix()].prefs[Pref::Comfort])) } else { 0.0 },
        Housing::Unit { .. } => 0.0,
    };
    if worth <= 0.0 { return None; }
    let place = w.map.heart;
    let walk = c.walk(w, place);
    if walk + 3 > avail { return None; }
    Some((Errand::SeekHome { place }, worth / (3.0 + walk as f32)))
}

/// Asking kin or friends for a meal: worth a meal's eating to them (if they give).
fn ask_option(w: &World, c: &Ctx, avail: u32) -> Option<(Errand, f32)> {
    let (_, place) = kin_with_food(w, c.p)?;
    let walk = c.walk(w, place);
    if walk + 2 > avail { return None; }
    let worth = crate::npu::want_worth(w, c.p, Want::Sustenance, w.codex.culture.meal);
    Some((Errand::Ask { place }, worth / (walk as f32 + 2.0)))
}

/// A household of kin or friends that has food to spare, and where they live. Bounded by kin and the friend list.
fn kin_with_food(w: &World, p: PersonId) -> Option<(HouseholdId, PlaceId)> {
    let per = &w.persons[p.ix()];
    let mine = per.household;
    let mut best: Option<(f32, HouseholdId, PlaceId)> = None;
    let mut consider = |q: PersonId, tie: f32| {
        let Some(o) = w.persons.get(q.ix()) else { return };
        if !o.present || o.household == mine { return; }
        let Some(home) = w.home_place_of(o.household) else { return };
        let food = food_in(w, o.household);
        if food < 2.0 { return; }
        let s = tie * food.min(10.0);
        if best.is_none_or(|b| s > b.0) { best = Some((s, o.household, home)); }
    };
    for k in [per.mother, per.father, per.spouse].into_iter().flatten() { consider(k, 1.0); }
    for k in per.children.iter().take(8) { consider(*k, 1.0); }
    for f in per.friends.iter().take(16) { consider(f.id, f.affinity); }
    best.map(|(_, h, pl)| (h, pl))
}

/// What giving `q` of good `g` from their own house to `to`'s is worth to `giver`: what it does for `to` (its worth
/// to them, at their house's holdings), felt through the giver's empathy - their weight on it, how close `to` is
/// and how the rest of those they care for fare (`life::empathy_slope`), on `to`'s own wellbeing (which leaves out
/// their own empathy) - against what giving it up costs the giver's house. Positive when it is worth giving.
pub fn gift_worth(w: &World, giver: PersonId, to: PersonId, g: GoodId, q: f32) -> f32 {
    let (Some(a), Some(b)) = (w.get_person(giver), w.get_person(to)) else { return 0.0 };
    if a.household == b.household || q <= 0.0 { return 0.0; }
    let slope = crate::life::empathy_slope(w, a, to);
    if slope <= 0.0 { return f32::NEG_INFINITY; }
    let (wa, wb) = (crate::npu::weights(&a.prefs), crate::npu::weights(&b.prefs));
    let own = 1.0 / (1.0 - wb[Pref::Empathy as usize]).max(1e-6);
    let theirs = crate::npu::worth(w, to, crate::npu::Holding::Good(g), q) * own;
    let mine = crate::npu::cost(w, giver, crate::npu::Holding::Good(g), q);
    let v = wa[Pref::Empathy as usize] * slope * theirs - mine;
    if v.is_finite() { v } else { 0.0 }
}

/// The helping of food the giver's house could best give `to` (good, quantity: one use of it by a practice that
/// feeds), and what giving it is worth to the giver. Bounded by the practices that answer hunger.
pub fn best_gift(w: &World, giver: PersonId, to: PersonId) -> Option<(GoodId, f32, f32)> {
    let h = w.persons[giver.ix()].household;
    let eats = w.life.index.by_want.get(Want::Sustenance as usize).map(|v| v.as_slice()).unwrap_or(&[]);
    let mut best: Option<(GoodId, f32, f32)> = None;
    for id in eats.iter().take(16) {
        for (g, q) in &w.codex.practice(*id).inputs {
            if w.codex.good(*g).class == GoodClass::Service || w.households[h.ix()].has(*g) < *q { continue; }
            let v = gift_worth(w, giver, to, *g, *q);
            if best.is_none_or(|b| v > b.2) { best = Some((*g, *q, v)); }
        }
    }
    best
}

/// Taking food to someone they care for in another house: the best such gift among those they hold dear, worth its
/// giving over the walk there and back. Bounded by their friend list and the practices that answer hunger.
fn give_option(w: &World, c: &Ctx, avail: u32) -> Option<(Errand, f32)> {
    if food_in(w, c.hh) <= 0.0 { return None; }
    let per = &w.persons[c.p.ix()];
    let mut best: Option<(f32, PersonId, PlaceId)> = None;
    for f in per.friends.iter().take(16) {
        let Some(o) = w.persons.get(f.id.ix()).filter(|o| o.present && o.household != c.hh) else { continue };
        let Some(home) = w.home_place_of(o.household) else { continue };
        let Some((_, _, v)) = best_gift(w, c.p, o.id) else { continue };
        if v <= 0.0 { continue; }
        let walk = c.walk(w, home);
        if 2 * walk + 1 > avail { continue; }
        let r = v / (2 * walk + 1) as f32;
        if best.is_none_or(|b| r > b.0) { best = Some((r, o.id, home)); }
    }
    best.map(|(r, to, place)| (Errand::Give { to, place }, r))
}

/// Units of goods in a household that some known practice eats (a rough count of food in the house).
pub(super) fn food_in_house(w: &World, h: HouseholdId) -> f32 { food_in(w, h) }

/// Units of goods in a household that some known practice eats (a rough count of food in the house).
fn food_in(w: &World, h: HouseholdId) -> f32 {
    let hh = &w.households[h.ix()];
    let ix = &w.life.index;
    let eats = ix.by_want.get(Want::Sustenance as usize).map(|v| v.as_slice()).unwrap_or(&[]);
    // Bounded by the practices that answer hunger (a dozen or so) and their inputs.
    let mut seen = 0.0;
    for id in eats.iter().take(16) {
        for (g, _) in &w.codex.practice(*id).inputs { if w.codex.good(*g).class != GoodClass::Service { seen += hh.has(*g); } }
    }
    seen
}

/// Taking what is not theirs, weighed like anything else: what it would bring them against what it would weigh on
/// their conscience (`decide::scruple`) and what being seen would cost them among their neighbours. The law's
/// own deterrent is reckoned when they try (`law::attempt`). Three marks, none searched for: the seller of what
/// the house lacks, an empty house near at hand, a stranger's purse in a crowd.
fn theft_option(w: &World, c: &Ctx, avail: u32, need: Option<(GoodId, f32, f32)>) -> Option<(Errand, f32)> {
    let per = &w.persons[c.p.ix()];
    let pr = &per.prefs;
    // Most people do not turn the thought over at all: those with little scruple and some nerve now and then,
    // anyone when the house is in want.
    let want = (crate::decide::dearness(w, c.p) - 1.0) / 3.0;
    let lean = (1.0 - pr[Pref::Conformity]) * (0.5 + pr[Pref::Risk]) * (1.3 - pr[Pref::Community]) + 0.6 * want;
    if hash01(c.p.0, c.slot, 0x7f) > lean * 0.2 { return None; }
    let daily = crate::decide::daily_scale(w, c.p);
    let mut best: Option<(Errand, f32)> = None;
    let mut weigh = |e: Errand, value: f32, seen: f32, victim: Option<PersonId>, place: PlaceId| {
        let walk = c.walk(w, place);
        if walk + 2 > avail { return; }
        // What it would bring them, worth what that coin is to them; set against conscience and shame as the old
        // reckoning has them, in coin (until the law's side is rebuilt on measured worth).
        let scruple = crate::decide::scruple(w, c.p, victim, value);
        let shame = seen * daily * (1.0 + 2.0 * pr[Pref::Esteem]) * (1.7 - 1.3 * pr[Pref::Risk]);
        let net = crate::npu::worth(w, c.p, crate::npu::Holding::Coin, value) - crate::npu::cost(w, c.p, crate::npu::Holding::Coin, scruple + shame);
        if net <= 0.0 { return; }
        let rate = net / (walk as f32 + 2.0);
        if best.is_none_or(|b| rate > b.1) { best = Some((e, rate)); }
    };
    // From a seller: what the house lacks, a unit or two.
    if let Some((g, _, _)) = need {
        if let Some(o) = c.need_offer.map(|(firm, place, price)| Offer { firm, place, price }) {
            if serving(w, o.firm, o.place) {
                let seen = crate::enforce::chance_seen(w, c.p, o.place, Trail::Seen, None);
                let value = o.price * 2.0;
                weigh(Errand::Steal { from: Mark::Firm(o.firm), place: o.place, good: Some(g), value }, value, seen, None, o.place);
            }
        }
    }
    // An empty house: two near at hand, by chance.
    let d = &w.life.index.dwellings;
    if !d.is_empty() && c.hour > w.rise_hour() + 2.0 {
        for k in 0..2u32 {
            let pl = d[(hash01(c.p.0, c.slot, 0x30 + k) * d.len() as f32) as usize % d.len()];
            if Some(pl) == c.home || !w.people_at(pl).is_empty() { continue; }
            let Some(b) = w.place_building(pl) else { continue };
            let Some(&u) = w.buildings[b.ix()].units.first() else { continue };
            let Some(vh) = crate::housing::occupant(w, u) else { continue };
            let money = w.households[vh.ix()].money;
            let value = (money * 0.3).min(3.0 * daily) + food_in(w, vh).min(4.0) * need.and_then(|n| w.households[c.hh.ix()].belief.price(n.0)).unwrap_or(0.0) * 0.5;
            if value < 0.2 * daily { continue; }
            let victim = w.head_of(vh);
            let seen = crate::enforce::chance_seen(w, c.p, pl, Trail::Private, victim);
            weigh(Errand::Steal { from: Mark::Household(vh), place: pl, good: None, value }, value, seen, victim, pl);
        }
    }
    // A purse in a crowd, where they stand.
    let here = w.people_at(c.loc);
    if here.len() >= 5 && w.places.get(c.loc.ix()).is_some_and(|x| x.public) {
        let o = here[(hash01(c.p.0, c.slot, 0x41) * here.len() as f32) as usize % here.len()];
        if o != c.p && w.persons[o.ix()].household != c.hh && w.is_adult(o) {
            let value = (w.households[w.persons[o.ix()].household.ix()].money * 0.08).min(daily);
            let seen = crate::enforce::chance_seen(w, c.p, c.loc, Trail::Seen, Some(o));
            if value > 0.05 * daily { weigh(Errand::Steal { from: Mark::Person(o), place: c.loc, good: None, value }, value, seen, Some(o), c.loc); }
        }
    }
    best
}


// ------------------------------------------------------------ carrying out

pub fn carry_out(w: &mut World, c: &Ctx, e: Errand) {
    let p = c.p;
    let fork = w.is_fork();
    match e {
        Errand::Shop { firm, place, good, qty } => {
            let slot = w.slot;
            if let Some(h) = w.life.hh.get_mut(c.hh.ix()) { h.shop_until = slot + 8; }
            w.persons[p.ix()].mind.intent = Intent::Shop { firm, good, qty };
            let doing = if fork { String::new() } else { format!("Buying {} at {}", w.codex.good(good).name, super::voice::place_label(w, place)) };
            set_out(w, p, place, Plan { activity: Activity::Shop, slots: SHOP_SLOTS, doing, arg: 0 });
        }
        Errand::SeekWork { place } => {
            w.persons[p.ix()].mind.flags |= flag::SOUGHT_WORK;
            w.persons[p.ix()].mind.intent = Intent::SeekWork;
            set_out(w, p, place, Plan { activity: Activity::Seek, slots: 4, doing: if fork { String::new() } else { "Asking about for work".into() }, arg: 0 });
        }
        Errand::TakeGig { gig } => {
            w.persons[p.ix()].mind.flags |= flag::SOUGHT_WORK;
            if !economy::take_gig(w, p, gig) { return super::plan::idle(w, c); }
            let Some(g) = w.gig(gig).copied() else { return super::plan::idle(w, c) };
            let start = g.day as u32 * SLOTS_PER_DAY + g.from as u32;
            w.persons[p.ix()].mind.gig = Some((gig, start));
            if !fork { let line = format!("Took a day's work: {} hours at {}.", g.slots as u32 / SLOTS_PER_HOUR, super::voice::place_label(w, g.place)); w.note(p, "work", line); }
            if !to_gig(w, p) { super::plan::idle(w, c); }
        }
        Errand::SeekHome { place } => {
            w.persons[p.ix()].mind.flags |= flag::SOUGHT_HOME;
            w.persons[p.ix()].mind.intent = Intent::SeekHome;
            set_out(w, p, place, Plan { activity: Activity::Seek, slots: 3, doing: if fork { String::new() } else { "Looking for somewhere to stay".into() }, arg: 0 });
        }
        Errand::Ask { place } => {
            w.persons[p.ix()].mind.flags |= flag::ASKED;
            w.persons[p.ix()].mind.intent = Intent::Ask;
            set_out(w, p, place, Plan { activity: Activity::Seek, slots: 2, doing: if fork { String::new() } else { "Asking kin for something to eat".into() }, arg: 0 });
        }
        Errand::Give { to, place } => {
            w.persons[p.ix()].mind.intent = Intent::Give { to };
            set_out(w, p, place, Plan { activity: Activity::Seek, slots: 1, doing: if fork { String::new() } else { "Taking food to kin and friends".into() }, arg: 0 });
        }
        Errand::Tend { recipe, parcel, place, slots } => {
            w.persons[p.ix()].mind.intent = Intent::Tend { recipe, parcel, place };
            let doing = if fork { String::new() } else { match w.codex.recipe(recipe).site { Some((res, _)) => format!("Working the {} ground", w.codex.resources[res.ix()].name), None => format!("Making {} at home", w.codex.good(w.codex.recipe(recipe).outputs[0].0).name) } };
            set_out(w, p, place, Plan { activity: Activity::Tend, slots, doing, arg: 0 });
        }
        Errand::Raise { parcel, place, slots } => {
            w.persons[p.ix()].mind.intent = Intent::Raise { parcel };
            let doing = if fork { String::new() } else if w.parcels[parcel.ix()].building.is_some() { "Mending the house".to_string() } else { "Raising a roof of their own".to_string() };
            set_out(w, p, place, Plan { activity: Activity::Tend, slots, doing, arg: 0 });
        }
        Errand::Steal { from, place, good, value } => {
            w.persons[p.ix()].mind.flags |= flag::STOLE;
            w.persons[p.ix()].mind.intent = Intent::Steal { from, good, value };
            let doing = if fork { String::new() } else { match from { Mark::Firm(_) => "Loitering by the stalls".to_string(), Mark::Household(_) => "Hanging about a quiet house".to_string(), Mark::Person(_) => "Edging through the crowd".to_string() } };
            set_out(w, p, place, Plan { activity: Activity::Crime, slots: 1, doing, arg: 0 });
        }
    }
}

/// A gig they have taken: walk to it, or begin it if it has begun. False if it is gone or past.
pub fn to_gig(w: &mut World, p: PersonId) -> bool {
    let Some((gig, start)) = w.persons[p.ix()].mind.gig else { return false };
    let Some(g) = w.gig(gig).copied() else { w.persons[p.ix()].mind.gig = None; return false };
    let slot = w.slot;
    let end = start + g.slots as u32;
    let walk = w.travel_slots_for(p, w.persons[p.ix()].loc, g.place);
    if slot + walk >= end { w.persons[p.ix()].mind.gig = None; return false; }
    if slot + walk + 1 < start { return false; } // not yet
    w.persons[p.ix()].mind.intent = Intent::None;
    let doing = if w.is_fork() { String::new() } else { format!("Working a day's hire at {}", super::voice::place_label(w, g.place)) };
    set_out(w, p, g.place, Plan { activity: Activity::Gig(gig), slots: end - slot - walk, doing, arg: 0 });
    true
}

/// Has someone no way on their shortlist of using a good the house has come by, though there is a way of eating it
/// of their age? (Bounded by their shortlist and the ways of eating.)
fn lacks_way_to_use(w: &World, m: PersonId, good: GoodId) -> bool {
    let per = &w.persons[m.ix()];
    if !per.present || per.mind.menu.iter().any(|e| !e.kit_missing && w.codex.practice(e.practice).inputs.iter().any(|(g, _)| *g == good)) { return false; }
    let age = per.age_on(w.day());
    w.life.index.by_want.get(Want::Sustenance as usize).is_some_and(|v| v.iter().any(|id| { let pr = w.codex.practice(*id); menu::of_age(pr, age) && pr.inputs.iter().any(|(g, _)| *g == good) }))
}

/// At the seller's: buy what was wanted, and whatever else the house lacks that the same seller has.
pub fn shop_at(w: &mut World, p: PersonId, firm: FirmId, good: GoodId, qty: f32) {
    let hh = w.persons[p.ix()].household;
    let Some(price) = offer(w, p, good).filter(|o| o.firm == firm).map(|o| o.price) else { super::voice::not_bought(w, p, good, firm); if let Some(h) = w.life.hh.get_mut(hh.ix()) { h.quiet_until = 0; h.need = None; h.need_offer = None; h.shop_until = 0; } return; };
    let day = w.day();
    w.households[hh.ix()].belief.saw(good, price, day);
    // The most they will pay a unit: where what they would get is worth no more than the coin it costs them.
    let spent = crate::npu::cost(w, p, crate::npu::Holding::Coin, price * qty);
    let per_coin = if price * qty > 0.0 { spent / (price * qty) } else { 0.0 };
    let most = if per_coin > 0.0 { crate::npu::worth(w, p, crate::npu::Holding::Good(good), qty) / (qty * per_coin) } else { price };
    let got = buy(w, p, firm, good, qty, most.max(0.0));
    // What the house lacks is looked into afresh.
    if let Some(h) = w.life.hh.get_mut(hh.ix()) { h.quiet_until = 0; h.need = None; h.need_offer = None; }
    if got > 0.0 {
        if w.codex.good(good).class == GoodClass::Durable {
            // New kit: the shortlists of the house are drawn again.
            if let Some(h) = w.life.hh.get_mut(hh.ix()) { h.stamp = h.stamp.wrapping_add(1); h.saving_for = None; }
        } else if w.households[hh.ix()].members.iter().any(|m| lacks_way_to_use(w, *m, good)) {
            // Something new in the larder (what there was to be had, not what one of the house usually eats, or what
            // they have no kit to use as they usually would): the house's shortlists are drawn again so that it is
            // used, by all of them.
            if let Some(h) = w.life.hh.get_mut(hh.ix()) { h.stamp = h.stamp.wrapping_add(1); }
        }
        super::voice::bought(w, p, good, got, firm);
    } else {
        super::voice::not_bought(w, p, good, firm);
        // Not to be tried there again until the shortlist is drawn afresh.
        if let Some(h) = w.life.hh.get_mut(hh.ix()) { h.shop_until = 0; }
    }
}

/// Take what was meant to be taken, if the law does not stop them and nobody catches them at it.
pub fn steal_now(w: &mut World, p: PersonId, from: Mark, good: Option<GoodId>, value: f32) {
    let loc = w.persons[p.ix()].loc;
    let mut act = Act::new(Action::Steal, loc, value);
    if let Some(g) = good { act = act.good(g, economy::market_price(w, g), 2.0); } else {
        // Coin: its worth is its face (what a law that fines by the worth taken - `amount` - reads).
        act.price = 1.0;
        act.quantity = value.max(0.0);
    }
    if let Mark::Person(o) = from { act = act.other(o); }
    // A house robbed is robbed of its people: the law knows whom it wronged (whoever heads it).
    if let Mark::Household(h) = from { if let Some(o) = w.head_of(h) { act = act.other(o); } }
    if let Mark::Firm(f) = from { act = act.firm(f); }
    // The law first (a forbidden theft that goes ahead is enforcement's to notice, count and follow up).
    let verdict = crate::law::attempt(w, p, &act);
    if !verdict.proceeds() {
        if let Verdict::Refrained(sid) | Verdict::Stopped(sid) = verdict { let slot = w.slot; w.persons[p.ix()].mind.barred = Some((sid, slot)); }
        let fork = w.is_fork();
        if !fork { w.persons[p.ix()].thought = "Not worth it. Not today.".to_string(); }
        return;
    }
    let forbidden = matches!(verdict, Verdict::Violated(_));
    let victim = match from {
        Mark::Person(o) => Some(o),
        Mark::Household(h) => w.head_of(h),
        Mark::Firm(f) => w.firms.get(f.ix()).and_then(|f| f.manager),
    };
    // Is anyone looking? Staff at a counter, a neighbour across the way, the mark themselves (`enforce` says).
    let trail = if matches!(from, Mark::Household(_)) { Trail::Private } else { Trail::Seen };
    let seen = crate::enforce::chance_seen(w, p, loc, trail, victim);
    // Whoever is here sees the disorder, if it is seen (bounded by a constant). Caught in the act by those about:
    // shamed and sent off empty-handed (what the law then does is enforcement's).
    let caught = !forbidden && w.rng.chance(seen * 0.6);
    if w.rng.chance(seen) {
        let here: Vec<PersonId> = w.people_at(loc).iter().copied().take(20).collect();
        for o in here { if o != p { w.persons[o.ix()].felt.disorder += 1.0; super::add_want(w, o, Want::Safety, -2.0); } }
    }
    if caught {
        super::add_want(w, p, Want::Standing, -15.0);
        super::voice::caught(w, p);
        return;
    }
    let thief = w.persons[p.ix()].household;
    let taken = match from {
        Mark::Firm(f) => {
            let g = good.unwrap_or(GoodId(0));
            let q = steal_from(w, p, f, g, 2.0);
            q * economy::market_price(w, g)
        }
        Mark::Household(vh) => {
            let coin = (w.households[vh.ix()].money * 0.3).min(value);
            let moved = w.transfer(Owner::Household(vh), Owner::Household(thief), coin);
            // And something from the larder.
            let mut goods = 0.0;
            if let Some(g) = good { let q = economy::take_stock(w, vh, g, 2.0); economy::give_stock(w, thief, g, q); goods = q * economy::market_price(w, g); }
            moved + goods
        }
        Mark::Person(o) => {
            let vh = w.persons[o.ix()].household;
            w.transfer(Owner::Household(vh), Owner::Household(thief), value)
        }
    };
    if taken <= 0.0 { return; }
    // A theft no statute forbids is counted where it happened (a forbidden one comes through `law`).
    if !forbidden { crate::enforce::note_theft_at(w, loc, victim, taken); }
    super::voice::stole(w, p, from, taken);
    robbed(w, from, taken);
}

/// Someone has been robbed of `value` coins' worth: it is felt by them and their household, and it makes them
/// feel less safe. Bounded by the household's size. (`Felt::victimized` is `enforce`'s to add, for the victim it
/// names: `note_theft_at`, or the chain for a forbidden theft.)
fn robbed(w: &mut World, from: Mark, value: f32) {
    let victims: Vec<PersonId> = match from {
        Mark::Person(o) => vec![o],
        Mark::Household(h) => w.members(h),
        Mark::Firm(f) => w.firms.get(f.ix()).and_then(|f| f.manager).into_iter().collect(),
    };
    for v in victims.into_iter().take(12) {
        let daily = crate::decide::daily_scale(w, v);
        let share = value / daily;
        w.persons[v.ix()].mind.robbed += share;
        super::add_want(w, v, Want::Safety, -(8.0 + 12.0 * share.min(3.0)));
        super::voice::was_robbed(w, v, from, value);
    }
}

/// An hour's looking has ended: for work, a gig or an opening; for a roof, whatever `housing` can find.
pub fn seek_done(w: &mut World, p: PersonId, intent: Intent) {
    match intent {
        Intent::SeekWork => {
            if let Some(o) = best_opening(w, p) {
                if apply_for(w, p, &o) { super::voice::hired(w, p, &o); return; }
            }
            if let Some(g) = best_gig(w, p) {
                if economy::take_gig(w, p, g) {
                    if let Some(gig) = w.gig(g).copied() { w.persons[p.ix()].mind.gig = Some((g, gig.day as u32 * SLOTS_PER_DAY + gig.from as u32)); }
                    return;
                }
            }
            super::voice::no_work(w, p);
        }
        Intent::SeekHome => {
            let h = w.persons[p.ix()].household;
            let before = w.households[h.ix()].housing;
            if seek_home(w, h) && w.households[h.ix()].housing != before { super::voice::housed(w, p); }
        }
        _ => {}
    }
}

/// At kin's or a friend's door, asking for food: whoever of that house is in gives what it is worth their giving
/// (`gift_worth`), a helping at a time, while it is.
pub fn ask(w: &mut World, p: PersonId) {
    let loc = w.persons[p.ix()].loc;
    let mine = w.persons[p.ix()].household;
    let hosts: Vec<PersonId> = w.people_at(loc).iter().copied().filter(|o| w.persons[o.ix()].household != mine && w.is_adult(*o)).collect();
    let Some(host) = hosts.iter().copied().max_by(|a, b| w.persons[a.ix()].affinity(p).total_cmp(&w.persons[b.ix()].affinity(p))) else {
        super::voice::nobody_home(w, p);
        return;
    };
    let gave = give_while_worth(w, host, p);
    if gave > 0.0 { super::voice::given_food(w, p, host, gave); } else { super::voice::refused(w, p, host); }
}

/// Bringing food to someone's house: as much as is worth giving, a helping at a time.
pub fn give(w: &mut World, p: PersonId, to: PersonId) {
    let gave = give_while_worth(w, p, to);
    if gave > 0.0 { super::voice::given_food(w, to, p, gave); }
}

/// Give `to` the best helping while giving it is worth it to `giver`; what was given. Each helping given makes the
/// next worth less to both, so it ends; the count is only a guard.
fn give_while_worth(w: &mut World, giver: PersonId, to: PersonId) -> f32 {
    let (from, into) = (w.persons[giver.ix()].household, w.persons[to.ix()].household);
    if from == into { return 0.0; }
    let mut gave = 0.0;
    for _ in 0..256 {
        let Some((g, q, v)) = best_gift(w, giver, to) else { break };
        if v <= 0.0 { break; }
        let took = economy::take_stock(w, from, g, q);
        if took <= 0.0 { break; }
        economy::give_stock(w, into, g, took);
        gave += took;
    }
    gave
}

// ------------------------------------------------------------ the household's small decisions

/// Night: a household short of a day's living in coin turns to its kin and its members' friends, and the one of
/// them who would give most (`decide::gift`, toward the house's cushion) gives it. Bounded by the poor households,
/// their members' kin and a few friends each.
pub fn kin_help(w: &mut World) {
    let col = w.stats.cost_of_living.max(1e-3);
    let poor: Vec<HouseholdId> = w.households.iter().filter(|h| !h.members.is_empty() && h.money < col * h.members.len() as f32).map(|h| h.id).collect();
    for h in poor {
        let need = crate::decide::cushion(w, &w.households[h.ix()]) - w.households[h.ix()].money;
        let mut best: Option<(f32, PersonId)> = None;
        for m in w.households[h.ix()].members.clone() {
            let per = &w.persons[m.ix()];
            let near = [per.mother, per.father, per.spouse].into_iter().flatten().chain(per.children.iter().take(8).copied()).chain(per.friends.iter().take(8).map(|f| f.id));
            for q in near {
                if !w.persons.get(q.ix()).is_some_and(|o| o.present && o.household != h && w.is_adult(q)) { continue; }
                let g = crate::decide::gift(w, q, m, need);
                if best.is_none_or(|b| g > b.0) { best = Some((g, q)); }
            }
        }
        if let Some((g, q)) = best { if g > 0.01 { let from = w.persons[q.ix()].household; w.transfer(Owner::Household(from), Owner::Household(h), g); } }
    }
}

/// Does the household send this child to their lessons today? The head weighs what a day's schooling is worth
/// (to a parent who cares for family and looks ahead, and more to a child who has had little) against its fee as
/// coin weighs with them; a rule that requires it is a duty they may keep or shirk.
pub fn send_to_lessons(w: &mut World, child: PersonId) -> bool {
    if w.is_rest_day() { return false; }
    let hh = w.persons[child.ix()].household;
    let Some(head) = w.head_of(hh) else { return false };
    super::menu::ensure(w, child);
    let lesson = w.persons[child.ix()].mind.menu.iter().find(|e| menu::is_lesson(w.codex.practice(e.practice))).copied();
    let Some(e) = lesson else { return false };
    let fee = e.price;
    let (pa, ch) = (&w.persons[head.ix()], &w.persons[child.ix()]);
    let worth = crate::decide::daily_scale(w, head) * 0.6 * (0.5 + 0.5 * pa.prefs[Pref::Family]) * (0.5 + 0.5 * pa.prefs[Pref::Patience]) * (0.7 + 0.6 * pa.education) * (1.2 - ch.education);
    let felt = fee * crate::decide::dearness(w, head);
    let can_pay = w.households[hh.ix()].money >= fee * 1.5;
    let mut send = can_pay && worth >= felt;
    if let Some(d) = crate::law::duty(w, child, Action::AttendSchool) {
        if send { crate::law::duty_outcome(w, head, d, true, 0.0); } else if can_pay {
            let shirk = crate::law::would_shirk(w, head, d, (felt - worth).max(0.0));
            crate::law::duty_outcome(w, head, d, !shirk, (felt - worth).max(0.0));
            send = !shirk;
        }
    }
    send
}

/// A child sent to lessons today goes at the lesson's hour. True if they have set out.
pub fn to_lesson(w: &mut World, p: PersonId) -> bool {
    let hour = w.hour();
    let Some(e) = w.persons[p.ix()].mind.menu.iter().find(|e| menu::is_lesson(w.codex.practice(e.practice))).copied() else { return false };
    let pr = w.codex.practice(e.practice);
    let (from, to) = (pr.from_hour, pr.to_hour);
    let place = e.place.unwrap_or(w.map.heart);
    let walk = w.travel_slots_for(p, w.persons[p.ix()].loc, place) as f32 / SLOTS_PER_HOUR as f32;
    if hour + walk < from - 0.01 || hour >= to - 1.0 { return false; }
    w.persons[p.ix()].mind.flags |= flag::SCHOOLED;
    let slots = pr.slots as u32;
    w.persons[p.ix()].mind.intent = Intent::Practice { practice: e.practice, firm: e.firm, host: None, slots: slots as u16 };
    let doing = if w.is_fork() { String::new() } else { super::voice::doing_line(w, p, pr, place, None) };
    set_out(w, p, place, Plan { activity: Activity::Practice(e.practice), slots, doing, arg: 0 });
    true
}

/// A small child with no grown-up of the house at home goes along with one of them. True if they have.
pub fn tag_along(w: &mut World, p: PersonId) -> bool {
    let per = &w.persons[p.ix()];
    let hh = per.household;
    let home = w.home_of(p);
    let day = w.day();
    let adults: Vec<PersonId> = w.households[hh.ix()].members.iter().copied().filter(|m| { let o = &w.persons[m.ix()]; o.present && o.age_on(day) >= 12.0 }).collect();
    // A grown-up of the house (or of the house they are guests of) is at home: they stay.
    if home.is_some_and(|h| w.people_at(h).iter().any(|o| *o != p && w.age(*o) >= 12.0)) { return false; }
    let carer = w.life.hh.get(hh.ix()).and_then(|h| h.minder).filter(|m| adults.contains(m))
        .or(per.mother.filter(|m| adults.contains(m))).or(per.father.filter(|m| adults.contains(m))).or(adults.first().copied());
    let Some(carer) = carer else { return false };
    let at = w.persons[carer.ix()].travel.map(|t| t.to).unwrap_or(w.persons[carer.ix()].loc);
    if Some(at) == home || at == per.loc && per.activity == Activity::Idle && per.loc != home.unwrap_or(per.loc) && false { return false; }
    w.persons[p.ix()].mind.intent = Intent::None;
    let doing = if w.is_fork() { String::new() } else { format!("Along with {} at {}", w.persons[carer.ix()].name, super::voice::place_label(w, at)) };
    // Until the grown-up next moves on (when they will be taken along: see `take_along`).
    let slots = w.persons[carer.ix()].until.saturating_sub(w.slot).clamp(1, 8);
    set_out(w, p, at, Plan { activity: Activity::Idle, slots, doing, arg: 0 });
    true
}

/// A friend to call on: the dearest of them who is at home just now, and where. Bounded by the friend list.
pub fn host_to_visit(w: &World, p: PersonId) -> Option<(PersonId, PlaceId)> {
    let per = &w.persons[p.ix()];
    let mut best: Option<(f32, PersonId, PlaceId)> = None;
    for f in per.friends.iter().take(16) {
        if f.affinity < 0.1 { continue; }
        let Some(o) = w.persons.get(f.id.ix()) else { continue };
        if !o.present || o.household == per.household { continue; }
        let Some(home) = w.home_of(f.id) else { continue };
        // At home and at liberty to receive (not asleep, not held to something).
        if o.loc != home || o.travel.is_some() || !matches!(o.activity, Activity::Idle | Activity::Practice(_)) { continue; }
        let s = f.affinity / (1.0 + 0.01 * super::index::dist(w, per.loc, home) as f32);
        if best.is_none_or(|b| s > b.0) { best = Some((s, f.id, home)); }
    }
    best.map(|(_, f, pl)| (f, pl))
}

/// Below this sustenance the hungry eat from the pocket whatever it holds, however poorly it fills them.
const POCKET_STARVING: f32 = 20.0;
/// A bite from the pocket that fills less than this share of what its goods would give by the household's best
/// way with them is left for that way.
const POCKET_WASTE: f32 = 0.5;

/// At work, off a stint in the field (or a small child along with a grown-up at theirs) and hungry: the cooked meal
/// they carried from home (`Mind::carried`), a bite from the pocket (a practice that can be done anywhere, from
/// the larder: one on their shortlist, or failing that any the custom knows), a meal at a board a step or two away
/// if one is serving, or - for a grown-up with home a step or two away, as field hands went in for their dinner - a
/// hot meal at home. Not if they have eaten in the last couple of hours. True if they have stopped to eat.
pub fn snack(w: &mut World, p: PersonId) -> bool {
    let per = &w.persons[p.ix()];
    if per.wants[Want::Sustenance as usize] > 45.0 { return false; }
    let slot = w.slot;
    if per.mind.recent.iter().any(|(x, s)| slot.saturating_sub(*s) < 2 * SLOTS_PER_HOUR && w.life.index.facts.get(x.ix()).is_some_and(|f| f.meal)) { return false; }
    let hh = per.household;
    let loc = per.loc;
    let money = w.households[hh.ix()].money;
    // A small child along with a grown-up eats from the pocket where they are; they are not sent to a board alone.
    let small = per.age_on(w.day()) < 6.0;
    // From the pocket: what is eaten anywhere, or a plain helping that needs no kit, carried from home and eaten cold.
    // Not what would make a meal several times as filling at home: a handful of grain eaten raw at the bench is
    // the supper it would have made, eaten at a fraction of its worth - unless the hunger cannot wait for evening.
    let sus = |pr: &Practice| pr.yields.iter().filter(|(x, _)| *x == Want::Sustenance).map(|(_, y)| *y).sum::<f32>();
    let starving = per.wants[Want::Sustenance as usize] < POCKET_STARVING;
    let wasted = |pr: &Practice| !starving && pr.inputs.iter().filter(|(g, _)| w.codex.good(*g).class != GoodClass::Service).all(|(g, q)| {
        let here = sus(pr) / q.max(1e-3);
        per.mind.menu.iter().filter(|e| !e.kit_missing && e.practice != pr.id).filter_map(|e| { let x = w.codex.practice(e.practice); x.inputs.iter().find(|(h, _)| h == g).map(|(_, qq)| sus(x) / qq.max(1e-3)) }).any(|best| here < POCKET_WASTE * best)
    });
    let home = w.home_of(p).filter(|h| !small && *h != loc && w.travel_slots_for(p, loc, *h) <= 2);
    let cooked = |pr: &Practice| home.is_some() && pr.venue == Venue::Home && !pr.inputs.is_empty() && pr.slots <= 4
        && pr.kit.iter().all(|k| w.households[hh.ix()].has(*k) >= 0.5)
        && pr.inputs.iter().all(|(g, q)| w.codex.good(*g).class != GoodClass::Service && w.households[hh.ix()].has(*g) >= *q);
    let pocket = |pr: &Practice| matches!(pr.venue, Venue::Anywhere | Venue::Home) && pr.kit.is_empty() && !pr.inputs.is_empty() && pr.slots <= 4
        && pr.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 3.0)
        && pr.inputs.iter().all(|(g, q)| w.codex.good(*g).class != GoodClass::Service && w.households[hh.ix()].has(*g) >= *q)
        && !wasted(pr);
    let mut pick: Option<(PracticeId, PlaceId, Option<FirmId>)> = None;
    for e in &per.mind.menu {
        let pr = w.codex.practice(e.practice);
        if e.kit_missing || !pr.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 3.0) || pr.slots > 4 { continue; }
        match pr.venue {
            Venue::Anywhere | Venue::Home if pocket(pr) || cooked(pr) => {
                // The most filling of what the pocket holds, or of what home a step away has.
                let y: f32 = pr.yields.iter().filter(|(x, _)| *x == Want::Sustenance).map(|(_, y)| *y).sum();
                let better = match pick { Some((q, _, None)) => y > w.codex.practice(q).yields.iter().filter(|(x, _)| *x == Want::Sustenance).map(|(_, y)| *y).sum::<f32>(), Some(_) => false, None => true };
                let at = if pocket(pr) { loc } else { home.unwrap_or(loc) };
                if better { pick = Some((pr.id, at, None)); }
            }
            Venue::At(_) if !small => {
                let (Some(pl), Some(f)) = (e.place, e.firm) else { continue };
                if w.travel_slots_for(p, loc, pl) <= 1 && money >= e.price && serving(w, f, pl) && pick.is_none() { pick = Some((pr.id, pl, Some(f))); }
            }
            _ => {}
        }
    }
    // Bounded by the known practices that answer hunger (a dozen or two): food from the pocket, or a board close by
    // the workplace that is serving.
    if pick.is_none() {
        let age = per.age_on(w.day());
        for id in w.life.index.by_want.get(Want::Sustenance as usize).map(|v| v.as_slice()).unwrap_or(&[]).iter().copied().take(24) {
            let pr = w.codex.practice(id);
            if !super::menu::of_age(pr, age) || !pr.kit.is_empty() || pr.slots > 4 { continue; }
            if pocket(pr) { pick = Some((id, loc, None)); break; }
            let Venue::At(bt) = pr.venue else { continue };
            if small { continue; }
            let Some((g, q)) = pr.inputs.iter().copied().find(|(g, _)| w.codex.good(*g).class == GoodClass::Service) else { continue };
            let Some(o) = offer_at(w, p, g, bt) else { continue };
            if o.price * q <= money && w.travel_slots_for(p, loc, o.place) <= 2 && serving(w, o.firm, o.place) { pick = Some((id, o.place, Some(o.firm))); break; }
        }
    }
    let carried = w.persons[p.ix()].mind.carried.filter(|_| w.home_of(p) != Some(loc)).map(|(x, _)| (x, loc, None));
    let Some((practice, place, firm)) = carried.or(pick) else { return false };
    let pr = w.codex.practice(practice);
    // From the pocket, as much as it takes to see them through (a few handfuls at one sitting, not a bite every
    // quarter hour), as far as the larder goes.
    let mut reps = 1u32;
    if firm.is_none() && carried.is_none() {
        let y: f32 = pr.yields.iter().filter(|(x, _)| *x == Want::Sustenance).map(|(_, y)| *y).sum();
        let hh = &w.households[w.persons[p.ix()].household.ix()];
        let can = pr.inputs.iter().map(|(g, q)| (hh.has(*g) / q.max(1e-3)).floor() as u32).min().unwrap_or(1);
        let want = ((70.0 - w.persons[p.ix()].wants[Want::Sustenance as usize]) / y.max(1.0)).ceil() as u32;
        reps = want.min(can).clamp(1, 6);
    }
    let slots = pr.slots.max(1) as u32 * reps;
    w.persons[p.ix()].mind.intent = Intent::Practice { practice, firm, host: None, slots: slots as u16 };
    let doing = if w.is_fork() { String::new() } else if w.persons[p.ix()].jobs.is_empty() { super::voice::doing_line(w, p, pr, place, None) } else { format!("{} (a break from work)", super::voice::doing_line(w, p, pr, place, None)) };
    set_out(w, p, place, Plan { activity: Activity::Practice(practice), slots, doing, arg: 0 });
    true
}
