//! The manager's morning: what the law allows, what to charge, whom to take on or let go and at what wage,
//! what to buy in, what to send out with the traders, what to do with the till.
//!
//! Every reckoning here is the firm's own: its sales and stock, what buyers asked for that it could not supply,
//! its costs, its trials of price and wage. Nothing looks at how many others sell the good or hire the craft.
//! A firm whose custom has nowhere else to go finds, by its trials, that custom barely falls when it charges
//! more; a firm among many finds that it falls away at once. That is the whole of market power here.
use super::book::*;
use crate::codex::GoodClass;
use crate::statute::{Action, Pricing};
use crate::types::*;

/// Days of sales a firm likes in stock before seasons and perishing are reckoned in.
const COVER_DAYS: f32 = 4.0;
/// Days of its release a store carried through a lean stretch is made to have left when the stretch ends: the first
/// days of a harvest are slow to reach the counters (hands coming, what is won to be made into meals), and a store
/// that runs out the evening before they do leaves the town a few days with nothing.
const CARRY_LEFT: f32 = 2.0;
/// A slow average over about a week.
const SLOW: f32 = 1.0 / 7.0;

/// One firm's morning. Bounded by its lines, goods, crafts and staff.
pub fn plan(w: &mut World, firm: FirmId) {
    if !w.firms[firm.ix()].open { return; }
    turn_over_day(w, firm);
    ensure_manager(w, firm);
    conduct(w, firm);
    let agency = w.firms[firm.ix()].is_agency();
    let goods = sold_goods(w, firm);
    for g in &goods { price(w, firm, *g); }
    hire(w, firm);
    counter_hours(w, firm);
    buy_inputs(w, firm);
    if !agency || !w.firms[firm.ix()].lines.is_empty() { super::labour::pay_arrears(w, firm); }
    let caps = super::market::service_capacity(w, firm);
    let f = &mut w.firms[firm.ix()];
    f.ext.capacity = caps;
    f.ext.served.clear();
}

/// Yesterday's tallies folded into the slow averages.
fn turn_over_day(w: &mut World, firm: FirmId) {
    let f = &mut w.firms[firm.ix()];
    let y = f.yesterday;
    let operated = y.produced > 0.0 || y.sold > 0.0 || y.wages > 0.0;
    let profit = y.profit();
    f.ext.loss_days = if operated && profit < 0.0 { f.ext.loss_days + 1 } else { f.ext.loss_days.saturating_sub(1) };
    let costs = y.wages + y.input_cost + y.rent + y.interest + y.upkeep + y.tax;
    f.ext.costs = if f.ext.costs <= 0.0 { costs } else { f.ext.costs + SLOW * (costs - f.ext.costs) };
    let sold: Vec<(GoodId, f32)> = f.sold_yesterday.clone();
    for b in f.ext.goods.iter_mut() {
        let have = f.stock.get(b.good.ix()).copied().unwrap_or(0.0);
        let old = (have - b.made_today).max(0.0);
        b.held_cost = if b.held_cost <= 0.0 || have <= 1e-3 { b.cost } else { (b.held_cost * old + b.cost * b.made_today) / (old + b.made_today).max(1e-6) };
        let s = sold.iter().find(|(g, _)| *g == b.good).map(|(_, q)| *q).unwrap_or(0.0) + b.exported;
        b.sales += SLOW * (s - b.sales);
        b.lost += SLOW * (b.lost_today - b.lost);
        b.made += SLOW * (b.made_today - b.made);
        b.exported = 0.0;
        b.made_today = 0.0;
    }
    for b in f.ext.skills.iter_mut() { b.applied_yesterday = b.applied_today; b.applied_today = 0; }
    f.ext.exported_today = 0.0;
    f.ext.stopped.clear();
}

/// Whoever runs the firm day to day: the manager while still engaged there; else an owner engaged there; else
/// the longest-serving hand; for an agency, its head where the office is filled.
fn ensure_manager(w: &mut World, firm: FirmId) {
    let f = &w.firms[firm.ix()];
    // An agency is directed by its head where the office is filled, from inside its staff or out of it.
    let head = if f.is_agency() { crate::public::head_of(w, firm).filter(|h| w.persons.get(h.ix()).is_some_and(|x| x.present)) } else { None };
    if head.is_some() && f.manager == head { return; }
    if let Some(m) = f.manager { if head.is_none() && f.staff.contains(&m) { return; } }
    let pick = head.or_else(|| f.staff.iter().copied().find(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == firm && e.owner)))
        .or_else(|| f.staff.iter().copied().min_by_key(|p| w.persons[p.ix()].jobs.iter().find(|e| e.firm == firm).map(|e| e.since).unwrap_or(i32::MAX)));
    w.firms[firm.ix()].manager = pick;
}

/// Is working this line lawful, and if not, does the manager keep to the law? Asked once a morning per line,
/// with what a day's work there is worth to the firm. A line the manager will not work is stopped for the day.
fn conduct(w: &mut World, firm: FirmId) {
    let Some(m) = w.firms[firm.ix()].manager else { return };
    let lines = w.firms[firm.ix()].lines.clone();
    let worth = w.firms[firm.ix()].avg_profit.max(0.0) + w.firms[firm.ix()].ext.costs * 0.2;
    let mut stopped = Vec::new();
    let mut illicit = None;
    for l in lines {
        let r = w.codex.recipe(l.recipe);
        let good = r.outputs.first().map(|o| o.0);
        let act = super::firm_act(w, firm, Action::Produce, l.site, good, Some(l.recipe), worth.max(0.01));
        match crate::law::attempt(w, m, &act) {
            crate::law::Verdict::Lawful => {}
            crate::law::Verdict::Violated(s) => illicit = Some(s),
            _ => stopped.push(l.recipe),
        }
    }
    let f = &mut w.firms[firm.ix()];
    f.ext.illicit = illicit;
    f.ext.suspended = !f.lines.is_empty() && stopped.len() == f.lines.len();
    f.ext.stopped = stopped;
}

