//! Entry: who sets up in a trade. Once a week anyone whose household has the means may look at what the town
//! makes and sells, as anyone at market can see it (what a thing lately sold for, how much of it sells, what
//! the recipe takes), and what it wants and cannot have here (buyers turned away, use that went unmet, what the
//! traders bring in) - a good nobody makes yet as much as any other - and reckon what taking up a recipe would
//! bring them, making only what that custom would take at what its buyers pay. Whether to do it is a large
//! decision, weighed in the same terms as every other part of their life: the parts of their wellbeing as they
//! stand, re-reckoned as they expect them to stand with the business (`life::reweigh`). Nothing here says how
//! many firms a trade should have: a margin worth having draws makers until it is not; premises, the land a
//! recipe needs, an overhead too large for one pair of hands, or the law, may keep them out.
//!
//! Someone who runs no business yet weighs taking one up and working it. A household whose grown-ups all run one
//! already may put its coin into another that others work: an outlay now for a return later, weighed as any such
//! outlay is (`decide::venture_surplus`: patience, taste for risk, and a doubt that weighs less the smaller a part
//! of the household's means the outlay is).
//!
//! (Exit is the till's: `manage::till` shuts a firm that cannot pay its way.)
use super::book::*;
use crate::statute::{Act, Action};
use crate::types::*;

/// How far ahead a founder looks, in days.
const HORIZON: f32 = 56.0;
/// A change in wellbeing smaller than this is not worth turning one's life over for.
const WORTH_IT: f32 = 0.01;

/// A trade as it looks this week to anyone thinking of entering it.
#[derive(Clone, Debug)]
struct Trade {
    recipe: RecipeId,
    /// What a unit fetches lately and how much of it sells a day in town.
    price: f32,
    sold: f32,
    /// Custom nobody in town serves, in units a day over the horizon - buyers turned away, use that went unmet, the
    /// stock buyers stand short of, what the traders bring in - and what those buyers pay or bid a unit.
    gap: f32,
    gap_price: f32,
    /// Coins of materials per unit.
    mat: f32,
}

/// Premises to be had for a recipe: a free station in a building of its type (with the land it needs), and the
/// rent asked a day; or a parcel with such a building for sale and its price.
#[derive(Clone, Copy, Debug)]
enum Premises {
    Lease { units: [Option<UnitId>; 4], rent: f32, building: BuildingId },
    Buy { parcel: ParcelId, building: BuildingId, price: f32 },
    /// Empty ground to put the building up on: the land's price (0 if already held) and what raising it is
    /// reckoned to cost, and the stations it would hold.
    Build { parcel: ParcelId, land: f32, cost: f32, units: u32 },
}

/// Days of a founder's horizon lost while premises go up.
const RAISING_DAYS: f32 = 10.0;
/// How far a newcomer's reckoning of a trade may be out, as a share of itself either way.
const DOUBT: f32 = 0.6;

