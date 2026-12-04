//! Entry: who sets up in a trade. Once a week anyone whose household has the means may look at what the town
//! makes and sells, as anyone at market can see it (what a thing lately sold for, how much of it sells, what
//! the recipe takes), and reckon what taking up a recipe would bring them. Whether to do it is a large
//! decision, weighed in the same terms as every other part of their life: the parts of their wellbeing as they
//! stand, re-reckoned as they expect them to stand with the business (`life::reweigh`). Nothing here says how
//! many firms a trade should have: a margin worth having draws makers until it is not; premises, the land a
//! recipe needs, an overhead too large for one pair of hands, or the law, may keep them out.
//!
//! (Exit is the till's: `manage::till` shuts a firm that cannot pay its way.)
use super::book::*;
use crate::codex::{BuildingClass, GoodClass};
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
    /// Coins of materials per unit.
    mat: f32,
}

/// Premises to be had for a recipe: a free station in a building of its type (with the land it needs), and the
/// rent asked a day; or a parcel with such a building for sale and its price.
#[derive(Clone, Copy, Debug)]
enum Premises { Lease { units: [Option<UnitId>; 4], rent: f32, building: BuildingId }, Buy { parcel: ParcelId, building: BuildingId, price: f32 } }

/// The week's board: every recipe known to the town that yields something people buy, with its going terms.
fn board(w: &World) -> Vec<Trade> {
    let mut out = Vec::new();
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
        out.push(Trade { recipe: r.id, price, sold, mat: mat / y });
    }
    out
}

