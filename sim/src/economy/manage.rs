//! The manager's morning: what the law allows, what to charge, whom to take on or let go and at what wage,
//! what to buy in, what to send out with the traders, what to do with the till.
//!
//! Every reckoning here is the firm's own: its sales and stock, what buyers asked for that it could not supply,
//! its costs, its trials of price. Nothing looks at how many others sell the good or hire the craft.
//! A firm whose custom has nowhere else to go finds, by its trials, that custom barely falls when it charges
//! more; a firm among many finds that it falls away at once. That is the whole of market power here.
use super::book::*;
use crate::codex::GoodClass;
use crate::types::*;

/// Days of sales a firm likes in stock before seasons and perishing are reckoned in.
const COVER_DAYS: f32 = 4.0;
/// Days of its release a store carried through a lean stretch is made to have left when the stretch ends: the first
/// days of a harvest are slow to reach the counters (hands coming, what is won to be made into meals), and a store
/// that runs out the evening before they do leaves the town a few days with nothing.
const CARRY_LEFT: f32 = 2.0;

/// A firm's day's plan: prices, hands, lines. A decision not yet rebuilt (`npu`): inert until the firms' step.
pub fn plan(_: &mut World, _: FirmId) {}

/// The line that yields a good as its principal output (else as a by-product), if the firm runs one.
fn line_for(w: &World, f: &Firm, g: GoodId) -> Option<Line> {
    f.lines.iter().find(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|o| o.0 == g)).or_else(|| f.lines.iter().find(|l| w.codex.recipe(l.recipe).outputs.iter().any(|o| o.0 == g))).copied()
}

/// Days of custom a firm wants in stock of a good: a few days; more ahead of a lean season of its line (as many
/// days as the lean stretch runs, at most a season and a half); fewer for what perishes.
pub fn cover_days(w: &World, f: &Firm, g: GoodId) -> f32 {
    let def = w.codex.good(g);
    let mut days = COVER_DAYS;
    if let Some(l) = line_for(w, f, g) {
        // The stock must carry custom through the next lean stretch of its line: from today if today is lean,
        // else from when the present good spell ends.
        days += lean_ahead(w, w.codex.recipe(l.recipe));
    }
    if def.perish > 0.0 { days = days.min((0.35 / def.perish).max(1.5)); }
    days
}

/// Days in the next stretch when a recipe's season makes it dear to work (under seven tenths of its mean),
/// counted from today if today is such a day.
pub fn lean_ahead(w: &World, r: &crate::codex::Recipe) -> f32 {
    let mean = season_mean(w, r).max(1e-3);
    let today = w.day_of_year();
    let mut lean = 0.0;
    let mut started = false;
    for k in 0..DAYS_PER_YEAR {
        let m = season_on(w, r, today + k) / mean;
        if m < 0.7 { started = true; lean += 1.0; } else if started { break; }
    }
    lean
}