/// What the firm sells: what its lines yield and whatever else it has posted a price for.
fn sold_goods(w: &World, firm: FirmId) -> Vec<GoodId> {
    let f = &w.firms[firm.ix()];
    let mut out: Vec<GoodId> = f.price.iter().map(|(g, _)| *g).collect();
    for l in &f.lines { for (g, _) in &w.codex.recipe(l.recipe).outputs { if !out.contains(g) { out.push(*g); } } }
    out.retain(|g| Some(*g) != w.codex.lending || !f.is_bank());
    out
}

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

/// What a unit of a good costs the firm, as it reckons to price it: what it pays for it if it buys it to sell
/// again; what a unit of a line's principal output costs to make over the year's seasons - and where the line's
/// making is carried through its lean days (`carry_rate`), as much more as keeping it loses (`planner::kept_season`
/// against the mean); a by-product at half what it lately fetched.
fn reckon_cost(w: &World, f: &Firm, g: GoodId, carried: bool) -> f32 {
    let cost = match line_for(w, f, g) {
        Some(l) => {
            let r = w.codex.recipe(l.recipe);
            if r.outputs[0].0 != g { super::market_price(w, g) * 0.5 } else {
                let mean = season_mean(w, r);
                let keep = if carried { (mean / crate::codex::gen::planner::kept_season(&w.codex, r).max(1e-3)).clamp(1.0, 2.0) } else { 1.0 };
                unit_cost(w, f, r, mean) * keep
            }
        }
        None => input_price(w, f, g),
    };
    if cost.is_finite() { cost } else { w.codex.good(g).base_price.max(0.01) * 3.0 }
}

