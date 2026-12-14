//! Selling and buying: the short lists households keep, the counter, services, firms buying from firms.
use super::book::*;
use super::Offer;
use crate::codex::{Capability, GoodClass};
use crate::statute::{Act, Action, Priced};
use crate::types::*;

/// Sellers a household keeps in mind for one good.
pub const KNOWN_PER_GOOD: usize = 4;
/// The chance, on any one look, that a shopper also tries a seller they have not used.
const WANDER: f32 = 0.12;

/// Who sells each good, rebuilt each morning from the firms' price lists (one pass over firms). Used only to pick
/// a stranger at random for a shopper who wants to try somewhere new, and asked round whole only by a firm buying for its work.
pub fn rebuild_sellers(w: &mut World) {
    let n = w.codex.goods.len();
    let mut by: Vec<Vec<FirmId>> = vec![Vec::new(); n];
    for f in w.firms.iter().filter(|f| f.open && !f.sites.is_empty()) {
        for (g, p) in &f.price { if g.ix() < n && *p >= 0.0 && !by[g.ix()].contains(&f.id) { by[g.ix()].push(f.id); } }
    }
    w.econ.sellers = by;
}

/// Goods held beyond their holders' own use, rebuilt each morning (one pass over households' and firms' stock): a
/// household's beyond a fortnight's use at the most any known way of using it takes, at every meal of every member
/// (kit beyond a spare one); a firm's that none of its lines makes, works up or works with, and that it does not sell.
/// Agencies keep what they hold for their mandate.
pub fn rebuild_spare(w: &mut World) {
    let n = w.codex.goods.len();
    // (Units a use takes, and units kept as kit.)
    let mut per_use = vec![(0.0f32, 0.0f32); n];
    for p in w.codex.practices.iter().filter(|p| w.codex.practice_known(p.id)) {
        for (g, q) in &p.inputs { if let Some(x) = per_use.get_mut(g.ix()) { x.0 = x.0.max(*q); } }
        for g in &p.kit { if let Some(x) = per_use.get_mut(g.ix()) { x.1 = 2.0; } }
    }
    let mut out: Vec<(Owner, GoodId, f32)> = Vec::new();
    for h in w.households.iter().filter(|h| !h.members.is_empty()) {
        let uses = 14.0 * w.codex.culture.meals.max(1) as f32 * h.members.len() as f32;
        for (g, q) in h.stock.iter().enumerate() {
            let spare = q - (per_use[g].0 * uses).max(per_use[g].1);
            if spare > 0.5 { out.push((Owner::Household(h.id), GoodId(g as u16), spare)); }
        }
    }
    for f in w.firms.iter().filter(|f| f.open && !f.is_agency() && !f.lines.is_empty()) {
        for (g, q) in f.stock.iter().enumerate() {
            let gid = GoodId(g as u16);
            if *q <= 0.05 || f.price_of(gid).is_some() { continue; }
            let used = f.lines.iter().any(|l| { let r = w.codex.recipe(l.recipe); r.outputs.iter().chain(&r.inputs).chain(&r.tools).any(|(x, _)| *x == gid) });
            if !used { out.push((Owner::Firm(f.id), gid, *q)); }
        }
    }
    out.sort_by_key(|x| x.1);
    w.econ.spare = out;
}