/// What someone setting up would expect to clear in a day with `hands` hired besides themselves: what they would
/// make between them, sold at what it fetches once that is added to what already sells (the same custom spread
/// over more goods; never less than the traders give), less materials and the hands' wages at the going rate.
fn prospect(w: &World, t: &Trade, hands: u32, stations: u32) -> (f32, f32) {
    let r = w.codex.recipe(t.recipe);
    let (all, _) = batch_hours(r);
    let tm = standard_terms(w, r, None);
    let h = hours_a_day(&tm);
    let n = (1 + hands).min(stations.max(1)) as f32;
    let per_hour = yield_per_batch(w, r, season_mean(w, r)) / all * 0.8;
    let made = ((n * h - r.overhead_hours).max(0.0)) * per_hour;
    if made <= 0.0 { return (f32::MIN, 0.0); }
    let custom = t.sold.max(0.2);
    let mut p = t.price * custom / (custom + made);
    if let Some(bid) = super::trade::export_bid(w, r.outputs[0].0) { p = p.max(bid); }
    let wage = w.stats.wage.get(r.labour[0].0.ix()).copied().filter(|x| *x > 0.0).unwrap_or(w.stats.median_wage);
    (made * (p - t.mat) - hands as f32 * wage * h, p)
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
    let trades = board(w);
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
    for hi in 0..w.households.len() {
        let h = HouseholdId(hi as u32);
        if w.households[hi].members.is_empty() { continue; }
        // A few households look each week (an idle hour's thought): one in eight, and only those with some means.
        if !w.rng.chance(0.125) { continue; }
        let hh = &w.households[hi];
        let means = hh.money + hh.deposited() - crate::decide::cushion(w, hh);
        if means <= 10.0 * col { continue; }
        let Some(p) = w.adults_of(h).into_iter().filter(|p| !w.persons[p.ix()].jobs.iter().any(|e| e.owner)).min_by_key(|p| (w.persons[p.ix()].jobs.len(), p.0)) else { continue };
        // Three trades off the board, the best of them as this person reckons.
        let mut best: Option<(f32, usize, u32, Premises, f32)> = None;
        for k in 0..3 {
            let i = w.rng.index(trades.len());
            let t = &trades[i];
            let Some(prem) = premises(w, t.recipe, &vacant, &for_sale, h) else { continue };
            let _ = k;
            let (cost, stations) = match prem { Premises::Lease { units, rent, .. } => (rent * HORIZON, units.iter().flatten().count() as u32), Premises::Buy { price, building, .. } => (price, w.buildings[building.ix()].units.len().max(1) as u32) };
            let mut pick = (f32::MIN, 0u32, 0.0);
            for hands in 0..stations.min(4) { let (c, px) = prospect(w, t, hands, stations); if c > pick.0 { pick = (c, hands, px); } }
            let stake = cost.min(means) + pick.1 as f32 * w.stats.median_wage * 40.0;
            if stake > means { continue; }
            let gain = appeal(w, p, pick.0, stake, cost);
            if gain > WORTH_IT && best.as_ref().is_none_or(|b| gain > b.0) { best = Some((gain, i, pick.1, prem, pick.2)); }
        }
        let Some((_, i, hands, prem, px)) = best else { continue };
        // Whatever this founder takes is no longer free for the next.
        match prem {
            Premises::Lease { units, .. } => vacant.retain(|(_, u)| !units.contains(&Some(*u))),
            Premises::Buy { building, .. } => vacant.retain(|(b, _)| *b != building),
        }
        found(w, p, &trades[i], hands, prem, px);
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
fn found(w: &mut World, p: PersonId, t: &Trade, hands: u32, prem: Premises, px: f32) {
    let r = w.codex.recipe(t.recipe).clone();
    let h = w.persons[p.ix()].household;
    let building = match prem { Premises::Lease { building, .. } | Premises::Buy { building, .. } => building };
    let place = w.buildings[building.ix()].place;
    let good = r.outputs[0].0;
    let mut act = Act::new(Action::Produce, place, (px * 0.2).max(0.01)).recipe(t.recipe);
    act.good = Some(good);
    act.building = Some(building);
    act.parcel = Some(w.buildings[building.ix()].parcel);
    if !crate::law::attempt(w, p, &act).proceeds() { return; }
    let mut own = Act::new(Action::OwnProperty, place, (px * 0.2).max(0.01));
    own.building = Some(building);
    own.units_owned = crate::housing::units_owned(w, Owner::Household(h)) + 1;
    own.good = Some(good);
    own.share_of_market = 0.0;
    if !crate::law::attempt(w, p, &own).proceeds() { return; }
    let name = format!("{} {}", w.households[h.ix()].name, capital(w.codex.role_of(r.labour[0].0)));
    let firm = super::found_firm(w, &format!("{name}s"), FirmKind::Private, vec![(Owner::Household(h), 1.0)], Some(p));
    let stations = match prem {
        Premises::Lease { units, rent, .. } => {
            let n = units.iter().flatten().count().max(1) as f32;
            let mut got = 0;
            for u in units.into_iter().flatten() { if crate::housing::lease(w, u, firm, rent / n) { got += 1; } }
            got
        }
        Premises::Buy { parcel, price, .. } => {
            // The founder puts the price into the firm, and the firm buys the place.
            w.transfer(Owner::Household(h), Owner::Firm(firm), price);
            if !crate::housing::convey(w, parcel, Owner::Firm(firm), price) { 0 } else {
                super::take_site(w, firm, building);
                w.buildings[building.ix()].units.len().max(1) as u32
            }
        }
    };
    if stations == 0 || super::add_line(w, firm, t.recipe, building, stations as u16).is_err() { super::close_firm(w, firm, "it never opened"); return; }
    let stake = (w.stats.median_wage * 8.0 * 14.0 * (1 + hands) as f32).min(w.households[h.ix()].money * 0.6);
    w.transfer(Owner::Household(h), Owner::Firm(firm), stake);
    let terms = standard_terms(w, &r, None);
    // The founder gives up whatever clashes with their own hours there.
    let day = w.day();
    let clash: Vec<FirmId> = w.persons[p.ix()].jobs.iter().filter(|e| e.terms.clashes(&terms, day) || terms.clashes(&e.terms, day)).map(|e| e.firm).collect();
    for c in clash { super::leave_engagement(w, p, c, "set up on their own"); }
    super::engage(w, firm, p, r.labour[0].0, terms, 0.0, true);
    let wage = w.stats.wage.get(r.labour[0].0.ix()).copied().filter(|x| *x > 0.0).unwrap_or(w.stats.median_wage);
    let f = &mut w.firms[firm.ix()];
    f.set_price(good, px.max(t.mat * 1.1));
    f.ext.good(good).base = px.max(t.mat * 1.1);
    f.set_wage(r.labour[0].0, wage);
    f.ext.skill(r.labour[0].0).base = wage;
    f.ext.plan_hands = (1 + hands) as u16;
    // Until custom shows otherwise, it reckons on selling what it means to make.
    let (all, _) = batch_hours(&r);
    let y = yield_per_batch(w, &r, season_mean(w, &r));
    w.firms[firm.ix()].ext.good(good).sales = ((1 + hands) as f32 * hours_a_day(&terms) - r.overhead_hours).max(0.5) / all * y * 0.8;
    w.econ.founded += 1;
    if !w.is_fork() {
        let (who, what) = (w.persons[p.ix()].full_name(), r.name.clone());
        let at = w.buildings[building.ix()].name.clone();
        w.chronicle_about("economy", format!("{} has set up at {} to do {}.", who, at, what), vec![p], None);
        w.note(p, "work", format!("Set up on my own account: {} at {}.", what, at));
    }
    let _ = (BuildingClass::Works, GoodClass::Raw);
}
fn capital(s: &str) -> String { let mut c = s.chars(); match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() } }

/// Growth: a firm whose every station in a craft is manned, whose next hand there would plainly pay (what they
/// would add to the takings beating what they would cost by a fifth, as its own books reckon both) and whose
/// till could keep that hand a fortnight, takes one more station - a vacant unit in the same building if there
/// is one, else one in another building fit for the work (a new site). Nothing says how large a firm should
/// grow: premises, the ground a recipe draws on, and the law limit it as they limit entry.
pub fn expand(w: &mut World) {
    let day = w.day();
    let mut vacant: Vec<(BuildingId, UnitId)> = Vec::new();
    for u in &w.units {
        if u.tenure != Tenure::Vacant || matches!(u.kind, UnitKind::Dwelling | UnitKind::Room) { continue; }
        if w.buildings[u.building.ix()].standing { vacant.push((u.building, u.id)); }
    }
    if vacant.is_empty() { return; }
    for fi in 0..w.firms.len() {
        let f = &w.firms[fi];
        if !f.open || f.is_agency() || f.ext.suspended || f.lines.is_empty() || day - f.founded_day < 14 { continue; }
        let firm = f.id;
        let mut pick: Option<(RecipeId, BuildingId, u16)> = None;
        for l in &f.lines {
            let r = w.codex.recipe(l.recipe);
            let s = r.labour[0].0;
            let Some(sb) = f.ext.skills.iter().find(|b| b.skill == s) else { continue };
            if sb.hands < sb.stations || sb.mrp <= 1.2 * sb.cost || sb.cost <= 0.0 { continue; }
            if f.cash < sb.cost * 14.0 * (sb.hands as f32 + 1.0) { continue; }
            pick = Some((l.recipe, l.site, l.stations));
            break;
        }
        let Some((recipe, site, stations)) = pick else { continue };
        let rec = w.codex.recipe(recipe);
        let fits = |b: BuildingId| {
            let bl = &w.buildings[b.ix()];
            bl.standing && bl.kind == rec.building && rec.site.is_none_or(|(res, _)| w.parcels[bl.parcel.ix()].deposit(res) > 0.0) && crate::law::may_use(w, bl.parcel, recipe).is_ok()
        };
        let Some(i) = vacant.iter().position(|(b, _)| *b == site).or_else(|| vacant.iter().position(|(b, _)| fits(*b))) else { continue };
        let (building, unit) = vacant.swap_remove(i);
        let rent = w.units[unit.ix()].ask.max(0.0);
        if !crate::housing::lease(w, unit, firm, rent) { continue; }
        let n = if building == site { stations + 1 } else { 1 };
        if super::add_line(w, firm, recipe, building, n).is_err() { continue; }
        w.econ.expanded += 1;
    }
}
