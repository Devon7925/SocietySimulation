//! The market: who offers what at what price, the travelling trader who
//! stands behind every good, and the act of buying.
use super::conduct::{report, sale_allowed, Breach};
use super::*;
use crate::law;
use crate::statute::{Act, Action};

/// The trader sells imports at `base * (1 + IMPORT_MARKUP / commerce)` and
/// buys exports at `base * (1 - EXPORT_DISCOUNT / commerce)`: 1.9x and 0.75x
/// until research in commerce narrows the spread.
///
/// What the trader pays is the floor under everything the town makes, and so
/// under what its labour is worth: a firm that can sell no more at home can
/// still put a hand to work for the trader, if the hand will work for what
/// that fetches. Calibrates that floor: at three quarters of the reference
/// price a founding-sized crew working for the trader earns a little under
/// the founding wage, so wages and prices have somewhere to settle near where
/// they began. (At half, the town slid for two years to wages a third lower,
/// emptying the treasury on the way; at 0.85 the trader's custom paid better
/// than the town's own and coin poured in.)
const IMPORT_MARKUP: f32 = 0.9;
const EXPORT_DISCOUNT: f32 = 0.25;
/// Quantities below this are not worth a transaction.
pub(crate) const CRUMB: f32 = 0.05;
/// How far below zero a firm's till may go when buying inputs (a tab with its suppliers).
const TAB: f32 = 15.0;

fn commerce(w: &World) -> f32 { w.tech[Field::Commerce].max(0.5) }
fn trader_mult(w: &World, good: Good) -> f32 { let m = w.econ.trader_mult[good as usize]; if m > 0.0 { m } else { 1.0 } }
fn import_base(w: &World, good: Good) -> f32 { good.base_price() * (1.0 + IMPORT_MARKUP / commerce(w)) * trader_mult(w, good) }
fn export_base(w: &World, good: Good) -> f32 { good.base_price() * (1.0 - EXPORT_DISCOUNT / commerce(w)) * trader_mult(w, good) }
/// What the trader asks for a unit of `good`, import duty included.
pub fn import_price(w: &World, good: Good) -> f32 { import_base(w, good) * (1.0 + law::tariff_rate(w, true, good).max(0.0)) }
/// What a seller keeps from a unit of `good` sold to the trader, after export duty.
pub fn export_price(w: &World, good: Good) -> f32 { export_base(w, good) * (1.0 - law::tariff_rate(w, false, good)).clamp(0.0, 1.0) }