/// Buy what others hold beyond their own use (`rebuild_spare`) at the going price - or at the buyer's bid where
/// that is less, so long as it is above half the going price and above what the traders would give: what the
/// holder takes for what it does not need. Bounded by the holders of the good.
fn buy_spare(w: &mut World, buyer: Owner, good: GoodId, qty: f32, max_price: f32, into: Option<FirmId>) -> (f32, f32) {
    let ask = super::market_price(w, good);
    let floor = (0.5 * ask).max(super::trade::export_bid(w, good).unwrap_or(0.0));
    let price = ask.min(max_price);
    if price <= 1e-6 || price < floor { return (0.0, 0.0); }
    let (mut got, mut spent) = (0.0, 0.0);
    let mut i = w.econ.spare.partition_point(|x| x.1 < good);
    while i < w.econ.spare.len() && w.econ.spare[i].1 == good && got < qty - 1e-4 {
        let (holder, _, left) = w.econ.spare[i];
        i += 1;
        let held = match holder { Owner::Household(h) => w.households[h.ix()].has(good), Owner::Firm(f) => w.firms[f.ix()].has(good), _ => 0.0 };
        let q = (qty - got).min(left).min(held).min(w.purse(buyer) / price);
        if holder == buyer || q <= 1e-4 { continue; }
        if let Some(p) = w.answerable(buyer) {
            let act = Act::new(Action::Buy, w.map.heart, q * price * 1.25).good(good, price, q);
            if !crate::law::attempt(w, p, &act).proceeds() { break; }
        }
        let paid = match buyer { Owner::State(j) => crate::law::treasury_pay(w, j, holder, q * price, None), _ => w.transfer(buyer, holder, q * price) };
        let q = paid / price;
        match holder { Owner::Household(h) => { super::take_stock(w, h, good, q); } Owner::Firm(f) => { super::take_firm_stock(w, f, good, q); let x = &mut w.firms[f.ix()]; x.today.revenue += paid; x.today.sold += q; } _ => {} }
        if let Some(f) = into { super::give_firm_stock(w, f, good, q); }
        w.econ.spare[i - 1].2 -= q;
        got += q;
        spent += paid;
    }
    (got, spent)
}

/// Where a firm sells from: its first site that runs a line yielding the good, else its first site.
pub fn counter(w: &World, f: &Firm, good: GoodId) -> Option<BuildingId> {
    f.lines.iter().find(|l| w.codex.recipe(l.recipe).outputs.iter().any(|(g, _)| *g == good)).map(|l| l.site).or_else(|| f.sites.first().copied())
}

/// How a seller's way of doing a thing sits with a person's taste, as a factor on what it is worth to them:
/// 1 at their favourite corner, falling with distance. Each firm's variant sits a little off the good's own spot.
pub fn liking(w: &World, p: PersonId, firm: FirmId, good: GoodId) -> f32 {
    let g = w.codex.good(good);
    if !matches!(g.class, GoodClass::Consumable | GoodClass::Durable | GoodClass::Service) { return 1.0; }
    let me = w.person(p).taste;
    let mut d2 = 0.0;
    for (k, m) in me.iter().enumerate() {
        let off = (hash01(firm.0 as u64, good.0 as u64, k as u64) - 0.5) * 0.4;
        let x = g.taste[k] + off - m;
        d2 += x * x;
    }
    1.0 / (1.0 + 0.5 * d2)
}

/// A seller as one shopper weighs it: coins per unit with the walk reckoned in and divided by how well they like it.
fn weigh(w: &World, p: PersonId, firm: FirmId, good: GoodId, from: PlaceId) -> Option<(f32, Offer)> {
    let f = w.get_firm(firm)?;
    if !f.open { return None; }
    let price = f.price_of(good)?;
    let service = w.codex.good(good).class == GoodClass::Service;
    // (A shopper does not walk to a counter with nothing it will let go today: a store made to last that has sold
    // its day's release is passed over for one that has not.)
    if !service && on_offer(f, good) <= 1e-3 { return None; }
    if service && f.staff.is_empty() { return None; }
    // Nor to one whose hands all have the day off (the custom's day of rest): everyone knows which shops keep it.
    if !service && !opens_today(w, f) { return None; }
    let site = counter(w, f, good)?;
    let place = w.buildings[site.ix()].place;
    let walk = w.travel_slots(from, place) as f32;
    // A slot's walk each way costs a little of the day: a twentieth of the price per slot, plus a token.
    let cost = (price.max(0.0) + 0.002 * w.codex.base_wage) * (1.0 + 0.05 * walk) / liking(w, p, firm, good);
    Some((cost, Offer { firm, place, price }))
}

/// Whether anyone at a firm works today (a counter with nobody behind it all day does not open).
fn opens_today(w: &World, f: &Firm) -> bool {
    let day = w.day();
    f.staff.iter().any(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == f.id && e.terms.works_on(day)))
}