/// The day's price for a good: the trial of the fortnight read when it closes; the base moved by how custom stands
/// against what the firm has to sell; kept above what it costs (unless a glut must go) and above what the traders
/// give.
///
/// What moves it is custom turned away or left wanting, never a target for the shelf: a firm whose counter turns
/// people away asks more (as fast as a few in a hundred a day, the more turned away the faster), one whose stock
/// stands unsold asks less, and between the two it settles toward what its own trials say pays best - its cost
/// marked up by as much as its custom will bear (the more sharply custom answers its price, the nearer cost: among
/// many sellers that is close to cost, a sole seller whose custom has nowhere else to go finds it can ask more).
/// A store made to last (`carry_rate`) is sold at no more than its day's release, and its price follows custom
/// asked against that release.
fn price(w: &mut World, firm: FirmId, g: GoodId) {
    let day = w.day();
    let salt = firm.0.wrapping_mul(7).wrapping_add(g.0 as u32);
    let def = w.codex.good(g).clone();
    let service = def.class == GoodClass::Service;
    // An agency's mandate may take the price out of its manager's hands.
    let mandate = if w.firms[firm.ix()].is_agency() { crate::public::pricing_of(w, firm, g) } else { None };
    // Sellers of the good in town: custom asked too much by one goes to the others.
    let rivals = w.econ.sellers.get(g.ix()).map_or(1, |v| v.len().max(1)) as f32;
    let carry = if service { None } else { carry_rate(w, &w.firms[firm.ix()], g) };
    // What a carried store needs in hand to let go the custom it now has every day to the end of the stretch.
    let need = carry.and_then(|_| {
        let f = &w.firms[firm.ix()];
        let asked = f.ext.good_ref(g).map(|b| b.sales + b.lost).unwrap_or(0.0).max(0.05);
        carry_need(w, f, g, asked, true)
    });
    let cost = reckon_cost(w, &w.firms[firm.ix()], g, carry.is_some());
    // The share of its takings that goes out besides the making (levies and taxes, rent, upkeep, interest), as its
    // books showed yesterday: a price near cost must clear that too.
    let out_share = { let y = &w.firms[firm.ix()].yesterday; if y.revenue > 1e-3 { ((y.tax + y.rent + y.upkeep + y.interest) / y.revenue).clamp(0.0, 0.6) } else { 0.0 } };
    let stock = w.firms[firm.ix()].has(g);
    let cover = cover_days(w, &w.firms[firm.ix()], g);
    let bid = bid_for_spare(w, &w.firms[firm.ix()], g).unwrap_or(0.0);
    let order_price = w.firms[firm.ix()].ext.orders.iter().find(|o| o.good == g && o.comply).and_then(|o| o.price);
    let f = &mut w.firms[firm.ix()];
    let b = f.ext.good(g);
    b.cost = cost;
    // A store carried through the lean stretch is priced against what it cost to make, not what making more would
    // cost now: a short harvest raises the latter, and the store is rationed by its release, not by its maker's
    // reckoning of the next one.
    let cost = if carry.is_some() && b.held_cost > 0.0 { cost.min(b.held_cost) } else { cost };
    if b.base <= 0.0 { b.base = f.price.iter().find(|(k, _)| *k == g).map(|(_, p)| *p).filter(|p| *p > 0.0).unwrap_or(def.base_price.max(cost).max(0.01)); }
    let b = f.ext.good(g);
    // The trial: today's asking either side of the base; read the fortnight's when it closes. A store made to last
    // lets go no more than its release, so a day it ran short tells nothing of how custom answers the price, and is
    // left out. A counter made day by day that sells out at the dearer asking as at the cheaper has custom that
    // does not fall away when it asks more - which is what the reading then says.
    let s = price_trial(day, salt);
    let posted_yesterday = b.posted;
    if posted_yesterday > 0.0 && (!b.short_today || carry.is_none()) && price_trial_counts(day - 1, salt) {
        // (The price as a share of the base it was set from: the trial's own step, not the base's drift over the
        // fortnight.)
        let rel = posted_yesterday / b.base.max(1e-6);
        if price_trial(day - 1, salt) > 0.0 { b.q_up += b.asked_today; b.p_up += rel; b.n_up += 1; } else { b.q_dn += b.asked_today; b.p_dn += rel; b.n_dn += 1; }
    }
    if (day + salt as i32).rem_euclid(14) == 0 && b.n_up >= 3 && b.n_dn >= 3 {
        let (qu, qd) = (b.q_up / b.n_up as f32, b.q_dn / b.n_dn as f32);
        let (pu, pd) = (b.p_up / b.n_up as f32, b.p_dn / b.n_dn as f32);
        if pu > pd * 1.001 && (qu + qd) > 0.5 {
            let e = -((qu + 0.05).ln() - (qd + 0.05).ln()) / (pu.ln() - pd.ln());
            // A fortnight's reading is noisy either way: it is averaged in as read (a reading that custom rose with the
            // price counts against the others), so that noise does not pass for custom that answers the price -
            // clipping each reading from below only would. Read with a floor where it is used.
            // The first readings are weighed as their mean, so the guess it began with is soon left behind (and the
            // first two, one dearer week first and one cheaper, are clear of custom that grows or wanes).
            b.reads = b.reads.saturating_add(1).min(6);
            b.elast += (1.0 / b.reads as f32).max(0.25) * (e.clamp(-30.0, 30.0) - b.elast);
        }
        b.q_up = 0.0; b.q_dn = 0.0; b.p_up = 0.0; b.p_dn = 0.0; b.n_up = 0; b.n_dn = 0;
    }
    b.asked_today = 0.0;
    b.short_today = false;
    let lost = b.lost_today;
    let prev_release = b.release;
    b.lost_today = 0.0;
    let mut p = b.base;
    // What its trials say pays best: custom that barely answers the price is not taken to mean the firm may ask
    // without end - a seller alone may mark up three times cost at most, and among n sellers custom answers its
    // price at least n times as sharply as the town's custom answers the going price (the trials of a seller
    // among many read stock-outs and seasons as much as custom).
    let e = b.elast.max(1.5 * rivals);
    let best = cost * e / (e - 1.0) / (1.0 - out_share);
    let asked = (b.sales + b.lost).max(0.05);
    let turned = b.lost / asked;
    // How far to move: up while custom is turned away (or a venue is full), down while what it has goes unsold.
    let step: Option<f32> = if service {
        let cap: f32 = f.ext.capacity.iter().filter(|(k, _)| *k == g).map(|(_, c)| *c).sum();
        let b = f.ext.good(g);
        if lost > 0.1 * b.sales.max(1.0) || (cap > 0.0 && b.sales >= 0.9 * cap) { Some(0.03) } else if cap > 0.0 && b.sales < 0.5 * cap { Some(-0.03) } else { None }
    } else if let Some(t) = carry {
        // A store made to last: custom asking beyond the day's release, or short of it. A release sold to the
        // last of it by the day's end is custom beyond it too (shoppers pass over a counter with nothing left to
        // let go, so they are not there to be turned away).
        let spent = prev_release.is_some_and(|x| x <= 0.02 * t);
        let r = if spent { (asked / t.max(0.01)).max(1.3) } else { asked / t.max(0.01) };
        if r > 1.15 { Some(0.03 * ((r - 1.15) / 0.85).min(1.0)) } else if r < 0.85 && stock > 0.5 * t { Some(-0.03 * ((0.85 - r) / 0.5).min(1.0)) } else { None }
    } else {
        // Stock standing unsold beyond what it means to hold brings the price down, day by day, until it sells
        // (down to what the stock is worth to keep: the floor below), whatever custom it says it turned away.
        let x = stock / (asked * cover);
        // A counter sold bare by the day's end has custom it never saw (shoppers pass over an empty counter): as
        // good as a share turned away.
        let turned = if stock < 0.1 * f.ext.good(g).sales && f.ext.good(g).sales > 0.5 { turned.max(0.3) } else { turned };
        if x > 1.5 { Some(-0.03 * (x - 1.25).min(1.0)) } else if turned > 0.15 { Some(0.03 * ((turned - 0.15) / 0.35).min(1.0)) } else { None }
    };
    match step {
        Some(k) => p *= 1.0 + k,
        None => p += 0.08 * (best - p),
    }
    // Never below what the stock is worth to keep (nor what the traders give): what it cost, less what of it would
    // perish in the days it would stand at the present custom (beyond what a carried store is held for).
    let held = if service { 0.0 } else { stock - need.unwrap_or(0.0).max(0.0) };
    let days = (held.max(0.0) / f.ext.good(g).sales.max(0.05)).min(DAYS_PER_YEAR as f32);
    let floor = (cost * 0.95 * (1.0 - def.perish.clamp(0.0, 0.95)).powf(days)).max(bid);
    p = p.max(floor).clamp(def.base_price.max(0.01) * 0.02, def.base_price.max(0.01) * 200.0);
    let b = f.ext.good(g);
    b.base = p;
    b.release = carry.map(|t| t * 1.1);
    let mut posted = p * (1.0 + TRIAL * s);
    match mandate {
        Some(Pricing::Free) => posted = 0.0,
        Some(Pricing::Cost) => posted = cost,
        Some(Pricing::Set { price }) => posted = crate::scope::town_num(w, &price, None, p).max(0.0),
        _ => {}
    }
    if let Some(op) = order_price { posted = op; }
    let f = &mut w.firms[firm.ix()];
    f.ext.good(g).posted = posted;
    f.set_price(g, posted);
}

// integration:
/// An agency's places in crafts its mandate asks for and no line of its own works (`public` and `research` put
/// them in `wanted`) are posted as openings like any other: on the customary working day, at the wage set for
/// them (else the going wage in the craft); and a place that has stood empty two days running is open to a
/// learner (`labour::qualifies`), as at any firm. Bounded by its crafts.
fn mandate_openings(w: &mut World, firm: FirmId, lined: &[SkillId]) {
    let crafts: Vec<SkillId> = w.firms[firm.ix()].wanted.iter().filter(|(s, n)| *n > 0 && !lined.contains(s)).map(|(s, _)| *s).collect();
    if crafts.is_empty() { return; }
    let (from, slots) = work_slots(w);
    let mut days = Terms::ALL_DAYS;
    for d in &w.codex.culture.rest_days { days &= !(1u8 << (*d as u32 % DAYS_PER_WEEK)); }
    if days == 0 { days = Terms::ALL_DAYS; }
    let tm = Terms::Standing { days, from, slots };
    for s in crafts {
        let wage = wage_for(w, &w.firms[firm.ix()], s);
        let f = &mut w.firms[firm.ix()];
        if f.wage_of(s).is_none() { f.set_wage(s, wage); }
        if !f.ext.terms.iter().any(|(k, _)| *k == s) { f.ext.terms.push((s, tm)); }
        let sb = f.ext.skill(s);
        if sb.applied_yesterday == 0 { sb.unfilled = sb.unfilled.saturating_add(1); }
    }
}