/// No ground on sale that would do: the firm asks those who hold some. A few parcels that would do (on the ground
/// the recipe works, big enough, where the law allows the building and the work), each priced by its holder
/// (`housing::parting_price`); the firm offers what the stations there would clear over its horizon, less the raising
/// where what stands there is not premises for the work, and the deal is struck halfway between where the offer
/// beats the asking (the best such). What stands there and is not of use comes down, and those living in it find
/// roofs elsewhere. The till must hold the price, the raising and the hands' keep, else the firm saves toward it.
fn buy_ground(w: &mut World, firm: FirmId, recipe: RecipeId, sb: &super::book::SkillBook, keep: f32, taken: &mut Vec<ParcelId>) {
    let r = w.codex.recipe(recipe);
    let (kind, site) = (r.building, r.site);
    let t = w.codex.building(kind);
    let (min_w, min_h, per10) = (t.min_size.0 as i32, t.min_size.1 as i32, t.units_per_10);
    let per_station = (sb.year_worth() - sb.cost).max(0.0) * 0.6 * (HORIZON - RAISING_DAYS);
    if per_station <= 0.0 || !materials_to_be_had(w, kind) { return; }
    let cands: Vec<ParcelId> = w.parcels.iter().filter(|p| p.owner != Owner::Firm(firm) && !taken.contains(&p.id) && p.rect.w >= min_w && p.rect.h >= min_h && site.is_none_or(|(res, _)| p.deposit(res) > 0.0)).map(|p| p.id).collect();
    let mut best: Option<(f32, ParcelId, f32, f32, u32)> = None;
    for _ in 0..cands.len().min(8) {
        let p = cands[w.rng.index(cands.len())];
        let Some(ask) = crate::housing::parting_price(w, p) else { continue };
        let pc = &w.parcels[p.ix()];
        let stands = pc.building.map(|b| &w.buildings[b.ix()]).filter(|b| b.standing);
        let fits = stands.is_some_and(|b| b.kind == kind);
        let units = if let (true, Some(b)) = (fits, stands) { b.units.len() as u32 } else { ((per10 * pc.rect.area() as f32 / 10.0).round() as u32).max(1) };
        if crate::law::may_use(w, p, recipe).is_err() || (!fits && crate::law::may_build(w, p, kind, 1, units).is_err()) { continue; }
        let cost = if fits { 0.0 } else { crate::housing::build_cost(w, kind, pc.rect.area() as f32).coins * 1.25 };
        let offer = per_station * units.clamp(1, 3) as f32 - cost;
        if offer > ask && best.as_ref().is_none_or(|b| offer - ask > b.0) { best = Some((offer - ask, p, 0.5 * (offer + ask), cost, units)); }
    }
    let Some((_, parcel, price, cost, units)) = best else { return };
    if w.firms[firm.ix()].cash < price + cost + keep { w.firms[firm.ix()].ext.saving_for = price + cost + keep; return; }
    let Some(p) = w.firms[firm.ix()].manager.or_else(|| w.firms[firm.ix()].staff.first().copied()) else { return };
    let mut act = Act::new(Action::OwnProperty, w.street_of(w.parcels[parcel.ix()].jur), price).parcel(parcel);
    act.units_owned = crate::housing::units_owned(w, Owner::Firm(firm)) + units;
    if !crate::law::attempt(w, p, &act).proceeds() { return; }
    let stood = w.parcels[parcel.ix()].building;
    if !crate::housing::convey(w, parcel, Owner::Firm(firm), price) { return; }
    taken.push(parcel);
    if let Some(b) = stood.filter(|b| w.buildings[b.ix()].standing) {
        if cost <= 0.0 {
            if super::take_site(w, firm, b) && super::add_line(w, firm, recipe, b, units.clamp(1, 3) as u16).is_ok() { w.econ.expanded += 1; }
            return;
        }
        crate::housing::fall(w, b);
    }
    let name = format!("the {} {}", w.firms[firm.ix()].name, w.codex.building(kind).name);
    if crate::housing::build(w, Owner::Firm(firm), parcel, kind, 1, &name).is_ok() { w.econ.raising.push((firm, recipe, parcel, None)); }
}

/// Empty ground to put up premises for a recipe on: a parcel the builder holds or one of a few on sale (drawn
/// at random), big enough for the recipe's building, on the ground it works if it works one, where the law allows
/// the building and the work. The cheapest per station: (parcel, land price, raising cost, stations). Bounded by
/// the draws. `reckon`: only reckoning what it would cost (a firm saving toward it), the parcels on sale drawn by
/// a hash of the holder and the day rather than from the world's dice, which are left as they were.
fn ground(w: &mut World, recipe: RecipeId, holder: Owner, skip: &[ParcelId], reckon: bool) -> Option<(ParcelId, f32, f32, u32)> {
    let r = w.codex.recipe(recipe);
    let (kind, site) = (r.building, r.site);
    if !w.codex.building_known(kind) { return None; }
    // A building whose materials can be had neither in town nor of the traders would stand half-raised for ever.
    if !materials_to_be_had(w, kind) { return None; }
    let t = w.codex.building(kind);
    let (min_w, min_h, per10) = (t.min_size.0 as i32, t.min_size.1 as i32, t.units_per_10);
    let mut cands: Vec<(ParcelId, f32)> = Vec::new();
    if let Some(hd) = w.holdings_of(holder) { for p in hd.parcels.iter().take(4) { cands.push((*p, 0.0)); } }
    let salt = match holder { Owner::Firm(f) => f.0 as u64, Owner::Household(h) => h.0 as u64 + (1 << 20), _ => 0 };
    for k in 0..6u64 {
        if w.housing.for_sale.is_empty() { break; }
        let n = w.housing.for_sale.len();
        let i = if reckon { ((hash01(salt, w.day() as u64, k) * n as f32) as usize).min(n - 1) } else { w.rng.index(n) };
        let p = w.housing.for_sale[i];
        if let Some(a) = w.parcels[p.ix()].ext.ask { if w.parcels[p.ix()].owner != holder && !cands.iter().any(|(x, _)| *x == p) { cands.push((p, a)); } }
    }
    let mut best: Option<(f32, ParcelId, f32, f32, u32)> = None;
    for (p, land) in cands {
        let pc = &w.parcels[p.ix()];
        if pc.building.is_some() || skip.contains(&p) || w.housing.sites.iter().any(|s| s.parcel == p) { continue; }
        if pc.rect.w < min_w || pc.rect.h < min_h { continue; }
        if site.is_some_and(|(res, _)| pc.deposit(res) <= 0.0) { continue; }
        let floor = pc.rect.area() as f32;
        let units = ((per10 * floor / 10.0).round() as u32).max(1);
        if crate::law::may_build(w, p, kind, 1, units).is_err() || crate::law::may_use(w, p, recipe).is_err() { continue; }
        let cost = crate::housing::build_cost(w, kind, floor).coins * 1.25;
        let per = (land + cost) / units.min(4) as f32;
        if best.as_ref().is_none_or(|b| per < b.0) { best = Some((per, p, land, cost, units)); }
    }
    best.map(|(_, p, l, c, u)| (p, l, c, u))
}