/// The sellers a person would go to for a good, best first: those their household knows, and now and then one
/// more chosen at random from whoever sells it. At most `KNOWN_PER_GOOD + 1` are weighed.
pub fn offers(w: &World, p: PersonId, good: GoodId, at: Option<BuildingTypeId>) -> Vec<Offer> {
    let Some(per) = w.get_person(p) else { return Vec::new() };
    let h = &w.households[per.household.ix()];
    let from = per.loc;
    let mut cand: Vec<FirmId> = h.econ.known_sellers.iter().filter(|(g, _)| *g == good).map(|(_, f)| *f).collect();
    let pool = w.econ.sellers.get(good.ix()).map(|v| v.as_slice()).unwrap_or(&[]);
    if !pool.is_empty() && (cand.is_empty() || hash01(p.0 as u64, w.slot as u64, good.0 as u64) < WANDER) {
        let pick = pool[(hash01(p.0 as u64 ^ 0x55, w.slot as u64, good.0 as u64) * pool.len() as f32) as usize % pool.len()];
        if !cand.contains(&pick) { cand.push(pick); }
        if cand.len() == 1 && pool.len() > 1 {
            // Someone new to the good asks about and hears of two.
            let other = pool[(hash01(p.0 as u64 ^ 0xAA, w.slot as u64, good.0 as u64) * pool.len() as f32) as usize % pool.len()];
            if !cand.contains(&other) { cand.push(other); }
        }
    }
    let mut out: Vec<(f32, Offer)> = cand.into_iter().filter_map(|f| {
        if let Some(t) = at { let fm = w.get_firm(f)?; let site = counter(w, fm, good)?; if w.buildings[site.ix()].kind != t { return None; } }
        weigh(w, p, f, good, from)
    }).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.firm.cmp(&b.1.firm)));
    out.into_iter().map(|(_, o)| o).collect()
}

/// The first of `offers` (the same sellers weighed the same way), without gathering the rest: what a shopper
/// asking "who would I go to for this?" needs, asked often.
pub fn best_offer(w: &World, p: PersonId, good: GoodId, at: Option<BuildingTypeId>) -> Option<Offer> {
    let per = w.get_person(p)?;
    let h = &w.households[per.household.ix()];
    let from = per.loc;
    let mut best: Option<(f32, Offer)> = None;
    let mut consider = |f: FirmId| {
        if let Some(t) = at {
            let Some(fm) = w.get_firm(f) else { return };
            let Some(site) = counter(w, fm, good) else { return };
            if w.buildings[site.ix()].kind != t { return; }
        }
        if let Some((c, o)) = weigh(w, p, f, good, from) {
            if best.is_none_or(|(bc, bo)| c < bc || (c == bc && o.firm < bo.firm)) { best = Some((c, o)); }
        }
    };
    // (One pass over the household's list; it holds at most `KNOWN_PER_GOOD` for a good.)
    let mut ks = [FirmId(0); KNOWN_PER_GOOD + 2];
    let mut n_known = 0;
    for (g, f) in &h.econ.known_sellers {
        if *g != good { continue; }
        if n_known < ks.len() { ks[n_known] = *f; n_known += 1; }
        consider(*f);
    }
    let known = || ks[..n_known].iter().copied();
    let pool = w.econ.sellers.get(good.ix()).map(|v| v.as_slice()).unwrap_or(&[]);
    if !pool.is_empty() && (n_known == 0 || hash01(p.0 as u64, w.slot as u64, good.0 as u64) < WANDER) {
        let pick = pool[(hash01(p.0 as u64 ^ 0x55, w.slot as u64, good.0 as u64) * pool.len() as f32) as usize % pool.len()];
        let fresh = !known().any(|f| f == pick);
        if fresh { consider(pick); }
        let n = n_known + fresh as usize;
        if n == 1 && pool.len() > 1 {
            let other = pool[(hash01(p.0 as u64 ^ 0xAA, w.slot as u64, good.0 as u64) * pool.len() as f32) as usize % pool.len()];
            if other != pick && !known().any(|f| f == other) { consider(other); }
        }
    }
    best.map(|b| b.1)
}