/// Taking on and letting go, craft by craft, and the wage offered. One more hand is wanted while what they would
/// add to the takings (at the margin, as above) beats what they would cost - their wage, the payroll levy, and
/// for a firm whose hands are hard to come by, what raising the wage to draw one more would add to the wages of
/// those it draws anyway (as its trials of the wage have shown). The last hand is let go when for some days they
/// have not paid half their wage. Once every station is manned through the day, a later, shorter shift is
/// offered while a hand on it would pay (see below): work someone who holds a day's engagement may take besides.
fn hire(w: &mut World, firm: FirmId) {
    let day = w.day();
    let f = &w.firms[firm.ix()];
    let agency = f.is_agency();
    let coop = matches!(f.kind, FirmKind::Coop);
    if f.lines.is_empty() || f.ext.suspended {
        if !agency { w.firms[firm.ix()].wanted.clear(); } else if !f.ext.suspended { mandate_openings(w, firm, &[]); }
        return;
    }
    // Crafts the lines need, with their stations and the best line in each.
    let lines = f.lines.clone();
    let mut crafts: Vec<(SkillId, u16, Line)> = Vec::new();
    for l in &lines {
        if f.ext.stopped.contains(&l.recipe) { continue; }
        let s = w.codex.recipe(l.recipe).labour[0].0;
        match crafts.iter_mut().find(|(k, _, _)| *k == s) { Some(e) => e.1 += l.stations, None => crafts.push((s, l.stations, *l)) }
    }
    let mut wanted: Vec<(SkillId, u16)> = Vec::new();
    let mut terms: Vec<(SkillId, Terms)> = Vec::new();
    let mut layoffs: Vec<SkillId> = Vec::new();
    for (s, stations, best) in crafts {
        let f = &w.firms[firm.ix()];
        let r = w.codex.recipe(best.recipe).clone();
        let service = is_service(w, &r);
        let hands = f.staff.iter().filter(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == firm && e.skill == s)).count() as u16;
        let t = standard_terms(w, &r, None);
        let h = hours_a_day(&t);
        let out_g = r.outputs[0].0;
        let v = margin_value(w, f, out_g);
        let (all, _) = batch_hours(&r);
        let season = if service { 1.0 } else { season_now(w, &r) };
        let mat = materials_per_batch(w, f, &r) / yield_per_batch(w, &r, season).max(1e-6);
        let per_hour = yield_per_batch(w, &r, season) / all * efficiency(w, s, 0.67);
        let oh = r.overhead_hours;
        let out = |n: f32| ((n * h - oh).max(0.0)) * per_hour;
        let mrp = |n: f32| (out(n + 1.0) - out(n)) * (v - mat);
        let wage = f.wage_of(s).unwrap_or_else(|| wage_for(w, f, s));
        let sb = f.ext.skills.iter().find(|b| b.skill == s).cloned().unwrap_or_default();
        let tax = crate::law::payroll_tax_rate(w, firm, s).max(0.0);
        let mlc = wage * h * (1.0 + tax) * if coop { 1.0 } else { 1.0 + 1.0 / sb.supply.max(0.5) };
        let next = mrp(hands as f32);
        let last = if hands > 0 { mrp(hands as f32 - 1.0) } else { f32::INFINITY };
        let new_firm = day - f.founded_day < 21 && hands < f.ext.plan_hands.max(1);
        // Seasonal hands when the season, not the year, makes the hand pay.
        let mean_next = if service { next } else { (out(hands as f32 + 1.0) - out(hands as f32)) / season.max(1e-3) * season_mean(w, &r) * (v - mat) };
        // What a hand at such a station is worth over its year, as one is kept: taken on for the seasons in which
        // they pay and not for the rest - the cost and what they clear above it in those seasons, spread over the
        // year's days (what `enterprise::expand` weighs a station by). For making the seasons do not move, the hand
        // at the mean.
        let year_next = if service || r.season.len() != w.codex.seasons.len() { mean_next } else {
            let per_mult = (out(hands as f32 + 1.0) - out(hands as f32)) / season.max(1e-3);
            let clear: f32 = r.season.iter().zip(&w.codex.seasons).map(|(m, sd)| {
                let mat_s = materials_per_batch(w, f, &r) / yield_per_batch(w, &r, *m).max(1e-6);
                (per_mult * m * (v - mat_s) - mlc).max(0.0) * sd.days as f32
            }).sum();
            mlc + clear / DAYS_PER_YEAR as f32
        };
        let seasonal = !service && next > mlc && mean_next < mlc && season > 1.2 * season_mean(w, &r);
        // The eve of a season that makes a hand pay (a harvest) when today does not: they are taken on today for
        // that season, so as to be at the stations on its first morning - a harvest of a few days is not to be
        // half lost to a slow start.
        let doy = w.day_of_year();
        let s_next = if service { season } else { season_on(w, &r, doy + 1) };
        let next_tomorrow = if s_next > 1.2 * season.max(1e-3) {
            let mat_t = materials_per_batch(w, f, &r) / yield_per_batch(w, &r, s_next).max(1e-6);
            (out(hands as f32 + 1.0) - out(hands as f32)) / season.max(1e-3) * s_next * (v - mat_t)
        } else { 0.0 };
        let eve = !service && next <= mlc && next_tomorrow > mlc;
        // Nobody is taken on whom the till could not keep, with the rest, for half a week.
        let can_pay = f.cash >= (hands as f32 + 1.0) * wage * h * 3.5;
        // Hands on a later shift (below) leave the day's stations to be manned.
        let lt = later_terms(w, &r, None);
        let late = f.staff.iter().filter(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == firm && e.skill == s && e.terms.hours() == lt.hours())).count() as u16;
        let day_hands = hands.saturating_sub(late);
        let open = day_hands < stations && can_pay && (next > mlc || eve || new_firm || (agency && next > 0.0));
        if open {
            // A season's hands are wanted all at once (the season will not wait), as many as the till could keep
            // with the rest for half a week; otherwise a few a day.
            let afford = ((f.cash / (wage * h * 3.5).max(1e-3)).floor() as i64 - hands as i64).clamp(1, u16::MAX as i64) as u16;
            let n = if seasonal || eve { (stations - day_hands).min(afford) } else { (stations - day_hands).min(1 + (stations - day_hands) / 3) };
            wanted.push((s, n));
            let until = if eve { Some(season_end_on(w, doy + 1)) } else if seasonal { Some(season_end(w)) } else { None };
            // A line making what is eaten fresh takes its hands on a rota, the next turn of it for the next hand.
            let t = standard_terms(w, &r, until);
            terms.push((s, if fresh_daily(w, &r) { on_days(t, rota_days(&w.codex, hands as usize + firm.ix())) } else { t }));
        }
        // A later shift: every station manned through the day, and a hand for the hours after it (half a day,
        // which someone who works the day may hold besides) would still add more than they cost - all year, or for
        // the season that makes it pay. Never more such hands than stations; not for a venue, whose hours are its
        // custom's.
        if !open && !service && !agency && day_hands >= stations {
            let hl = hours_a_day(&lt);
            let add = hl * per_hour * (v - mat);
            let add_mean = add / season.max(1e-3) * season_mean(w, &r);
            let lc = wage * hl * (1.0 + tax) * if coop { 1.0 } else { 1.0 + 1.0 / sb.supply.max(0.5) };
            let can_pay = f.cash >= (hands as f32 * h + hl) * wage * 3.5;
            if late < stations && can_pay && add > lc {
                let until = if add_mean < lc && season > 1.2 * season_mean(w, &r) { Some(season_end(w)) } else { None };
                wanted.push((s, 1));
                terms.push((s, later_terms(w, &r, until)));
            }
        }
        if hands > 0 && !new_firm && last < 0.5 * wage * h && !agency { layoffs.push(s); }
        // A learner works at a learner's pace against the fair hand the reckoning is made for.
        let learners = open && next.max(if eve { next_tomorrow } else { 0.0 }) * efficiency(w, s, 0.0) / efficiency(w, s, 0.67).max(1e-3) > mlc;
        // The wage: raised while a place stands empty; lowered when hands come readily; the trial either side.
        let f = &mut w.firms[firm.ix()];
        let sb = f.ext.skill(s);
        (sb.mrp, sb.cost, sb.hands, sb.stations, sb.mrp_year) = (next, mlc, hands, stations, year_next);
        sb.learners = learners;
        if sb.base <= 0.0 { sb.base = wage; }
        // Read yesterday's trial.
        let salt = firm.0.wrapping_mul(13).wrapping_add(s.0 as u32);
        if sb.posted > 0.0 && (open || wanted.iter().any(|(k, _)| *k == s)) {
            if trial(day - 1, salt) > 0.0 { sb.a_up += sb.applied_yesterday as f32; sb.w_up += sb.posted; sb.n_up += 1; } else { sb.a_dn += sb.applied_yesterday as f32; sb.w_dn += sb.posted; sb.n_dn += 1; }
        }
        if (day + salt as i32).rem_euclid(14) == 0 {
            if sb.n_up >= 3 && sb.n_dn >= 3 {
                let (au, ad) = (sb.a_up / sb.n_up as f32, sb.a_dn / sb.n_dn as f32);
                let (wu, wd) = (sb.w_up / sb.n_up as f32, sb.w_dn / sb.n_dn as f32);
                if wu > wd * 1.001 && au + ad > 0.3 {
                    let e = ((au + 0.1).ln() - (ad + 0.1).ln()) / (wu.ln() - wd.ln());
                    sb.supply += 0.25 * (e.clamp(0.2, 30.0) - sb.supply);
                }
            }
            sb.a_up = 0.0; sb.a_dn = 0.0; sb.w_up = 0.0; sb.w_dn = 0.0; sb.n_up = 0; sb.n_dn = 0;
        }
        let open = open || wanted.iter().any(|(k, _)| *k == s);
        if open {
            if sb.applied_yesterday == 0 { sb.unfilled = sb.unfilled.saturating_add(1); }
            // A place standing empty: the offer is raised toward what the hand is worth to it (the wage at which
            // the hand would just pay), the further the longer it has stood empty. (An agency, whose hands are
            // not reckoned by what they make, a step a day.)
            let worth = next.max(if eve { next_tomorrow } else { 0.0 }) / (h * (1.0 + tax)).max(1e-3);
            if sb.unfilled >= 1 && worth > sb.base { sb.base += 0.02 * sb.unfilled.min(10) as f32 * (worth - sb.base); } else if sb.unfilled >= 2 && agency { sb.base *= 1.03; }
            if sb.applied_yesterday >= 2 { sb.base *= 0.99; }
        } else {
            sb.unfilled = 0;
        }
        if hands > 0 && !new_firm && last < 0.5 * wage * h { sb.slack = sb.slack.saturating_add(1); } else { sb.slack = 0; }
        let floor = 0.05 * w.codex.base_wage;
        let base = sb.base.max(floor);
        sb.base = base;
        let posted = base * (1.0 + TRIAL * trial(day, salt));
        sb.posted = posted;
        f.set_wage(s, posted);
    }
    // Agencies keep the hands their mandate gives them (`public` sets `wanted` for crafts without lines).
    let lined: Vec<SkillId> = lines.iter().map(|l| w.codex.recipe(l.recipe).labour[0].0).collect();
    let f = &mut w.firms[firm.ix()];
    if agency { for (s, n) in f.wanted.clone() { if !wanted.iter().any(|(k, _)| *k == s) && !terms.iter().any(|(k, _)| *k == s) { wanted.push((s, n)); } } }
    f.wanted = wanted;
    for (s, t) in terms { match f.ext.terms.iter_mut().find(|(k, _)| *k == s) { Some(e) => e.1 = t, None => f.ext.terms.push((s, t)) } }
    if agency { mandate_openings(w, firm, &lined); }
    // A hand is let go when for a week they have not earned half their wage at the margin, and the firm is not
    // making money (a firm in profit keeps its people through a slack spell rather than lose them).
    let (losing, cash_short) = { let f = &w.firms[firm.ix()]; (f.avg_profit < 0.0, f.cash < f.ext.costs * 3.0) };
    for s in layoffs {
        let slack = w.firms[firm.ix()].ext.skills.iter().find(|b| b.skill == s).map(|b| b.slack).unwrap_or(0);
        if slack >= 7 && (losing || cash_short) {
            w.firms[firm.ix()].ext.skill(s).slack = 0;
            super::labour::lay_off(w, firm, s, "the work no longer pays for the hand");
        }
    }
    // Wages of those already engaged follow the offer slowly: up when the firm prospers and places go begging,
    // down (a step a day) when it has run at a loss for a week.
    let f = &w.firms[firm.ix()];
    let (loss, profit) = (f.ext.loss_days, f.avg_profit);
    let offers: Vec<(SkillId, f32)> = f.ext.skills.iter().map(|b| (b.skill, b.base)).collect();
    for p in f.staff.clone() {
        for e in w.persons[p.ix()].jobs.iter_mut().filter(|e| e.firm == firm && !e.owner) {
            let Some((_, base)) = offers.iter().find(|(s, _)| *s == e.skill) else { continue };
            if e.wage < 0.95 * base && profit > 0.0 { e.wage += 0.2 * (base - e.wage); }
            if loss >= 7 && !agency && e.wage > 1.02 * base { e.wage *= 0.99; }
        }
    }
}