/// Whether every material a building of this type is built of is to be had: someone in town sells it, or the
/// traders carry it.
fn materials_to_be_had(w: &World, kind: BuildingTypeId) -> bool {
    w.codex.building(kind).materials.iter().all(|(g, _)| w.econ.sellers.get(g.ix()).is_some_and(|v| !v.is_empty()) || super::trade::import_ask(w, *g).is_some())
}

/// The week's board: every recipe known to the town that yields something people buy, with its going terms.
fn board(w: &World) -> Vec<Trade> {
    let mut out = Vec::new();
    // Custom the town's sellers turned away a day, and its worth at their asking (one pass over firms).
    let n = w.codex.goods.len();
    let mut lost = vec![(0.0f32, 0.0f32); n];
    for f in w.firms.iter().filter(|f| f.open) {
        for b in &f.ext.goods { if let Some(x) = lost.get_mut(b.good.ix()) { x.0 += b.lost; x.1 += b.lost * b.base; } }
    }
    for r in &w.codex.recipes {
        if !w.codex.recipe_known(r.id) || !w.codex.building_known(r.building) || r.outputs.is_empty() { continue; }
        if Some(r.outputs[0].0) == w.codex.lending { continue; }
        let g = r.outputs[0].0;
        let price = super::market_price(w, g);
        let sold = w.stats.sold.get(g.ix()).copied().unwrap_or(0.0);
        let mut mat = 0.0;
        for (i, q) in &r.inputs { mat += q * w.codex.thrift(r.id, *i) * super::market_price(w, *i); }
        let (all, _) = batch_hours(r);
        for (t, q) in &r.tools { mat += q * (all / 8.0) / w.codex.good(*t).life_days.max(1.0) * super::market_price(w, *t); }
        let y = yield_per_batch(w, r, season_mean(w, r));
        if y <= 0.0 { continue; }
        let wx = w.econ.wants.get(g.ix()).copied().unwrap_or_default();
        let (l, lv) = lost[g.ix()];
        let short = wx.short / HORIZON;
        let gap = l + wx.flow + short + wx.imported;
        let value = lv + (wx.flow + short) * wx.bid + wx.imported * wx.import_price;
        let gap_price = if gap > 1e-6 { value / gap } else { price };
        out.push(Trade { recipe: r.id, price, sold, gap, gap_price, mat: mat / y });
    }
    out
}

/// What someone setting up would expect to clear in a day with `hands` hired besides themselves, making only what
/// sells: first the custom nobody in town serves, at what those buyers pay or bid; then as much more as pays of the
/// custom that buys here already (the same custom spread over more goods, so each unit more fetches less) or of what
/// the traders would take at their bid; less materials and the hands' wages at the going rate. (`works`: the
/// founder works at the bench unpaid; else every pair of hands is hired.) Returns (clear, price, units sold a day).
fn prospect(w: &World, t: &Trade, hands: u32, stations: u32, works: bool) -> (f32, f32, f32) {
    let r = w.codex.recipe(t.recipe);
    let (all, _) = batch_hours(r);
    let tm = standard_terms(w, r, None);
    let h = hours_a_day(&tm);
    let n = (1 + hands).min(stations.max(1)) as f32;
    let per_hour = yield_per_batch(w, r, season_mean(w, r)) / all * 0.8;
    let made = ((n * h - r.overhead_hours).max(0.0)) * per_hour;
    if made <= 0.0 { return (f32::MIN, 0.0, 0.0); }
    let s1 = made.min(t.gap);
    let room = made - s1;
    let custom = t.sold.max(0.2);
    // Of the custom already served: more until the next unit fetches no more than its materials.
    let x = if t.mat > 1e-6 { room.min((custom * ((t.price / t.mat).sqrt() - 1.0)).max(0.0)) } else { room };
    let p_local = t.price * custom / (custom + x);
    let mut extra = (x, x * (p_local - t.mat), p_local);
    if let Some(bid) = super::trade::export_bid(w, r.outputs[0].0) { if (bid - t.mat) * room > extra.1 { extra = (room, (bid - t.mat) * room, bid); } }
    let wage = w.stats.wage.get(r.labour[0].0.ix()).copied().filter(|x| *x > 0.0).unwrap_or(w.stats.median_wage);
    let sells = s1 + extra.0;
    let p = if sells > 1e-6 { (s1 * t.gap_price + extra.0 * extra.2) / sells } else { t.price };
    (s1 * (t.gap_price - t.mat) + extra.1 - (hands + u32::from(!works)) as f32 * wage * h, p, sells)
}

