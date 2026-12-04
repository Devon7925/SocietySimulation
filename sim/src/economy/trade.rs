//! The outside traders: when they call, what they ask and bid, what they will carry. The only door, beside the
//! gates and the mint, by which coin enters or leaves the town.
//!
//! Their prices answer to nothing in town. What keeps the town from bleeding its coin away through them is that
//! firms sell to them whenever a good fetches less at home than the traders bid: when coin is short at home,
//! prices fall, and the town's goods go out and coin comes in.
use crate::statute::{Act, Action};
use crate::types::*;

/// The traders' terms for a good: (what they ask for a unit, what they bid), before any tariff. None if they do
/// not carry it.
fn terms(w: &World, good: GoodId) -> Option<(f32, f32)> {
    let g = w.codex.goods.get(good.ix())?;
    if !g.tradeable || g.outside_price <= 0.0 { return None; }
    let o = &w.codex.outside;
    let k = super::market::carriage(w);
    let sell = 1.0 + (o.sell - 1.0).max(0.0) / k;
    let buy = 1.0 - (1.0 - o.buy).max(0.0) / k;
    Some((g.outside_price * sell, g.outside_price * buy))
}
/// See `economy::import_price`.
pub fn import_price(w: &World, good: GoodId) -> Option<f32> {
    if !super::traders_in(w) { return None; }
    terms(w, good).map(|(ask, _)| ask * (1.0 + crate::law::tariff_rate(w, true, good).max(0.0)))
}
/// See `economy::export_price`.
pub fn export_price(w: &World, good: GoodId) -> Option<f32> {
    if !super::traders_in(w) { return None; }
    terms(w, good).map(|(_, bid)| bid * (1.0 - crate::law::tariff_rate(w, false, good).clamp(0.0, 1.0)))
}
/// What the traders would bid for a good when they next call, net of the duty (whether or not they are in): what
/// a firm deciding whether to make for them reckons with.
pub fn export_bid(w: &World, good: GoodId) -> Option<f32> { terms(w, good).map(|(_, bid)| bid * (1.0 - crate::law::tariff_rate(w, false, good).clamp(0.0, 1.0))) }
/// What the traders would ask for a unit when they next call, with the duty (whether or not they are in): what a
/// buyer of something nobody in town makes reckons it costs.
pub fn import_ask(w: &World, good: GoodId) -> Option<f32> { terms(w, good).map(|(ask, _)| ask * (1.0 + crate::law::tariff_rate(w, true, good).max(0.0))) }
/// Days until the traders next stand in town (0 if they are in).
pub fn days_to_call(w: &World) -> i32 { if super::traders_in(w) { 0 } else { (w.econ.traders_due - w.day()).max(0) } }

/// Morning: the traders arrive when due, with room in their holds for so much bulk each way, and leave when
/// their stay is up.
pub fn morning(w: &mut World) {
    let day = w.day();
    let o = w.codex.outside.clone();
    if o.every_days == 0 { return; }
    if let Some(until) = w.econ.traders_until { if day > until { w.econ.traders_until = None; } }
    if w.econ.traders_until.is_none() && day >= w.econ.traders_due {
        let people = w.stats.population.max(1) as f32;
        w.econ.traders_until = Some(day + o.stay_days.max(1) as i32 - 1);
        w.econ.traders_due = day + o.every_days as i32;
        w.econ.hold_in = o.capacity * people / 100.0;
        w.econ.hold_out = o.capacity * people / 100.0;
        if !w.is_fork() { let n = o.name.clone(); w.chronicle("economy", format!("{} have come to trade.", capital(&n))); }
        deliver_bespoken(w);
    }
}

/// Bespeak goods of the traders for their next call (merged with what the same buyer has bespoken of the same good,
/// never more than asked last). Nothing is paid until they come.
pub fn bespeak(w: &mut World, buyer: Owner, good: GoodId, qty: f32) {
    if qty.is_nan() || qty <= 1e-3 || terms(w, good).is_none() { return; }
    match w.econ.bespoken.iter_mut().find(|(b, g, _)| *b == buyer && *g == good) { Some(x) => x.2 = qty, None => w.econ.bespoken.push((buyer, good, qty)) }
}