/// A seller of what households buy keeps its counter open past the customary day, into the hours when those who
/// work that day can come: of the hands in a craft whose line stocks the counter, the later-taken half keep hours
/// that begin half a working day later (a sole hand keeps early or late hours as suits them); so does whoever it
/// takes on next, while the late hands are fewer. Production is the same either way; custom is not. Agencies keep
/// their mandate's hours. Bounded by the firm's lines and staff.
fn counter_hours(w: &mut World, firm: FirmId) {
    let f = &w.firms[firm.ix()];
    if f.is_agency() || f.lines.is_empty() || f.ext.suspended { return; }
    let (early, slots) = work_slots(w);
    let late = early.saturating_add(slots / 2);
    if late as u32 + slots as u32 > SLOTS_PER_DAY - 8 { return; }
    let day = w.day();
    let mut crafts: Vec<SkillId> = Vec::new();
    for l in &f.lines {
        let r = w.codex.recipe(l.recipe);
        if is_service(w, r) || !r.outputs.iter().any(|(g, _)| w.econ.home_goods.get(g.ix()).copied().unwrap_or(false)) { continue; }
        if !crafts.contains(&r.labour[0].0) { crafts.push(r.labour[0].0); }
    }
    for s in crafts {
        // (since, person, index of the engagement) for the hands on the customary day or the late one.
        let mut hands: Vec<(i32, PersonId, usize)> = Vec::new();
        for p in &w.firms[firm.ix()].staff {
            for (i, e) in w.persons[p.ix()].jobs.iter().enumerate() {
                if e.firm != firm || e.skill != s { continue; }
                if let Terms::Standing { from, slots: n, .. } = e.terms { if n == slots && (from == early || from == late) { hands.push((e.since, *p, i)); } }
            }
        }
        hands.sort();
        let n = hands.len();
        let want_late = |n: usize| if n == 1 { usize::from(hash01(firm.0 as u64, s.0 as u64, 0x10a7) < 0.5) } else { n / 2 };
        let goal = want_late(n);
        for (k, (_, p, i)) in hands.iter().enumerate() {
            let to = if k >= n - goal { late } else { early };
            let e = w.persons[p.ix()].jobs[*i];
            let Terms::Standing { days, from, .. } = e.terms else { continue };
            if from == to { continue; }
            let t = Terms::Standing { days, from: to, slots };
            // Only if it fits around whatever else they hold.
            if w.persons[p.ix()].jobs.iter().enumerate().any(|(j, o)| j != *i && (o.terms.clashes(&t, day) || t.clashes(&o.terms, day))) { continue; }
            // Not in the middle of a stint.
            if matches!(w.persons[p.ix()].activity, Activity::Work(j) if j as usize == *i) { continue; }
            w.persons[p.ix()].jobs[*i].terms = t;
        }
        let late_now = hands.iter().filter(|(_, p, i)| matches!(w.persons[p.ix()].jobs[*i].terms, Terms::Standing { from, .. } if from == late)).count();
        if late_now < want_late(n + 1) {
            let f = &mut w.firms[firm.ix()];
            if let Some((_, t)) = f.ext.terms.iter_mut().find(|(k, _)| *k == s) {
                if let Terms::Standing { days, slots: n, .. } = *t { if n == slots { *t = Terms::Standing { days, from: late, slots }; } }
            }
        }
    }
}