/// Free premises for a recipe, from a list of vacant units made for the week.
fn premises(w: &World, r: RecipeId, vacant: &[(BuildingId, UnitId)], for_sale: &[(BuildingId, ParcelId, f32)], who: HouseholdId) -> Option<Premises> {
    let rec = w.codex.recipe(r);
    let ok = |b: BuildingId| {
        let bl = &w.buildings[b.ix()];
        bl.standing && bl.kind == rec.building && rec.site.is_none_or(|(res, _)| w.parcels[bl.parcel.ix()].deposit(res) > 0.0) && crate::law::may_use(w, bl.parcel, r).is_ok()
    };
    let mut lease: Option<Premises> = None;
    for (b, u) in vacant.iter().filter(|(b, _)| ok(*b)) {
        if w.buildings[b.ix()].owner == Owner::Household(who) { continue; }
        match &mut lease {
            Some(Premises::Lease { units, building, rent }) if *building == *b => {
                if let Some(slot) = units.iter_mut().find(|x| x.is_none()) { *slot = Some(*u); *rent += w.units[u.ix()].ask.max(0.0); }
            }
            None => lease = Some(Premises::Lease { units: [Some(*u), None, None, None], rent: w.units[u.ix()].ask.max(0.0), building: *b }),
            _ => {}
        }
    }
    let buy = for_sale.iter().filter(|(b, _, _)| ok(*b)).min_by(|a, b| a.2.total_cmp(&b.2)).map(|(b, p, price)| Premises::Buy { parcel: *p, building: *b, price: *price });
    match (lease, buy) { (Some(l), _) => Some(l), (None, b) => b }
}

/// The weekly look: walks households once (a week), and for the few who look this week, the board.
pub fn week(w: &mut World) {
    expand(w);
    let mut trades = board(w);
    if trades.is_empty() { return; }
    // Vacant stations, stalls and offices, and parcels with a building for sale, as the week finds them.
    let mut vacant: Vec<(BuildingId, UnitId)> = Vec::new();
    for u in &w.units {
        if u.tenure != Tenure::Vacant || matches!(u.kind, UnitKind::Dwelling | UnitKind::Room) { continue; }
        if w.buildings[u.building.ix()].standing { vacant.push((u.building, u.id)); }
    }
    let for_sale: Vec<(BuildingId, ParcelId, f32)> = w.housing.for_sale.iter().filter_map(|p| {
        let pc = w.parcels.get(p.ix())?;
        let b = pc.building?;
        Some((b, *p, pc.ext.ask?))
    }).collect();
    let col = w.stats.cost_of_living.max(0.01);
    let mut taken: Vec<ParcelId> = Vec::new();
    for hi in 0..w.households.len() {
        let h = HouseholdId(hi as u32);
        if w.households[hi].members.is_empty() { continue; }
        // A few households look each week (an idle hour's thought): one in eight, and only those with some means.
        if !w.rng.chance(0.125) { continue; }
        let hh = &w.households[hi];
        let means = hh.money + hh.deposited() - crate::decide::cushion(w, hh);
        if means <= 10.0 * col { continue; }
        let owns = |p: &PersonId| w.persons[p.ix()].jobs.iter().any(|e| e.owner);
        let Some(p) = w.adults_of(h).into_iter().min_by_key(|p| (owns(p), w.persons[p.ix()].jobs.len(), p.0)) else { continue };
        // Whoever runs no business yet would work it; else the house puts its coin in and hires every hand.
        let works = !owns(&p);
        // Three trades off the board, the best of them as this person reckons.
        let mut best: Option<(f32, usize, u32, Premises, f32, f32)> = None;
        // Custom going unserved is talked of: the first trade they weigh is one they heard was short (drawn by the
        // worth of what goes unserved), the others any off the board.
        let unserved: f32 = trades.iter().map(|t| t.gap * t.gap_price).sum();
        for k in 0..3 {
            let mut i = w.rng.index(trades.len());
            if k == 0 && unserved > 0.0 {
                let mut x = w.rng.f32() * unserved;
                if let Some(j) = trades.iter().position(|t| { x -= t.gap * t.gap_price; x <= 0.0 }) { i = j; }
            }
            let recipe = trades[i].recipe;
            // Premises to let or to buy; failing those, ground to build on.
            let prem = match premises(w, recipe, &vacant, &for_sale, h) {
                Some(x) => x,
                None => match ground(w, recipe, Owner::Household(h), &taken, false) { Some((parcel, land, cost, units)) => Premises::Build { parcel, land, cost, units }, None => continue },
            };
            let t = &trades[i];
            let (cost, stations) = match prem {
                Premises::Lease { units, rent, .. } => (rent * HORIZON, units.iter().flatten().count() as u32),
                Premises::Buy { price, building, .. } => (price, w.buildings[building.ix()].units.len().max(1) as u32),
                Premises::Build { land, cost, units, .. } => (land + cost, units),
            };
            let mut pick = (f32::MIN, 0u32, 0.0, 0.0);
            for hands in 0..stations.min(4) { let (c, px, sells) = prospect(w, t, hands, stations, works); if c > pick.0 { pick = (c, hands, px, sells); } }
            // Nothing comes in while the building goes up.
            let raising = matches!(prem, Premises::Build { .. });
            if raising { pick.0 *= 1.0 - RAISING_DAYS / HORIZON; }
            let stake = cost.min(means) + (pick.1 + u32::from(!works)) as f32 * w.stats.median_wage * 40.0;
            if stake > means { continue; }
            // What comes back of the outlay besides the takings: premises bought or put up can be sold again.
            let back = match prem { Premises::Lease { .. } => 0.0, Premises::Buy { price, .. } => price, Premises::Build { land, cost, .. } => land + 0.8 * cost };
            let gain = if works { appeal(w, p, pick.0, stake, (cost - back).max(0.0)) } else {
                let wait = 0.5 * HORIZON + if raising { RAISING_DAYS } else { 0.0 };
                crate::decide::venture_surplus(w, p, pick.0.max(0.0) * HORIZON + back + (stake - cost.min(means)), DOUBT, stake, wait) / stake.max(1.0)
            };
            let enough = if works { WORTH_IT } else { 0.0 };
            if gain > enough && best.as_ref().is_none_or(|b| gain > b.0) { best = Some((gain, i, pick.1, prem, pick.2, pick.3)); }
        }
        let Some((_, i, hands, prem, px, sells)) = best else { continue };
        // Whatever this founder takes is no longer free for the next.
        match prem {
            Premises::Lease { units, .. } => vacant.retain(|(_, u)| !units.contains(&Some(*u))),
            Premises::Buy { building, .. } => vacant.retain(|(b, _)| *b != building),
            Premises::Build { parcel, .. } => taken.push(parcel),
        }
        found(w, p, &trades[i], hands, prem, px, sells, works);
        // Custom this founder means to serve is no longer there for the next.
        let g = w.codex.recipe(trades[i].recipe).outputs[0].0;
        for t in trades.iter_mut().filter(|t| w.codex.recipe(t.recipe).outputs[0].0 == g) { let s1 = sells.min(t.gap); t.gap -= s1; t.sold += sells - s1; }
    }
}