/// Remember a seller (the newest first out when the list for a good is full).
pub fn remember(w: &mut World, h: HouseholdId, good: GoodId, firm: FirmId) {
    let Some(hh) = w.households.get_mut(h.ix()) else { return };
    let ks = &mut hh.econ.known_sellers;
    if ks.iter().any(|(g, f)| *g == good && *f == firm) { return; }
    if ks.iter().filter(|(g, _)| *g == good).count() >= KNOWN_PER_GOOD {
        if let Some(i) = ks.iter().position(|(g, _)| *g == good) { ks.remove(i); }
    }
    ks.push((good, firm));
}
/// Forget a seller who has shut or let them down.
pub fn forget(w: &mut World, h: HouseholdId, good: GoodId, firm: FirmId) {
    if let Some(hh) = w.households.get_mut(h.ix()) { hh.econ.known_sellers.retain(|(g, f)| !(*g == good && *f == firm)); }
}

/// The seller's side of a sale to a person at `price` a unit: the law's bounds on the price for this buyer (the
/// manager decides whether to keep to them), the manager's `attempt(Sell)`. Returns the price to charge, or None
/// if the sale is not made.
fn seller_terms(w: &mut World, firm: FirmId, buyer: PersonId, good: GoodId, price: f32, qty: f32, place: PlaceId) -> Option<f32> {
    let mut price = price;
    let manager = w.firms[firm.ix()].manager;
    if let Some(b) = crate::law::price_bounds(w, Priced::Good(good), buyer, price, place) {
        if price < b.min || price > b.max {
            let bound = price.clamp(b.min, b.max);
            let gain = (price - bound).abs() * qty;
            let v = match manager { Some(m) => crate::law::price_breach(w, m, &b, Priced::Good(good), price, gain, place), None => crate::law::Verdict::Refrained(b.statute) };
            match v {
                crate::law::Verdict::Lawful | crate::law::Verdict::Violated(_) => {}
                crate::law::Verdict::Refrained(_) => price = bound,
                crate::law::Verdict::Stopped(_) => return None,
            }
        }
    }
    if let Some(m) = manager {
        if w.firms[firm.ix()].ext.sell_checked != w.day() {
            // The manager settles once a day whether selling here at all is lawful (the act is the same all day).
            let site = counter(w, &w.firms[firm.ix()], good).unwrap_or(BuildingId(0));
            let mut act = super::firm_act(w, firm, Action::Sell, site, Some(good), None, (price * qty).max(0.01));
            act.quantity = qty;
            let ok = crate::law::attempt(w, m, &act).proceeds();
            let day = w.day();
            let f = &mut w.firms[firm.ix()];
            f.ext.sell_checked = day;
            f.ext.sell_ok = ok;
        }
        if !w.firms[firm.ix()].ext.sell_ok { return None; }
    }
    Some(price)
}

/// Settle the money of a sale of `qty` at `price` a unit to a person's household: the treasury's share for this
/// buyer (`law::subsidy`), the rest from the household, then the sales levy. Returns what the household paid.
fn settle(w: &mut World, firm: FirmId, buyer: PersonId, good: GoodId, qty: f32, price: f32, place: PlaceId) -> f32 {
    let gross = qty * price;
    let h = w.persons[buyer.ix()].household;
    let sub = if gross > 0.0 { crate::law::subsidy(w, buyer, Priced::Good(good), gross, Owner::Firm(firm)) } else { 0.0 };
    let tag = std::mem::replace(&mut w.ledger.tag, match w.codex.good(good).class { GoodClass::Consumable => "buy: consumable", GoodClass::Durable => "buy: durable", GoodClass::Service => "buy: service", _ => "buy: other" });
    let paid = w.transfer(Owner::Household(h), Owner::Firm(firm), (gross - sub).max(0.0));
    w.ledger.tag = tag;
    let tax = if paid + sub > 0.0 { crate::law::sale_tax(w, firm, good, paid + sub, place) } else { 0.0 };
    let f = &mut w.firms[firm.ix()];
    f.today.revenue += paid;
    f.today.subsidy += sub;
    f.today.tax += tax;
    f.today.sold += qty;
    match f.sold_today.iter_mut().find(|(g, _)| *g == good) { Some(e) => e.1 += qty, None => f.sold_today.push((good, qty)) }
    if let Some(hh) = w.households.get_mut(h.ix()) { hh.econ.spend_today += paid; }
    paid
}