/// The traders have come: what was bespoken of them is handed over first, as far as the hold and each buyer's
/// purse go, at the asking price with the duty. Bounded by the orders (a handful).
fn deliver_bespoken(w: &mut World) {
    let orders = std::mem::take(&mut w.econ.bespoken);
    for (buyer, good, qty) in orders {
        if matches!(buyer, Owner::Firm(f) if !w.firms.get(f.ix()).is_some_and(|x| x.open)) { continue; }
        let into = match buyer { Owner::Firm(f) => Some(f), _ => None };
        let (q, _) = import(w, buyer, good, qty, f32::INFINITY, into);
        if let (Owner::Household(h), true) = (buyer, q > 0.0) { super::give_stock(w, h, good, q); }
    }
}
fn capital(s: &str) -> String { let mut c = s.chars(); match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() } }

/// Buy from the traders (they are in): up to `qty`, as far as their hold and the buyer's purse go, at no more
/// than `max_price` with the duty. Coin leaves the town. Returns (units, coins paid including duty).
pub fn import(w: &mut World, buyer: Owner, good: GoodId, qty: f32, max_price: f32, into: Option<FirmId>) -> (f32, f32) {
    let Some(ask) = terms(w, good).map(|t| t.0) else { return (0.0, 0.0) };
    let rate = crate::law::tariff_rate(w, true, good).max(0.0);
    if ask * (1.0 + rate) > max_price || !super::traders_in(w) { return (0.0, 0.0); }
    let bulk = w.codex.good(good).bulk.max(0.01);
    let q = qty.min(w.econ.hold_in / bulk).min(w.purse(buyer) / (ask * (1.0 + rate)).max(1e-6));
    if q <= 1e-4 { return (0.0, 0.0); }
    if let Some(p) = w.answerable(buyer) {
        let act = Act::new(Action::Buy, w.map.gates.first().copied().unwrap_or(w.map.heart), q * ask * 1.25).good(good, ask, q);
        if !crate::law::attempt(w, p, &act).proceeds() { return (0.0, 0.0); }
    }
    let paid = w.sink(buyer, q * ask, Door::Trade);
    let q = paid / ask;
    let duty = crate::law::collect_tariff(w, buyer, true, good, paid);
    w.econ.hold_in -= q * bulk;
    w.econ.imported_today += paid;
    if let Some(f) = into { super::give_firm_stock(w, f, good, q); }
    (q, paid + duty)
}

/// Sell to the traders from a firm's stock: up to `qty`, as far as their hold goes, if they bid at least
/// `min_price` net of the duty. Coin enters the town. Returns the units sold.
pub fn export(w: &mut World, firm: FirmId, good: GoodId, qty: f32, min_price: f32) -> f32 {
    let Some(bid) = export_price(w, good) else { return 0.0 };
    if bid < min_price || bid <= 0.0 { return 0.0; }
    let Some(gross) = terms(w, good).map(|t| t.1) else { return 0.0 };
    let bulk = w.codex.good(good).bulk.max(0.01);
    let q = qty.min(w.firms[firm.ix()].has(good)).min(w.econ.hold_out / bulk);
    if q <= 1e-4 { return 0.0; }
    if let Some(m) = w.firms[firm.ix()].manager {
        let site = w.firms[firm.ix()].sites.first().copied().unwrap_or(BuildingId(0));
        let act = super::firm_act(w, firm, Action::Sell, site, Some(good), None, q * gross);
        if !crate::law::attempt(w, m, &act).proceeds() { return 0.0; }
    }
    super::take_firm_stock(w, firm, good, q);
    w.mint(Owner::Firm(firm), q * gross, Door::Trade);
    let duty = crate::law::collect_tariff(w, Owner::Firm(firm), false, good, q * gross);
    w.econ.hold_out -= q * bulk;
    w.econ.exported_today += q * gross;
    let f = &mut w.firms[firm.ix()];
    f.today.revenue += q * gross;
    f.today.tax += duty;
    f.ext.exported_today += q;
    q
}