/// How taking up a trade would change a person's wellbeing as they reckon it: the profit over the horizon, the
/// stake they might lose (weighed by how they mind risk), the hours given up from a job or from leisure, and the
/// standing of having a business, through `life::reweigh`.
fn appeal(w: &World, p: PersonId, clear: f32, stake: f32, sunk: f32) -> f32 {
    let per = &w.persons[p.ix()];
    let h = &w.households[per.household.ix()];
    let adults = w.adults_of(per.household).len().max(1) as f32;
    let col = w.stats.cost_of_living.max(0.01);
    let wage_now: f32 = per.jobs.iter().map(|e| e.wage * hours_a_day(&e.terms)).sum();
    let risk = per.prefs[Pref::Risk];
    let wealth = (h.money + h.deposited()) / adults;
    let after = wealth + (clear - wage_now) * HORIZON / adults - sunk / adults - (1.0 - risk) * stake * 0.5 / adults;
    let mut parts = per.wellbeing.parts;
    let before = crate::life::reweigh(&per.prefs, parts).total;
    parts[Pref::Wealth as usize] += crate::life::wealth_part(after, col) - crate::life::wealth_part(wealth, col);
    parts[Pref::Esteem as usize] += 0.03;
    parts[Pref::Autonomy as usize] += 0.03;
    if per.jobs.is_empty() { parts[Pref::Leisure as usize] -= 0.04; }
    crate::life::reweigh(&per.prefs, parts).total - before
}