/// The value to the firm of one more unit of a good: what its custom would bring at the margin (the price less
/// what it would lose on the rest by selling more, as its trials have shown its custom answers), worth less the
/// more it already has standing; or what the traders would give when they next call, less what perishes
/// meanwhile, if that is more.
pub fn margin_value(w: &World, f: &Firm, g: GoodId) -> f32 {
    let Some(b) = f.ext.good_ref(g) else { return 0.0 };
    let tax = crate::law::sale_tax_rate(w, f.id, g).clamp(0.0, 0.95);
    let p = b.base.max(0.0) * (1.0 - tax);
    let e = b.elast.max(1.05);
    let mut v = p * (1.0 - 1.0 / e);
    let service = w.codex.good(g).class == GoodClass::Service;
    if let (false, Some(r)) = (service, b.release) {
        // A store made to last is reckoned by what it can let go a day to the end of the lean stretch (this
        // morning's release) against the custom asking: a store that will not last that long wants more hands.
        let x = (r / 1.1) / (b.sales + b.lost).max(0.05);
        if x > 1.0 { v /= x; }
    } else if !service {
        let target = (b.sales + b.lost).max(0.05) * cover_days(w, f, g);
        let x = f.has(g) / target.max(1e-3);
        if x > 1.0 { v /= x; }
        // A counter sold bare by the day's end, or turning custom away, sells one more at its asking: what its
        // trials read of custom answering the price is a reading of what it had to sell, not of what custom would
        // take, so it says nothing of what more would fetch.
        let bare = f.has(g) < 0.1 * b.sales && b.sales > 0.5;
        if bare || b.lost > 0.15 * (b.sales + b.lost).max(0.05) { v = v.max(p); }
    } else {
        // A venue's extra hand is worth custom only if custom is being turned away.
        let cap: f32 = f.ext.capacity.iter().filter(|(k, _)| *k == g).map(|(_, c)| *c).sum();
        if b.lost < 0.05 * b.sales.max(0.5) && cap > 0.0 && b.sales < 0.85 * cap { v *= (b.sales / cap).clamp(0.05, 1.0); }
    }
    if let Some(bid) = bid_for_spare(w, f, g) {
        let days = super::trade::days_to_call(w) as f32;
        v = v.max(bid * (1.0 - w.codex.good(g).perish).powf(days));
    }
    v
}

/// What the traders bid for a good, where their holds could take what the firm holds beyond its custom: the room
/// of a call (what is left of it while they are in), shared among the good's sellers. A store that would swamp the
/// holds is worth no more to the firm than its custom at home will pay; the bid holds only for what can go.
fn bid_for_spare(w: &World, f: &Firm, g: GoodId) -> Option<f32> {
    let bid = super::trade::export_bid(w, g)?;
    let keep = f.ext.good_ref(g).map(|b| (b.sales + b.lost) * cover_days(w, f, g)).unwrap_or(0.0);
    let room = if super::traders_in(w) { w.econ.hold_out } else { w.codex.outside.capacity * w.stats.population as f32 / 100.0 };
    let sellers = w.econ.sellers.get(g.ix()).map(|v| v.len()).unwrap_or(1).max(1) as f32;
    (room / w.codex.good(g).bulk.max(0.01) / sellers >= f.has(g) - keep).then_some(bid)
}

/// What a maker of a good whose making has its seasons can sell a day, the same every day, and still have some to
/// sell every day until the end of the next lean stretch of its making (`book::carry_stretch`): the most such a
/// day's release that what it holds and what its hands will make meanwhile (at the seasons' multipliers, the hands
/// it has and those it is taking on), less what perishes each night while it waits, covers - the same steady
/// yield the founding planned its land and lines for (`planner::kept_season`), reckoned from the firm's own store.
/// What keeps poorly is carried as far as it pays to: the more of it a night takes, the nearer the release stays
/// to the day's making (a store that would rot is sold, not kept). None where the making knows no lean stretch or
/// the firm does not make the good as a line's principal output. The store is the maker's own reckoning of what the
/// year will bring, not a guess at what the price will do. Bounded by the stretch (a year at most) and the halvings.
pub fn carry_rate(w: &World, f: &Firm, g: GoodId) -> Option<f32> {
    let (stock, made, perish) = carry_outlook(w, f, g, true)?;
    let days = made.len() as f32;
    let total: f32 = stock + made.iter().sum::<f32>();
    let feasible = |t: f32| {
        let mut store = stock;
        for m in &made {
            store += m - t;
            if store < -1e-3 { return false; }
            store *= 1.0 - perish;
        }
        store >= CARRY_LEFT * t - 1e-3
    };
    let (mut lo, mut hi) = (0.0f32, total / days);
    if feasible(hi) { return Some(hi); }
    for _ in 0..14 { let mid = 0.5 * (lo + hi); if feasible(mid) { lo = mid; } else { hi = mid; } }
    Some(lo)
}