/// A buyer (`who`: a household for a good, a person with the top bit set for a service) found the shelf (or the
/// room) short by `short`: custom the seller lost - unless the same buyer was already turned away short of it today
/// by another, when it is the same custom going round the sellers, not more of it.
fn turned_away(w: &mut World, firm: FirmId, good: GoodId, who: u32, short: f32) {
    if w.econ.turned.insert((who, good.0)) { w.firms[firm.ix()].ext.good(good).lost_today += short; }
}

/// See `economy::buy`.
pub fn buy(w: &mut World, buyer: PersonId, firm: FirmId, good: GoodId, qty: f32, max_price: f32) -> f32 {
    if qty.is_nan() || qty <= 0.0 || max_price.is_nan() { return 0.0; }
    let (Some(per), Some(f)) = (w.get_person(buyer), w.get_firm(firm)) else { return 0.0 };
    if !f.open || good.ix() >= w.codex.goods.len() || w.codex.good(good).class == GoodClass::Service { return 0.0; }
    let Some(posted) = f.price_of(good) else { return 0.0 };
    let h = per.household;
    let Some(site) = counter(w, f, good) else { return 0.0 };
    let place = w.buildings[site.ix()].place;
    let have = on_offer(f, good);
    // What the counter saw: someone wanting so much - and turned away short of it only as far as they could have
    // paid for it (what a purse would not run to is not custom the shelf lost).
    let short = (qty.min(if posted > 0.0 { w.households.get(h.ix()).map_or(0.0, |x| x.money) / posted } else { qty }) - have).max(0.0);
    {
        let b = w.firms[firm.ix()].ext.good(good);
        b.asked_today += if posted <= max_price { qty } else { 0.0 };
        if posted <= max_price && short > 1e-4 { b.short_today = true; }
    }
    if posted <= max_price && short > 1e-4 { turned_away(w, firm, good, h.0, short); }
    if posted > max_price || have <= 1e-4 { return 0.0; }
    let Some(price) = seller_terms(w, firm, buyer, good, posted, qty.min(have), place) else { return 0.0 };
    if price > max_price { return 0.0; }
    // What the household can pay for (the subsidy reckoned in).
    let sub_rate = crate::law::subsidy_rate(w, buyer, Priced::Good(good)).clamp(0.0, 1.0);
    let purse = w.households[h.ix()].money.max(0.0);
    let afford = if price * (1.0 - sub_rate) > 1e-6 { purse / (price * (1.0 - sub_rate)) } else { f32::INFINITY };
    let q = qty.min(have).min(afford);
    if q <= 1e-4 { return 0.0; }
    let act = Act::new(Action::Buy, place, q * price * 1.25).good(good, price, q).firm(firm);
    if !crate::law::attempt(w, buyer, &act).proceeds() { return 0.0; }
    settle(w, firm, buyer, good, q, price, place);
    super::take_firm_stock(w, firm, good, q);
    released(&mut w.firms[firm.ix()], good, q);
    super::give_stock(w, h, good, q);
    remember(w, h, good, firm);
    q
}