/// Set up: the firm, its premises, its line, the founder's stake and own place in it, its first prices. Each
/// step asks the law; a refusal anywhere and nothing is founded.
fn found(w: &mut World, p: PersonId, t: &Trade, hands: u32, prem: Premises, px: f32, sells: f32, works: bool) {
    let r = w.codex.recipe(t.recipe).clone();
    let h = w.persons[p.ix()].household;
    let building = match prem { Premises::Lease { building, .. } | Premises::Buy { building, .. } => Some(building), Premises::Build { .. } => None };
    let parcel = match (prem, building) { (Premises::Build { parcel, .. }, _) => parcel, (_, Some(b)) => w.buildings[b.ix()].parcel, _ => return };
    let place = match building { Some(b) => w.buildings[b.ix()].place, None => w.street_of(w.parcels[parcel.ix()].jur) };
    let good = r.outputs[0].0;
    let mut act = Act::new(Action::Produce, place, (px * 0.2).max(0.01)).recipe(t.recipe);
    act.good = Some(good);
    act.building = building;
    act.parcel = Some(parcel);
    if !crate::law::attempt(w, p, &act).proceeds() { return; }
    let mut own = Act::new(Action::OwnProperty, place, (px * 0.2).max(0.01));
    own.building = building;
    own.parcel = Some(parcel);
    own.units_owned = crate::housing::units_owned(w, Owner::Household(h)) + 1;
    own.good = Some(good);
    own.share_of_market = 0.0;
    if !crate::law::attempt(w, p, &own).proceeds() { return; }
    let name = format!("{} {}", w.households[h.ix()].name, capital(w.codex.role_of(r.labour[0].0)));
    let firm = super::found_firm(w, &format!("{name}s"), FirmKind::Private, vec![(Owner::Household(h), 1.0)], works.then_some(p));
    let (building, stations) = match prem {
        Premises::Build { parcel, land, cost, .. } => {
            // The founder puts the land and the raising into the firm; the firm buys the ground and builds, and
            // opens its line when the building stands (`expand`).
            // (Someone putting coin into work others will do puts in the hands' first fortnight too: nobody is
            // there to bring it in when the building stands.)
            let keep = if works { 0.0 } else { w.stats.median_wage * 8.0 * 14.0 * (1 + hands) as f32 };
            let put = (land + cost + keep).min(w.households[h.ix()].money);
            w.transfer(Owner::Household(h), Owner::Firm(firm), put);
            let held = w.parcels[parcel.ix()].owner == Owner::Firm(firm) || crate::housing::convey(w, parcel, Owner::Firm(firm), land);
            let name = format!("the {} {}", w.households[h.ix()].name, w.codex.building(r.building).name);
            if !held || crate::housing::build(w, Owner::Firm(firm), parcel, r.building, 1, &name).is_err() { super::close_firm(w, firm, "it never opened"); return; }
            w.econ.raising.push((firm, t.recipe, parcel, works.then_some(p)));
            let f = &mut w.firms[firm.ix()];
            // Nobody manages it from the bench until there is a bench (the founder takes it on when it opens).
            f.manager = None;
            f.set_price(good, px.max(t.mat * 1.1));
            f.ext.good(good).base = px.max(t.mat * 1.1);
            f.ext.good(good).sales = sells;
            f.ext.plan_hands = (1 + hands) as u16;
            w.econ.founded += 1;
            if !w.is_fork() {
                let what = r.name.clone();
                w.note(p, "work", format!("Bought ground to build on, to take up {what}."));
            }
            return;
        }
        Premises::Lease { units, rent, building } => {
            let n = units.iter().flatten().count().max(1) as f32;
            let mut got = 0;
            for u in units.into_iter().flatten() { if crate::housing::lease(w, u, firm, rent / n) { got += 1; } }
            (building, got)
        }
        Premises::Buy { parcel, price, building } => {
            // The founder puts the price into the firm, and the firm buys the place.
            w.transfer(Owner::Household(h), Owner::Firm(firm), price);
            if !crate::housing::convey(w, parcel, Owner::Firm(firm), price) { (building, 0) } else {
                super::take_site(w, firm, building);
                (building, w.buildings[building.ix()].units.len().max(1) as u32)
            }
        }
    };
    if stations == 0 || super::add_line(w, firm, t.recipe, building, stations as u16).is_err() { super::close_firm(w, firm, "it never opened"); return; }
    open_line(w, firm, p, &r, hands, px, t.mat, works);
    w.firms[firm.ix()].ext.good(good).sales = sells;
    w.econ.founded += 1;
    if !w.is_fork() {
        let (who, what) = (w.persons[p.ix()].full_name(), r.name.clone());
        let at = w.buildings[building.ix()].name.clone();
        if works {
            w.chronicle_about("economy", format!("{} has set up at {} to do {}.", who, at, what), vec![p], None);
            w.note(p, "work", format!("Set up on my own account: {} at {}.", what, at));
        } else {
            w.chronicle_about("economy", format!("{} has put money into {} at {}.", who, what, at), vec![p], None);
            w.note(p, "work", format!("Put money into {} at {}, for others to work.", what, at));
        }
    }
}