/// The store a maker of a good carried through its lean stretch (`carry_rate`) needs in hand today to let go
/// `daily` every day to the stretch's end, with what its hands will make meanwhile and what perishes each night.
/// None where the good is not so carried. Bounded by the stretch. `coming`: whether the hands it is taking on are
/// counted as at work already (as for the day's release), or only those it has (as for what it may part with for
/// good: a store is not sent away against a harvest whose hands have yet to come).
pub fn carry_need(w: &World, f: &Firm, g: GoodId, daily: f32, coming: bool) -> Option<f32> {
    let (_, made, perish) = carry_outlook(w, f, g, coming)?;
    // Backwards from the stretch's end: what must stand the night before each day for that day and those after.
    let mut need = CARRY_LEFT * daily;
    for m in made.iter().rev() { need = (daily - m + need / (1.0 - perish).max(1e-3)).max(0.0); }
    Some(need)
}

/// What `carry_rate` and `carry_need` reckon from: the store in hand, what the firm's hands will make each day to
/// the end of the next lean stretch of its making (at the seasons' multipliers, the hands it has and those it is
/// taking on - unless `coming` is false - as far as its stations go), and the share of a store that perishes a night.
fn carry_outlook(w: &World, f: &Firm, g: GoodId, coming: bool) -> Option<(f32, Vec<f32>, f32)> {
    let l = f.lines.iter().find(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|o| o.0 == g))?;
    let r = w.codex.recipe(l.recipe);
    if is_service(w, r) { return None; }
    let (days, _) = carry_stretch(w, r)?;
    if days < 1.0 { return None; }
    let perish = w.codex.good(g).perish.clamp(0.0, 1.0) / (1.0 + 0.3 * w.codex.level(crate::codex::Capability::Storage) as f32);
    let s = r.labour[0].0;
    let stations: f32 = f.lines.iter().filter(|x| x.recipe == l.recipe).map(|x| x.stations as f32).sum();
    let hours: f32 = f.staff.iter().flat_map(|p| w.persons[p.ix()].jobs.iter()).filter(|e| e.firm == f.id && e.skill == s && !e.terms.lapsed(w.day())).map(|e| hours_a_day(&e.terms)).sum();
    let coming = if coming { f.wanted.iter().filter(|(k, _)| *k == s).map(|(_, n)| *n as f32).sum::<f32>() } else { 0.0 };
    let day = hours_a_day(&standard_terms(w, r, None));
    let hours = (hours + coming * day).min(stations.max(1.0) * day * 1.5);
    let (all, _) = batch_hours(r);
    let per_day = ((hours - r.overhead_hours).max(0.0)) / all * yield_per_batch(w, r, 1.0);
    let today = w.day_of_year();
    let made: Vec<f32> = (0..days as u32).map(|k| per_day * season_on(w, r, today + k)).collect();
    Some((f.has(g), made, perish))
}

// integration:

/// A firm's inputs bought for its lines. Inert until the firms' step.
pub fn buy_inputs(_: &mut World, _: FirmId) {}

/// What a firm sells to the outside traders. Inert until the firms' step.
pub fn exports(_: &mut World, _: FirmId) {}

/// A firm's coin: what it keeps, pays out, puts in, borrows; whether it closes. Inert until the firms' step.
pub fn till(_: &mut World, _: FirmId) {}

/// Profit out to the owners in their shares: to a household's head as income, to a firm's till.
pub fn pay_owners(w: &mut World, firm: FirmId, shares: &[(Owner, f32)], amount: f32) {
    let mut out = 0.0;
    for (o, s) in shares {
        let due = amount * s;
        let before = w.firms[firm.ix()].cash;
        match o {
            Owner::Household(h) => { if let Some(head) = w.head_of(*h) { crate::law::pay_income(w, Owner::Firm(firm), head, due, IncomeKind::Profit); } }
            other => { w.transfer(Owner::Firm(firm), *other, due); }
        }
        out += before - w.firms[firm.ix()].cash;
    }
    w.firms[firm.ix()].today.dividends += out;
}