/// What a firm can serve of a service today: its hands engaged in the service lines' crafts who work today, each
/// for their hours, at the recipe's customers per hour. Reckoned each morning into `FirmExt::capacity`.
pub fn service_capacity(w: &World, firm: FirmId) -> Vec<(GoodId, f32)> {
    let f = &w.firms[firm.ix()];
    let day = w.day();
    let mut out: Vec<(GoodId, f32)> = Vec::new();
    for l in &f.lines {
        let r = w.codex.recipe(l.recipe);
        if !is_service(w, r) || f.ext.stopped.contains(&l.recipe) { continue; }
        let (all, _) = batch_hours(r);
        let per_hour = yield_per_batch(w, r, 1.0) / all;
        let mut hands_hours = 0.0;
        let mut hands = 0u16;
        for p in &f.staff {
            for e in w.person(*p).jobs.iter().filter(|e| e.firm == firm && r.labour.iter().any(|(s, _)| *s == e.skill) && e.terms.works_on(day)) {
                if hands >= l.stations { break; }
                hands += 1;
                hands_hours += e.terms.hours().1 as f32 / SLOTS_PER_HOUR as f32 * efficiency(w, e.skill, w.skill_of(*p, e.skill));
            }
        }
        let g = r.outputs[0].0;
        match out.iter_mut().find(|(k, _)| *k == g) { Some(e) => e.1 += hands_hours * per_hour, None => out.push((g, hands_hours * per_hour)) }
    }
    out
}

/// See `economy::buy_service`.
pub fn buy_service(w: &mut World, buyer: PersonId, firm: FirmId, good: GoodId) -> bool {
    let (Some(per), Some(f)) = (w.get_person(buyer), w.get_firm(firm)) else { return false };
    if !f.open || good.ix() >= w.codex.goods.len() { return false; }
    let Some(posted) = f.price_of(good) else { return false };
    let (h, loc) = (per.household, per.loc);
    let Some(site) = counter(w, f, good) else { return false };
    let place = w.buildings[site.ix()].place;
    // Room: capacity left today and somebody there to serve.
    let left = f.ext.capacity.iter().find(|(g, _)| *g == good).map(|(_, c)| *c).unwrap_or(0.0) - f.ext.served.iter().find(|(g, _)| *g == good).map(|(_, c)| *c).unwrap_or(0.0);
    let line = f.lines.iter().find(|l| l.site == site && w.codex.recipe(l.recipe).outputs[0].0 == good).map(|l| l.recipe);
    w.firms[firm.ix()].ext.good(good).asked_today += 1.0;
    // Someone at the counter is served by whoever is there; someone asking from elsewhere (a room booked for
    // the night, a table for later) books against the day's room, from any firm that has hands at all.
    let at_counter = loc == place;
    let served_by = if at_counter { super::staff_present(w, firm, site) } else { w.firms[firm.ix()].staff.len() as u32 };
    if left < 1.0 - 1e-4 || served_by == 0 {
        // Room run out for the day: custom is being turned away. Nobody at the counter just now is not want of room.
        if left < 1.0 - 1e-4 { turned_away(w, firm, good, buyer.0 | 1 << 31, 1.0); }
        return false;
    }
    // Whatever a serving uses up (a meal served, a draught poured) must be in stock.
    let per_serving: Vec<(GoodId, f32)> = line.map(|r| { let rec = w.codex.recipe(r); let y = rec.outputs[0].1.max(1e-3); rec.inputs.iter().map(|(g, q)| (*g, q * w.codex.thrift(r, *g) / y)).collect() }).unwrap_or_default();
    if per_serving.iter().any(|(g, q)| w.firms[firm.ix()].has(*g) + 1e-4 < *q) {
        turned_away(w, firm, good, buyer.0 | 1 << 31, 1.0);
        return false;
    }
    let Some(price) = seller_terms(w, firm, buyer, good, posted, 1.0, place) else { return false };
    let sub_rate = crate::law::subsidy_rate(w, buyer, Priced::Good(good)).clamp(0.0, 1.0);
    if w.households[h.ix()].money + 1e-4 < price * (1.0 - sub_rate) { return false; }
    let act = Act::new(Action::Buy, place, price * 1.25).good(good, price, 1.0).firm(firm);
    if !crate::law::attempt(w, buyer, &act).proceeds() { return false; }
    settle(w, firm, buyer, good, 1.0, price, place);
    for (g, q) in per_serving { super::take_firm_stock(w, firm, g, q); }
    let f = &mut w.firms[firm.ix()];
    match f.ext.served.iter_mut().find(|(g, _)| *g == good) { Some(e) => e.1 += 1.0, None => f.ext.served.push((good, 1.0)) }
    f.today.produced += 1.0;
    f.ext.good(good).made_today += 1.0;
    remember(w, h, good, firm);
    true
}