/// The terms of a later shift at a line: the working days of its standard terms, from the end of the standard day
/// for half its length (all year, or until the end of a season).
fn later_terms(w: &World, r: &crate::codex::Recipe, until: Option<i32>) -> Terms {
    let t = standard_terms(w, r, until);
    let (from, slots) = t.hours();
    let (from, slots) = (((from as u32 + slots as u32) % SLOTS_PER_DAY) as u8, (slots / 2).max(4));
    match t {
        Terms::Seasonal { until_day, days, .. } => Terms::Seasonal { until_day, days, from, slots },
        Terms::Standing { days, .. } => Terms::Standing { days, from, slots },
        Terms::Casual { .. } => t,
    }
}

/// The last day of the present season.
fn season_end(w: &World) -> i32 { season_end_on(w, w.day_of_year()) }
/// The last day of the season of a day of the year (today's or later, within the year to come).
fn season_end_on(w: &World, day_of_year: u32) -> i32 {
    let today = w.day_of_year();
    let doy = day_of_year % DAYS_PER_YEAR;
    let s = w.codex.season_on(doy);
    let end = w.codex.seasons.get(s.ix()).map(|d| d.start as i32 + d.days as i32 - 1).unwrap_or(DAYS_PER_YEAR as i32 - 1);
    w.day() + (day_of_year as i32 - today as i32).max(0) + (end - doy as i32).max(0)
}