/// A new firm's line is open: the founder's stake, the founder at the bench (if they work it), the wage and price
/// it starts from, and the custom it reckons on until custom shows otherwise.
fn open_line(w: &mut World, firm: FirmId, p: PersonId, r: &crate::codex::Recipe, hands: u32, px: f32, mat: f32, works: bool) {
    let h = w.persons[p.ix()].household;
    let good = r.outputs[0].0;
    let stake = (w.stats.median_wage * 8.0 * 14.0 * (1 + hands) as f32).min(w.households[h.ix()].money * 0.6);
    w.transfer(Owner::Household(h), Owner::Firm(firm), stake);
    let terms = standard_terms(w, &r, None);
    if works {
        // The founder gives up whatever clashes with their own hours there.
        let day = w.day();
        let clash: Vec<FirmId> = w.persons[p.ix()].jobs.iter().filter(|e| e.terms.clashes(&terms, day) || terms.clashes(&e.terms, day)).map(|e| e.firm).collect();
        for c in clash { super::leave_engagement(w, p, c, "set up on their own"); }
        super::engage(w, firm, p, r.labour[0].0, terms, 0.0, true);
        if w.firms[firm.ix()].manager.is_none() { w.firms[firm.ix()].manager = Some(p); }
    }
    let wage = w.stats.wage.get(r.labour[0].0.ix()).copied().filter(|x| *x > 0.0).unwrap_or(w.stats.median_wage);
    let f = &mut w.firms[firm.ix()];
    if px > 0.0 {
        f.set_price(good, px.max(mat * 1.1));
        f.ext.good(good).base = px.max(mat * 1.1);
    }
    f.set_wage(r.labour[0].0, wage);
    f.ext.skill(r.labour[0].0).base = wage;
    f.ext.plan_hands = (1 + hands) as u16;
}
fn capital(s: &str) -> String { let mut c = s.chars(); match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() } }

/// Premises a firm had put up that now stand: the firm takes the building and opens its line there (and a
/// founder waiting on it goes to work). Those whose firm has shut, or whose site is gone, are dropped. Bounded by
/// the list (a handful).
fn take_up_raised(w: &mut World) {
    let mut keep = Vec::with_capacity(w.econ.raising.len());
    let list = std::mem::take(&mut w.econ.raising);
    for (firm, recipe, parcel, founder) in list {
        if !w.firms.get(firm.ix()).is_some_and(|f| f.open) { continue; }
        let Some(b) = w.parcels[parcel.ix()].building else {
            if w.housing.sites.iter().any(|s| s.parcel == parcel && s.owner == Owner::Firm(firm)) { keep.push((firm, recipe, parcel, founder)); }
            continue;
        };
        if !w.buildings[b.ix()].standing || w.parcels[parcel.ix()].owner != Owner::Firm(firm) { continue; }
        let stations = w.buildings[b.ix()].units.len().max(1) as u16;
        super::take_site(w, firm, b);
        if super::add_line(w, firm, recipe, b, stations).is_err() { continue; }
        w.econ.raised += 1;
        let r = w.codex.recipe(recipe).clone();
        if let Some(p) = founder.filter(|p| w.persons.get(p.ix()).is_some_and(|x| x.present) && !w.persons[p.ix()].jobs.iter().any(|e| e.firm == firm)) {
            let hands = w.firms[firm.ix()].ext.plan_hands.saturating_sub(1) as u32;
            open_line(w, firm, p, &r, hands, 0.0, 0.0, true);
        }
        if !w.is_fork() {
            let (who, what, at) = (w.firms[firm.ix()].name.clone(), r.name.clone(), w.buildings[b.ix()].name.clone());
            w.chronicle("economy", format!("{who} has opened {at}, to do {what}."));
        }
    }
    w.econ.raising.extend(keep);
}