/// See `economy::procure`. A buyer that is not a person: from the cheapest of the sellers it asks (a firm asks
/// every seller of the good; anyone else the town's sellers in turn, a few at most), then from the
/// traders if they are in. The seller's side is settled as for any sale, with the buyer's answerable person.
pub fn procure(w: &mut World, buyer: Owner, good: GoodId, qty: f32, max_price: f32, into: Option<FirmId>) -> (f32, f32) {
    if qty.is_nan() || qty <= 0.0 || good.ix() >= w.codex.goods.len() || w.codex.good(good).class == GoodClass::Service { return (0.0, 0.0); }
    let mut cand: Vec<FirmId> = match buyer { Owner::Firm(f) => w.get_firm(f).map(|x| x.ext.suppliers.iter().filter(|(g, _)| *g == good).map(|(_, s)| *s).collect()).unwrap_or_default(), _ => Vec::new() };
    let pool = w.econ.sellers.get(good.ix()).cloned().unwrap_or_default();
    if !pool.is_empty() {
        let salt = match buyer { Owner::Firm(f) => f.0 as u64, Owner::Household(h) => h.0 as u64 + (1 << 20), Owner::State(j) => j.0 as u64 + (1 << 21), Owner::None => 0 };
        if matches!(buyer, Owner::Firm(_)) {
            // A firm buying for its work asks round the whole trade: what it needs a day may be many sellers'
            // worth (a kitchen's grain from a score of small farms, each letting go a little of its store).
            for &f in &pool { if !cand.contains(&f) && Owner::Firm(f) != buyer { cand.push(f); } }
        } else {
            for k in 0..if cand.is_empty() { 3 } else { 1 } {
                let pick = pool[(hash01(salt, w.day() as u64 + k, good.0 as u64) * pool.len() as f32) as usize % pool.len()];
                if !cand.contains(&pick) && Owner::Firm(pick) != buyer { cand.push(pick); }
            }
        }
    }
    let mut ranked: Vec<(f32, FirmId)> = cand.into_iter().filter_map(|f| { let x = w.get_firm(f)?; if !x.open || x.has(good) <= 1e-3 { return None; } Some((x.price_of(good)?, f)) }).collect();
    // (A seller holding its store back for the lean days is still asked; what it will not let go today is custom it turns away.)
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let (mut got, mut spent) = (0.0, 0.0);
    // Custom a seller turned away for want of stock, laid only at the first that fell short and only for what
    // no one in the end supplied (a buyer passed on to the next seller was not lost to the trade).
    let mut short_at: Option<FirmId> = None;
    let who = w.answerable(buyer);
    for (price, seller) in ranked {
        if got >= qty - 1e-4 { break; }
        {
            let b = w.firms[seller.ix()].ext.good(good);
            b.asked_today += if price <= max_price { qty - got } else { 0.0 };
        }
        if price > max_price { continue; }
        let f = &w.firms[seller.ix()];
        let have = on_offer(f, good);
        if have < qty - got && short_at.is_none() { short_at = Some(seller); }
        if have < qty - got { w.firms[seller.ix()].ext.good(good).short_today = true; }
        let q = (qty - got).min(have).min(if price > 0.0 { w.purse(buyer) / price } else { f32::INFINITY });
        if q <= 1e-4 { continue; }
        let f = &w.firms[seller.ix()];
        let site = counter(w, f, good).unwrap_or(BuildingId(0));
        let place = w.buildings.get(site.ix()).map(|b| b.place).unwrap_or(w.map.heart);
        let price = match who { Some(p) => match seller_terms(w, seller, p, good, price, q, place) { Some(x) => x, None => continue }, None => price };
        if let Some(p) = who {
            let act = Act::new(Action::Buy, place, q * price * 1.25).good(good, price, q).firm(seller);
            if !crate::law::attempt(w, p, &act).proceeds() { continue; }
        }
        // The state pays out of its treasury, through the treasury's own door.
        let paid = match buyer { Owner::State(j) => crate::law::treasury_pay(w, j, Owner::Firm(seller), q * price, None), _ => w.transfer(buyer, Owner::Firm(seller), q * price) };
        let q = if price > 0.0 { paid / price } else { q };
        if q <= 1e-5 { continue; }
        let tax = crate::law::sale_tax(w, seller, good, paid, place);
        let f = &mut w.firms[seller.ix()];
        f.today.revenue += paid;
        f.today.tax += tax;
        f.today.sold += q;
        match f.sold_today.iter_mut().find(|(g, _)| *g == good) { Some(e) => e.1 += q, None => f.sold_today.push((good, q)) }
        super::take_firm_stock(w, seller, good, q);
        released(&mut w.firms[seller.ix()], good, q);
        if let Some(into) = into { super::give_firm_stock(w, into, good, q); }
        got += q;
        spent += paid;
        if let Owner::Firm(b) = buyer {
            let fb = &mut w.firms[b.ix()];
            if !fb.ext.suppliers.iter().any(|(g, s)| *g == good && *s == seller) {
                if fb.ext.suppliers.iter().filter(|(g, _)| *g == good).count() >= 3 { if let Some(i) = fb.ext.suppliers.iter().position(|(g, _)| *g == good) { fb.ext.suppliers.remove(i); } }
                fb.ext.suppliers.push((good, seller));
            }
        }
    }
    // (A firm buys for its work many times a day: what it went short of is laid once a day, as for a shopper -
    // the same want asked again at the next batch is not more custom lost.)
    // (And only as far as the buyer could have paid for it at that seller's price.)
    if let (Some(s), true) = (short_at, got < qty - 1e-4) {
        let at = w.firms[s.ix()].price_of(good).unwrap_or(0.0);
        let lost = (qty - got).min(if at > 0.0 { w.purse(buyer) / at } else { qty - got });
        if lost > 1e-4 {
            match buyer {
                Owner::Firm(b) => turned_away(w, s, good, b.0 | 1 << 30, lost),
                Owner::Household(h) => turned_away(w, s, good, h.0, lost),
                _ => w.firms[s.ix()].ext.good(good).lost_today += lost,
            }
        }
    }
    if got < qty - 1e-4 {
        let (q, c) = buy_spare(w, buyer, good, qty - got, max_price, into);
        got += q;
        spent += c;
    }
    if got < qty - 1e-4 && super::traders_in(w) {
        let (q, c) = super::trade::import(w, buyer, good, qty - got, max_price, into);
        got += q;
        spent += c;
    }
    // What it could not have of anyone, as far as it could have paid (once a day a buyer): custom for whoever would make it.
    let key = match buyer { Owner::Firm(f) => f.0 | 1 << 30, Owner::Household(h) => h.0, Owner::State(j) => j.0 | 1 << 29, Owner::None => 0 } | 1 << 28;
    let short = (qty - got).min(w.purse(buyer) / max_price.max(1e-6));
    if short > 1e-4 && buyer != Owner::None && w.econ.turned.insert((key, good.0)) { super::note_unmet(w, good, 0.0, short, max_price); }
    if let (Owner::Firm(b), true) = (buyer, got > 0.0) {
        let unit = spent / got;
        let f = &mut w.firms[b.ix()];
        f.today.input_cost += spent;
        match f.ext.paid.iter_mut().find(|(g, _)| *g == good) { Some(e) => e.1 = 0.7 * e.1 + 0.3 * unit, None => f.ext.paid.push((good, unit)) }
    }
    (got, spent)
}

/// See `economy::steal`.
pub fn steal(w: &mut World, thief: PersonId, from: FirmId, good: GoodId, qty: f32) -> f32 {
    let Some(per) = w.get_person(thief) else { return 0.0 };
    let h = per.household;
    if w.get_firm(from).is_none() || good.ix() >= w.codex.goods.len() || w.codex.good(good).class == GoodClass::Service { return 0.0; }
    let took = super::take_firm_stock(w, from, good, qty);
    super::give_stock(w, h, good, took);
    took
}

/// Carriage narrows the gap between what the traders pay and ask.
pub fn carriage(w: &World) -> f32 { 1.0 + 0.25 * w.codex.level(Capability::Carriage) as f32 }