/// The week's drift in the trader's terms (called on the first morning of the week).
pub(crate) fn drift_trader(w: &mut World) {
    for g in 0..N_GOODS {
        let m = if w.econ.trader_mult[g] > 0.0 { w.econ.trader_mult[g] } else { 1.0 };
        w.econ.trader_mult[g] = (m * w.rng.range(0.95, 1.05)).clamp(0.8, 1.25);
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Offer {
    pub price: f32,
    /// None = the trader.
    pub firm: Option<FirmId>,
    /// Priced above a legal ceiling the seller is defying.
    pub over_cap: bool,
}

/// The price a firm has posted for today.
pub(crate) fn posted(f: &Firm) -> f32 { if f.sell_price > 0.0 { f.sell_price } else { f.price } }

/// What `f` charges this buyer: its own price, held within any legal limit
/// that covers the buyer unless the manager has chosen to defy that limit.
/// The flag says the price is above a ceiling.
pub(crate) fn quote(w: &World, f: &Firm, buyer: PersonId) -> (f32, bool) {
    let Some(target) = priced_of(f.kind) else { return (posted(f), false) };
    let Some(b) = law::price_bounds(w, target, buyer, f.price) else { return (f.price, false) };
    let k = measure(f.kind);
    let (lo, hi) = (b.min * k, b.max * k);
    if f.price > hi {
        if f.econ.cap.map(|c| c.0) == Some(b.statute) { (f.price, true) } else { (hi.max(0.0), false) }
    } else if f.price < lo { (lo, false) } else { (f.price, false) }
}

fn sells(f: &Firm, good: Good) -> bool { f.kind.output() == Some(good) && f.open && !f.suspended && f.stock >= CRUMB }

/// Everyone offering `good` right now, cheapest first. The trader is always among them.
pub(crate) fn offers(w: &World, good: Good, exclude: Option<FirmId>, buyer: Option<PersonId>) -> Vec<Offer> {
    let mut list = Vec::with_capacity(8);
    for f in &w.firms {
        if !sells(f, good) || Some(f.id) == exclude { continue; }
        let (price, over_cap) = match buyer { Some(b) => quote(w, f, b), None => (posted(f), f.econ.cap.is_some()) };
        list.push(Offer { price, firm: Some(f.id), over_cap });
    }
    list.push(Offer { price: import_price(w, good), firm: None, over_cap: false });
    list.sort_by(|a, b| a.price.total_cmp(&b.price));
    list
}

/// Cheapest price at which a unit of `good` can be had right now (including the trader's import price).
pub fn market_price(w: &World, good: Good) -> f32 {
    let mut best = import_price(w, good);
    for f in &w.firms { if sells(f, good) { best = best.min(posted(f)); } }
    best
}

/// `w.stats.price` and the prices of a drink, a treatment and a day of school.
pub(crate) fn refresh_prices(w: &mut World) {
    for g in ALL_GOODS { w.stats.price[g as usize] = market_price(w, g); }
    let of = |w: &World, k: FirmKind| w.firms.iter().find(|f| f.kind == k && f.open).map(posted).unwrap_or(0.0);
    w.stats.drink_price = of(w, FirmKind::Tavern);
    w.stats.clinic_price = of(w, FirmKind::Clinic);
    w.stats.school_price = of(w, FirmKind::School);
}

/// The seller's side of a sale: stock out, coins in, sales tax to `law`
/// (which puts what it takes in the treasury; the firm keeps the rest).
pub(crate) fn settle_sale(w: &mut World, fid: FirmId, good: Good, n: f32, gross: f32) {
    let tax = law::sale_tax(w, fid, good, gross).clamp(0.0, gross.max(0.0));
    let f = &mut w.firms[fid.ix()];
    f.cash += gross - tax;
    f.stock = (f.stock - n).max(0.0);
    f.today.sold += n;
    f.today.revenue += gross;
    f.today.tax += tax;
}

/// Coins paid to the trader leave the town, less any import duty, which
/// `law::collect_tariff` puts in the treasury. This is one of the two places money leaves.
pub(crate) fn pay_trader(w: &mut World, good: Good, gross: f32) {
    let rate = law::tariff_rate(w, true, good).max(0.0);
    let duty = law::collect_tariff(w, true, good, gross / (1.0 + rate)).clamp(0.0, gross.max(0.0));
    w.econ.trader_sold += gross - duty;
    let price = import_price(w, good);
    if price > 1e-6 { w.econ.imported_today[good as usize] += gross / price; }
}

/// A person buys up to `qty` of `good`, cheapest seller first, paying at most
/// `max_price` a unit. Handles `law::attempt(Buy)` (valued at what the buyer
/// saves against `max_price`), subsidies, sales tax and the seller's side.
/// Goods land in the buyer's household stock. Returns the quantity obtained.
pub fn buy_good(w: &mut World, buyer: PersonId, good: Good, qty: f32, max_price: f32) -> f32 {
    if nothing(qty) || buyer.ix() >= w.persons.len() { return 0.0; }
    let list = offers(w, good, None, Some(buyer));
    let best = list[0].price;
    if best > max_price { return 0.0; }
    let place = w.person(buyer).loc;
    let act = Act::new(Action::Buy, place, ((max_price - best) * qty).max(0.5)).good(good, best, qty);
    if !law::attempt(w, buyer, &act).proceeds() { return 0.0; }
    let target = Priced::of_good(good);
    let sub = law::subsidy_rate(w, buyer, target).clamp(0.0, 1.0);
    let hid = w.person(buyer).household;
    let (mut want, mut got) = (qty, 0.0);
    for o in list {
        if want < CRUMB || o.price > max_price { break; }
        let net = o.price * (1.0 - sub);
        let money = w.households[hid.ix()].money.max(0.0);
        let afford = if net > 1e-6 { money / net } else { want };
        let avail = match o.firm { Some(f) => w.firms[f.ix()].stock, None => want };
        if afford < CRUMB { break; }
        let n = want.min(avail).min(afford);
        if n < CRUMB { continue; }
        if let Some(f) = o.firm { if !sale_allowed(w, f, place, Some(buyer), o.over_cap) { continue; } }
        let gross = n * o.price;
        // The treasury's share is taken out by `law`; the buyer pays the rest and the seller receives the whole.
        let covered = law::subsidy(w, buyer, target, gross).clamp(0.0, gross);
        let h = &mut w.households[hid.ix()];
        h.money -= gross - covered;
        h.econ.spend_today += gross - covered;
        h.stock[good as usize] += n;
        match o.firm { Some(f) => settle_sale(w, f, good, n, gross), None => pay_trader(w, good, gross) }
        want -= n;
        got += n;
    }
    got
}

/// A firm's manager buys inputs at the market, cheapest seller first, on the
/// firm's account. Returns the quantity obtained.
pub(crate) fn firm_buy(w: &mut World, fid: FirmId, good: Good, qty: f32) -> f32 {
    if nothing(qty - CRUMB) || w.map.market.ix() >= w.places.len() { return 0.0; }
    let (mgr, state, value) = {
        let f = &w.firms[fid.ix()];
        let Some(mgr) = f.manager else { return 0.0 };
        (mgr, matches!(f.owner, Owner::State(_)), f.avg_profit.max(2.0))
    };
    let place = w.map.market;
    let list = offers(w, good, Some(fid), Some(mgr));
    let mut act = Act::new(Action::Buy, place, value).good(good, list[0].price, qty);
    act.firm = Some(fid);
    let lawful = if state { law::permitted(w, mgr, &act) } else { law::attempt(w, mgr, &act).proceeds() };
    if !lawful { return 0.0; }
    let (mut want, mut got) = (qty, 0.0);
    for o in list {
        if want < CRUMB { break; }
        let credit = (w.firms[fid.ix()].cash + TAB).max(0.0);
        let afford = if o.price > 1e-6 { credit / o.price } else { want };
        let avail = match o.firm { Some(f) => w.firms[f.ix()].stock, None => want };
        if afford < CRUMB { break; }
        let n = want.min(avail).min(afford);
        if n < CRUMB { continue; }
        if let Some(f) = o.firm { if !sale_allowed(w, f, place, Some(mgr), o.over_cap) { continue; } }
        let gross = n * o.price;
        let f = &mut w.firms[fid.ix()];
        f.cash -= gross;
        f.today.input_cost += gross;
        f.input += n;
        match o.firm { Some(s) => settle_sale(w, s, good, n, gross), None => pay_trader(w, good, gross) }
        want -= n;
        got += n;
    }
    got
}

/// Buy `qty` of `good` for a building job out of `purse`, cheapest seller
/// first. Returns the coins spent (never more than the purse).
pub(crate) fn buy_materials(w: &mut World, good: Good, qty: f32, purse: f32) -> f32 {
    if w.map.market.ix() >= w.places.len() { return 0.0; }
    let place = w.map.market;
    let (mut want, mut spent) = (qty, 0.0);
    for o in offers(w, good, None, None) {
        if want < CRUMB { break; }
        let left = (purse - spent).max(0.0);
        let afford = if o.price > 1e-6 { left / o.price } else { want };
        let avail = match o.firm { Some(f) => w.firms[f.ix()].stock, None => want };
        if afford < CRUMB { break; }
        let n = want.min(avail).min(afford);
        if n < CRUMB { continue; }
        if let Some(f) = o.firm { if !sale_allowed(w, f, place, None, o.over_cap) { continue; } }
        let gross = n * o.price;
        match o.firm { Some(f) => settle_sale(w, f, good, n, gross), None => pay_trader(w, good, gross) }
        spent += gross;
        want -= n;
    }
    spent
}

/// Sell stock above `keep` to the travelling trader rather than let it rot.
/// Only done when it is lawful: nobody runs contraband past the gate for half price.
pub(crate) fn export_glut(w: &mut World, fid: FirmId, keep: f32) {
    let (mgr, good, q) = {
        let f = &w.firms[fid.ix()];
        let (Some(mgr), Some(good)) = (f.manager, f.kind.output()) else { return };
        (mgr, good, f.stock - keep)
    };
    if q < CRUMB || w.map.market.ix() >= w.places.len() || export_price(w, good) <= 0.01 { return; }
    let gross = q * export_base(w, good);
    let mut act = Act::new(Action::Sell, w.map.market, gross).good(good, export_price(w, good), q);
    act.firm = Some(fid);
    if !law::permitted(w, mgr, &act) { return; }
    // Coins enter the town here: the trader pays `gross`, of which `law::collect_tariff`
    // puts any export duty in the treasury and the firm keeps the rest.
    let duty = law::collect_tariff(w, false, good, gross).clamp(0.0, gross);
    w.econ.trader_bought += gross;
    let f = &mut w.firms[fid.ix()];
    f.cash += gross - duty;
    f.stock -= q;
    f.today.revenue += gross - duty;
}

/// A person pays `firm` for one unit of a service: a cup at the tavern
/// (`Priced::Ale`, half a unit of ale from the tavern's `input`), a treatment
/// (`Priced::Healthcare`), a day of school (`Priced::Education`). True if served.
///
/// The caller decides whether anyone is there to serve and runs the buyer's
/// own `law::attempt` (Buy, Consume) first, since only it knows what the
/// service is worth to them. The seller's side - whether the firm may sell,
/// subsidies, sales tax - is handled here.
pub fn buy_service(w: &mut World, buyer: PersonId, firm: FirmId, what: Priced) -> bool {
    if firm.ix() >= w.firms.len() || buyer.ix() >= w.persons.len() { return false; }
    let (kind, place, price, over_cap) = {
        let f = &w.firms[firm.ix()];
        if !f.open || f.suspended || priced_of(f.kind) != Some(what) || !is_service(f.kind) { return false; }
        if f.kind == FirmKind::Tavern && f.input < input_per_unit(f.kind) { return false; }
        let (price, over_cap) = quote(w, f, buyer);
        (f.kind, f.place, price, over_cap)
    };
    let hid = w.person(buyer).household;
    let sub = law::subsidy_rate(w, buyer, what).clamp(0.0, 1.0);
    if w.households[hid.ix()].money < price * (1.0 - sub) { return false; }
    if law_good(kind).is_some() {
        if !sale_allowed(w, firm, place, Some(buyer), over_cap) { return false; }
    } else {
        if over_cap && w.rng.chance(0.25) && report(w, firm, Breach::Cap, place, Some(buyer)) { return false; }
        w.firms[firm.ix()].econ.last_buyer = Some(buyer);
    }
    let covered = law::subsidy(w, buyer, what, price).clamp(0.0, price);
    let h = &mut w.households[hid.ix()];
    h.money -= price - covered;
    h.econ.spend_today += price - covered;
    let tax = match law_good(kind) { Some(g) => law::sale_tax(w, firm, g, price).clamp(0.0, price), None => 0.0 };
    let f = &mut w.firms[firm.ix()];
    f.cash += price - tax;
    f.today.revenue += price;
    f.today.tax += tax;
    f.today.sold += 1.0;
    if kind == FirmKind::Tavern { f.input -= input_per_unit(kind); }
    true
}

/// Take goods from a market seller without paying: the stall with the most
/// on it. Returns the quantity taken and the firm robbed. (The thief's
/// `law::attempt(Steal)` is the caller's business; goods move, coins do not.)
pub fn steal_goods(w: &mut World, thief: PersonId, good: Good, qty: f32) -> (f32, Option<FirmId>) {
    if nothing(qty) || thief.ix() >= w.persons.len() { return (0.0, None); }
    let mut victim: Option<FirmId> = None;
    for f in &w.firms {
        if sells(f, good) && victim.map(|v| f.stock > w.firms[v.ix()].stock).unwrap_or(true) { victim = Some(f.id); }
    }
    let Some(v) = victim else { return (0.0, None) };
    let n = qty.min(w.firms[v.ix()].stock);
    w.firms[v.ix()].stock -= n;
    w.hh_of_mut(thief).stock[good as usize] += n;
    (n, Some(v))
}