/// Inputs and tools for the next couple of days at the pace the hands now work, bought from the firm's
/// suppliers or the traders, at no more than the work makes them worth.
fn buy_inputs(w: &mut World, firm: FirmId) {
    let f = &w.firms[firm.ix()];
    if f.ext.suspended || f.lines.is_empty() { return; }
    let mut want: Vec<(GoodId, f32, f32)> = Vec::new(); // (good, units, most worth paying)
    for l in f.lines.clone() {
        if f.ext.stopped.contains(&l.recipe) { continue; }
        let r = w.codex.recipe(l.recipe);
        let (all, _) = batch_hours(r);
        let s = r.labour[0].0;
        let hands = f.staff.iter().filter(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == firm && e.skill == s)).count().max(1) as f32;
        let t = standard_terms(w, r, None);
        let service = is_service(w, r);
        let batches = if service {
            f.ext.good_ref(r.outputs[0].0).map(|b| b.sales.max(1.0)).unwrap_or(hands * 3.0) / r.outputs[0].1.max(1e-3)
        } else { ((hands * hours_a_day(&t) - r.overhead_hours).max(0.5)) / all } * 2.5;
        let out_v = margin_value(w, f, r.outputs[0].0).max(f.price_of(r.outputs[0].0).unwrap_or(0.0) * 0.5);
        let per_batch_v = out_v * yield_per_batch(w, r, if service { 1.0 } else { season_now(w, r) });
        let n_in = r.inputs.len().max(1) as f32;
        for (g, q) in &r.inputs {
            let need = batches * q * w.codex.thrift(r.id, *g);
            let have = f.has(*g);
            if have < need * 0.6 {
                let cap = (per_batch_v / n_in / (q * w.codex.thrift(r.id, *g)).max(1e-6)).max(super::market_price(w, *g) * 1.1);
                want.push((*g, need - have, cap));
            }
        }
        for (g, q) in &r.tools {
            let need = q * l.stations.max(1) as f32 * 1.2;
            if f.has(*g) < need * 0.8 { want.push((*g, need - f.has(*g), super::market_price(w, *g) * 2.5)); }
        }
    }
    for (g, q, cap) in want { super::procure(w, Owner::Firm(firm), g, q, cap, Some(firm)); }
}

/// When the traders are in, a firm sends out what it holds beyond what its own custom wants, if they give at
/// least what the goods would fetch at home at the margin.
pub fn exports(w: &mut World, firm: FirmId) {
    let goods: Vec<GoodId> = w.firms[firm.ix()].ext.goods.iter().map(|b| b.good).collect();
    for g in goods {
        if super::trade::export_price(w, g).is_none() { continue; }
        let f = &w.firms[firm.ix()];
        let b = f.ext.good_ref(g).cloned().unwrap_or_default();
        // A store carried through a lean stretch keeps what letting go a day's custom to the stretch's end needs.
        let keep = (b.sales + b.lost) * cover_days(w, f, g);
        let keep = keep.max(carry_need(w, f, g, b.sales + b.lost, false).unwrap_or(0.0));
        let spare = f.has(g) - keep;
        if spare <= 0.01 { continue; }
        // What a unit kept back is worth to the firm: its price at home, the less the more stands unsold.
        let x = f.has(g) / keep.max(0.05);
        let home = b.base * (1.0 - 1.0 / b.elast.max(1.05)) / x.max(1.0);
        let q = super::trade::export(w, firm, g, spare, home);
        if q > 0.0 { w.firms[firm.ix()].ext.good(g).exported += q; }
    }
}