/// Growth: a firm whose every station in a craft is manned, whose next hand there would plainly pay (what they
/// would add to the takings beating what they would cost by a fifth, as its own books reckon both) and whose
/// till could keep that hand a fortnight (and the rest half a week), takes one more station - a vacant unit in the same building if there
/// is one, else one in another building fit for the work (a new site). With none to be had, a firm whose margin
/// would pay for the building within its horizon puts one up on ground of its own or ground on sale. Nothing
/// says how large a firm should grow: premises, the ground a recipe draws on, the cost of building, and the law
/// limit it as they limit entry.
pub fn expand(w: &mut World) {
    let day = w.day();
    take_up_raised(w);
    let mut vacant: Vec<(BuildingId, UnitId)> = Vec::new();
    for u in &w.units {
        if u.tenure != Tenure::Vacant || matches!(u.kind, UnitKind::Dwelling | UnitKind::Room) { continue; }
        if w.buildings[u.building.ix()].standing { vacant.push((u.building, u.id)); }
    }
    let mut taken: Vec<ParcelId> = Vec::new();
    for fi in 0..w.firms.len() {
        let was_saving = std::mem::take(&mut w.firms[fi].ext.saving_for);
        let f = &w.firms[fi];
        if !f.open || f.is_agency() || f.ext.suspended || f.lines.is_empty() || day - f.founded_day < 14 { continue; }
        let firm = f.id;
        let mut pick: Option<(RecipeId, BuildingId, u16, bool)> = None;
        for l in &f.lines {
            let r = w.codex.recipe(l.recipe);
            let s = r.labour[0].0;
            let Some(sb) = f.ext.skills.iter().find(|b| b.skill == s) else { continue };
            // Out of its season a seasonal line has let its hands go and its books say little of the next: a firm
            // that was saving toward a building for it goes on saving until the season tells it again (else the
            // till pays out in the lean months what the harvest put by, and it never gets there).
            if was_saving > 0.0 && season_now(w, r) < 0.7 * season_mean(w, r) {
                w.firms[fi].ext.saving_for = was_saving;
                break;
            }
            // (A seasonal line weighs a hand over its year: the ground is worked through the next harvest.)
            if sb.hands < sb.stations || sb.year_worth() <= 1.2 * sb.cost || sb.cost <= 0.0 { continue; }
            let can_keep = f.cash >= sb.cost * (14.0 + 3.5 * sb.hands as f32);
            pick = Some((l.recipe, l.site, l.stations, can_keep));
            break;
        }
        let Some((recipe, site, stations, can_keep)) = pick else { continue };
        let rec = w.codex.recipe(recipe);
        let fits = |b: BuildingId| {
            let bl = &w.buildings[b.ix()];
            bl.standing && bl.kind == rec.building && rec.site.is_none_or(|(res, _)| w.parcels[bl.parcel.ix()].deposit(res) > 0.0) && crate::law::may_use(w, bl.parcel, recipe).is_ok()
        };
        let Some(i) = vacant.iter().position(|(b, _)| *b == site).or_else(|| vacant.iter().position(|(b, _)| fits(*b))) else {
            raise(w, firm, recipe, &mut taken);
            continue;
        };
        if !can_keep { continue; }
        let (building, unit) = vacant.swap_remove(i);
        let rent = w.units[unit.ix()].ask.max(0.0);
        if !crate::housing::lease(w, unit, firm, rent) { continue; }
        let n = if building == site { stations + 1 } else { 1 };
        if super::add_line(w, firm, recipe, building, n).is_err() { continue; }
        w.econ.expanded += 1;
    }
}

/// No station to be had for a firm that would grow: it weighs putting up a building of its own. What the next
/// hands would clear (their worth at the margin over their cost, as its books reckon both, for the stations the
/// building would hold, a few at most) over the horizon, less the days it stands half built, against the land and
/// the raising; and the till must hold the whole, a fortnight's wage for the new hand and half a week's for the
/// rest besides. One building at a time. Where it would pay but the till cannot hold it yet, the firm keeps back
/// from its owners what it lacks (`FirmExt::saving_for`, read by `manage::till`) until it can.
fn raise(w: &mut World, firm: FirmId, recipe: RecipeId, taken: &mut Vec<ParcelId>) {
    if w.econ.raising.iter().any(|(f, ..)| *f == firm) { return; }
    let s = w.codex.recipe(recipe).labour[0].0;
    let Some(sb) = w.firms[firm.ix()].ext.skills.iter().find(|b| b.skill == s).cloned() else { return };
    let cash = w.firms[firm.ix()].cash;
    let keep = sb.cost * (14.0 + 3.5 * sb.hands as f32);
    let g = ground(w, recipe, Owner::Firm(firm), taken, cash < keep);
    let Some((parcel, land, cost, units)) = g else { buy_ground(w, firm, recipe, &sb, keep, taken); return };
    let clear = (sb.year_worth() - sb.cost).max(0.0) * 0.6 * units.min(3) as f32 * (HORIZON - RAISING_DAYS);
    if clear < land + cost { return; }
    // (What it keeps back is all it must hold before it builds: the land, the raising and the hands' keep - else the
    // till pays out what lies beyond the land and the raising, and the firm never gets there.)
    if cash < land + cost + keep { w.firms[firm.ix()].ext.saving_for = land + cost + keep; return; }
    let Some(p) = w.firms[firm.ix()].manager.or_else(|| w.firms[firm.ix()].staff.first().copied()) else { return };
    if land > 0.0 {
        let place = w.street_of(w.parcels[parcel.ix()].jur);
        let mut act = Act::new(Action::OwnProperty, place, land).parcel(parcel);
        act.units_owned = crate::housing::units_owned(w, Owner::Firm(firm)) + units;
        if !crate::law::attempt(w, p, &act).proceeds() { return; }
        if !crate::housing::convey(w, parcel, Owner::Firm(firm), land) { return; }
    }
    taken.push(parcel);
    let name = format!("the {} {}", w.firms[firm.ix()].name, w.codex.building(w.codex.recipe(recipe).building).name);
    if crate::housing::build(w, Owner::Firm(firm), parcel, w.codex.recipe(recipe).building, 1, &name).is_ok() {
        w.econ.raising.push((firm, recipe, parcel, None));
    }
}
