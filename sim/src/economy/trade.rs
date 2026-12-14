//! The outside traders: when they call, what they ask and bid, what they will carry. The only door, beside the
//! gates and the mint, by which coin enters or leaves the town.
//!
//! Their prices answer to nothing in town. What keeps the town from bleeding its coin away through them is that
//! firms sell to them whenever a good fetches less at home than the traders bid: when coin is short at home,
//! prices fall, and the town's goods go out and coin comes in.
use crate::statute::{Act, Action};
use crate::types::*;
use serde::{Deserialize, Serialize};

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

/// The traders' book for one good: what they brought of it this call and have left, what they let go of it, what
/// buyers asked of it that they could not have (each buyer once a call), and what a call takes of it, as they
/// reckon it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cargo {
    pub good: GoodId,
    pub load: f32,
    pub sold: f32,
    pub unmet: f32,
    pub expect: f32,
    /// Buyers turned short this call (a key per buyer): asked again, not counted again.
    pub short: Vec<u32>,
}

/// The share of their hold the traders keep for odd lots, whatever their last calls' custom.
const SPECULATE: f32 = 0.5;

/// Morning: the traders arrive when due and leave when their stay is up. They come loaded as merchants load: for
/// each good, a little more than its custom came to at their last calls (what they sold, and what they were asked
/// for and had not - quick to follow custom that grows, slower to give up on custom that falls away), the goods
/// that pay best for the room they take loaded first, until all but the room they keep for odd lots
/// (`SPECULATE`) is full; that room, and whatever the loads leave, takes odd lots of anything they carry. The room out is so much bulk. (Bounded by the goods they have been asked for.)
pub fn morning(w: &mut World) {
    let day = w.day();
    let o = w.codex.outside.clone();
    if o.every_days == 0 { return; }
    if let Some(until) = w.econ.traders_until { if day > until { w.econ.traders_until = None; } }
    if w.econ.traders_until.is_none() && day >= w.econ.traders_due {
        let people = w.stats.population.max(1) as f32;
        w.econ.traders_until = Some(day + o.stay_days.max(1) as i32 - 1);
        w.econ.traders_due = day + o.every_days as i32;
        let mut room = o.capacity * people / 100.0;
        let mut book = std::mem::take(&mut w.econ.cargo);
        let mut order: Vec<(f32, usize)> = Vec::new();
        for (i, c) in book.iter_mut().enumerate() {
            let last = c.sold + c.unmet;
            c.expect = if last > c.expect { last } else { 0.5 * (c.expect + last) };
            (c.sold, c.unmet, c.load) = (0.0, 0.0, 0.0);
            c.short.clear();
            let g = w.codex.good(c.good);
            if let Some((ask, _)) = terms(w, c.good) { order.push(((ask - g.outside_price) / g.bulk.max(0.01), i)); }
        }
        order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut free = room * (1.0 - SPECULATE);
        for (margin, i) in order {
            if margin <= 0.0 || free <= 0.0 { break; }
            let bulk = w.codex.good(book[i].good).bulk.max(0.01);
            book[i].load = (1.25 * book[i].expect).min(free / bulk);
            free -= book[i].load * bulk;
            room -= book[i].load * bulk;
        }
        book.retain(|c| c.expect > 1e-3);
        w.econ.cargo = book;
        w.econ.hold_in = room.max(0.0);
        w.econ.hold_out = o.capacity * people / 100.0;
        if !w.is_fork() { let n = o.name.clone(); w.chronicle("economy", format!("{} have come to trade.", capital(&n))); }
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
    let i = match w.econ.cargo.iter().position(|c| c.good == good) { Some(i) => i, None => { w.econ.cargo.push(Cargo { good, ..Default::default() }); w.econ.cargo.len() - 1 } };
    let want = qty.min(w.purse(buyer) / (ask * (1.0 + rate)).max(1e-6));
    let q = want.min(w.econ.cargo[i].load + w.econ.hold_in / bulk);
    // What they could not let a buyer have is custom to load for (once a call for each buyer).
    if want - q > 1e-4 {
        let key = match buyer { Owner::Firm(f) => f.0 | 1 << 30, Owner::Household(h) => h.0, Owner::State(j) => j.0 | 1 << 29, Owner::None => u32::MAX };
        let c = &mut w.econ.cargo[i];
        if !c.short.contains(&key) { c.short.push(key); c.unmet += want - q; }
    }
    if q <= 1e-4 { return (0.0, 0.0); }
    if let Some(p) = w.answerable(buyer) {
        let act = Act::new(Action::Buy, w.map.gates.first().copied().unwrap_or(w.map.heart), q * ask * 1.25).good(good, ask, q);
        if !crate::law::attempt(w, p, &act).proceeds() { return (0.0, 0.0); }
    }
    let paid = w.sink(buyer, q * ask, Door::Trade);
    let q = paid / ask;
    let duty = crate::law::collect_tariff(w, buyer, true, good, paid);
    let c = &mut w.econ.cargo[i];
    let loaded = q.min(c.load);
    c.load -= loaded;
    c.sold += q;
    w.econ.hold_in = (w.econ.hold_in - (q - loaded) * bulk).max(0.0);
    w.econ.imported_today += paid;
    if let Some(x) = w.econ.wants.get_mut(good.ix()) { x.t_imp += q; x.t_paid += paid + duty; }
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