/// The till: owners take out what the firm does not need, put coin in when it runs low, borrow when they cannot;
/// a private firm that has long failed to pay its way, with nobody willing to stand behind it, shuts.
pub fn till(w: &mut World, firm: FirmId) {
    let f = &w.firms[firm.ix()];
    if !f.open { return; }
    // What it keeps in hand: a week of its usual costs, or of the wages of a full complement at its stations,
    // whichever is more (so that it can take on the hands its work would pay for).
    let complement: f32 = f.lines.iter().map(|l| { let r = w.codex.recipe(l.recipe); l.stations as f32 * wage_for(w, f, r.labour[0].0) * hours_a_day(&standard_terms(w, r, None)) }).sum();
    let reserve = (f.ext.costs.max(0.5) * 7.0).max(complement * 7.0).max(w.codex.base_wage * 8.0);
    // A bank's till is mostly its depositors' coin: what it may count as its own is what it holds and is owed on
    // its loans less what it owes, and never more than the till beyond the reserve it keeps against them.
    let cash = match &f.bank {
        Some(bk) => {
            let owed = bk.owed();
            let lent: f32 = f.loans.iter().map(|l| &w.loans[l.ix()]).filter(|l| !l.closed && l.lender == Owner::Firm(firm)).map(|l| l.principal).sum();
            (f.cash + lent - owed).min(f.cash - super::bank::reserve_of(w, firm) * owed)
        }
        None => f.cash,
    };
    let is_bank = f.bank.is_some();
    match f.kind {
        FirmKind::Agency(j) => {
            if cash > 3.0 * reserve && !f.lines.is_empty() { crate::law::treasury_collect(w, j, Owner::Firm(firm), cash - 3.0 * reserve, None); }
        }
        FirmKind::Coop => {
            // A co-op that works shares its surplus among its members; a fund (a co-op with no lines, which the
            // public uses to pool subscriptions) keeps what it holds, and is never shut for want of sales.
            if cash > 1.3 * reserve && !f.lines.is_empty() {
                let members: Vec<PersonId> = f.staff.clone();
                if !members.is_empty() {
                    let each = 0.5 * (cash - 1.3 * reserve) / members.len() as f32;
                    let mut out = 0.0;
                    for p in members { let before = w.firms[firm.ix()].cash; crate::law::pay_income(w, Owner::Firm(firm), p, each, IncomeKind::Profit); out += before - w.firms[firm.ix()].cash; }
                    w.firms[firm.ix()].today.dividends += out;
                }
            }
        }
        FirmKind::Private => {
            let shares = f.shares.clone();
            // (Less what it is keeping back toward premises of its own.)
            let hold = 1.3 * reserve + f.ext.saving_for.max(0.0);
            if cash > hold && f.ext.wages_owed <= 0.0 && f.loans.iter().all(|l| w.loans[l.ix()].lender == Owner::Firm(firm) || w.loans[l.ix()].closed) {
                let out = 0.5 * (cash - hold);
                pay_owners(w, firm, &shares, out);
            } else if cash < 0.5 * reserve {
                // Owners put coin in if they can spare it and the business has not been losing for long.
                let need = reserve - cash;
                let losing = w.firms[firm.ix()].ext.loss_days;
                for (o, s) in &shares {
                    if let Owner::Household(h) = o {
                        let hh = &w.households[h.ix()];
                        let spare = (hh.money - crate::decide::cushion(w, hh)).max(0.0);
                        let put = (need * s).min(spare * if losing < 14 { 0.5 } else { 0.15 });
                        if put > 0.0 { w.transfer(*o, Owner::Firm(firm), put); }
                    }
                }
                if !is_bank && w.firms[firm.ix()].cash < 0.25 * reserve && losing < 21 { super::bank::seek_loan(w, Owner::Firm(firm), reserve - w.firms[firm.ix()].cash); }
            }
            let f = &w.firms[firm.ix()];
            if f.ext.loss_days >= 28 && f.cash < f.ext.costs.max(0.1) * 2.0 && w.day() - f.founded_day > 28 {
                super::close_firm(w, firm, "it could not pay its way");
            }
        }
    }
}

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

/// Firms short of hands at a busy time post the day's work as gigs at the site: as many as places stand empty,
/// at most three, at a little over the wage for the hours. Bounded by firms with places open.
pub fn post_firm_gigs(w: &mut World, firm: FirmId) {
    let day = w.day();
    let f = &w.firms[firm.ix()];
    let mut posts = Vec::new();
    if w.is_rest_day() {
        // On a day of rest its stations stand idle. A firm whose goods sell out (custom turned away, or a shelf
        // it cannot keep stocked) takes on day hands to work them, at enough over the wage to draw people from
        // their rest, where such a hand would add more to the takings than they cost and the till can pay.
        if f.is_agency() || f.ext.suspended { return; }
        for l in &f.lines {
            let r = w.codex.recipe(l.recipe);
            if is_service(w, r) { continue; }
            let g = r.outputs[0].0;
            let Some(b) = f.ext.good_ref(g) else { continue };
            let short = b.lost > 0.1 * b.sales.max(0.1) || f.has(g) < 0.3 * b.sales;
            if !short { continue; }
            let s = r.labour[0].0;
            let Some(sb) = f.ext.skills.iter().find(|x| x.skill == s) else { continue };
            let (from, slots) = work_slots(w);
            let pay = f.wage_of(s).unwrap_or(w.codex.base_wage) * slots as f32 / SLOTS_PER_HOUR as f32 * 1.3;
            // What the day's hand adds: a whole day's making (not the average day of a hand on the week's terms),
            // all of it sold at the asking - the shelf is short, so it goes to custom that would be turned away.
            let (all, _) = batch_hours(r);
            let made = slots as f32 / SLOTS_PER_HOUR as f32 * yield_per_batch(w, r, season_now(w, r)) / all.max(1e-3) * efficiency(w, s, 0.67);
            let mat = materials_per_batch(w, f, r) / yield_per_batch(w, r, season_now(w, r)).max(1e-6);
            let sells = f.price_of(g).unwrap_or(b.base).max(0.0) * (1.0 - crate::law::sale_tax_rate(w, firm, g).clamp(0.0, 0.95));
            let adds = (made * (sells - mat)).max(sb.mrp);
            if adds < pay * (1.0 + crate::law::payroll_tax_rate(w, firm, s).max(0.0)) { continue; }
            let n = (l.stations.min(sb.hands.max(1)) as usize).min(3);
            if f.cash < 3.0 * pay * n as f32 { continue; }
            let place = w.buildings[l.site.ix()].place;
            for _ in 0..n { posts.push((place, s, from, slots, pay)); }
        }
        for (place, s, from, slots, pay) in posts {
            let g = super::post_gig(w, Owner::Firm(firm), place, s, day, from, slots, pay);
            w.econ.firm_gigs.push((g, firm));
        }
        return;
    }
    for (s, n) in &f.wanted {
        let unfilled = f.ext.skills.iter().find(|b| b.skill == *s).map(|b| b.unfilled).unwrap_or(0);
        if unfilled == 0 || *n == 0 { continue; }
        let Some(l) = f.lines.iter().find(|l| w.codex.recipe(l.recipe).labour[0].0 == *s) else { continue };
        let r = w.codex.recipe(l.recipe);
        if is_service(w, r) { continue; }
        let (from, slots) = work_slots(w);
        let place = w.buildings[l.site.ix()].place;
        let pay = f.wage_of(*s).unwrap_or(w.codex.base_wage) * slots as f32 / SLOTS_PER_HOUR as f32 * 1.1;
        for _ in 0..(*n).min(3) { posts.push((place, *s, from, slots, pay)); }
    }
    for (place, s, from, slots, pay) in posts {
        let g = super::post_gig(w, Owner::Firm(firm), place, s, day, from, slots, pay);
        w.econ.firm_gigs.push((g, firm));
    }
}
