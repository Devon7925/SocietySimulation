//! Firms: the morning plan (books, price, hiring, the till), the 08:00 round
//! of dealings with others (inputs, the trader, wage and price rules),
//! production each slot, and payroll at night.
use super::conduct::{self, report_rule, tally, would_defy};
use super::labour::{lay_off_note, leave_job};
use super::market::{export_glut, firm_buy, import_price, market_price, quote};
use super::*;
use crate::enforce::Trail;
use crate::law;
use crate::statute::{Act, Action, Clause, Mode};

/// What `labour` units of effective labour (effort summed over workers) make in a full day.
pub(crate) fn daily_output(w: &World, kind: FirmKind, labour: f32) -> f32 {
    productivity(kind) * tech_factor(w, kind) * yield_of(labour) * WORK_DAY_SLOTS / SLOTS_PER_HOUR as f32
}

/// Mean effective labour per worker as last observed (0.8 for those who have not yet worked).
fn avg_effort(w: &World, fid: FirmId) -> f32 {
    let ws = &w.firms[fid.ix()].workers;
    if ws.is_empty() { return 0.8; }
    let sum: f32 = ws.iter().map(|p| { let e = w.person(*p).work.effort; if e > 0.0 { e } else { 0.8 } }).sum();
    (sum / ws.len() as f32).clamp(0.3, 1.4)
}

/// How many people the premises can usefully hold (`Firm::capacity`, or the usual size of such a firm if unset).
fn places(f: &Firm) -> usize {
    if f.capacity > 0 { return f.capacity as usize; }
    match f.kind { FirmKind::Farm => 7, FirmKind::Lumberyard | FirmKind::Workshop => 6, FirmKind::Brewery => 5, FirmKind::Tavern => 4, _ => 3 }
}

/// How fast a manager's sense of what usually sells, is made and is fetched follows the days (about a ten-day memory).
const TREND: f32 = 0.1;

/// The market for one good as its makers can all see it.
pub(super) struct MarketView {
    /// What they usually sell in a day between them, and what their present hands can make in a day (averaged over the week).
    pub(super) sales: f32,
    pub(super) can_make: f32,
    /// How much has lately stood in their sheds, and how much they like to keep there.
    pub(super) shed: f32,
    pub(super) target: f32,
    /// The smallest crew among those with room for another hand, and the largest crew.
    pub(super) fewest: usize,
    pub(super) most: usize,
}

/// What would sell in a day if it were made: what does sell, what townspeople have lately
/// bought from the trader instead, and enough to bring low sheds back up over a week.
pub(super) fn wanted_of(w: &World, good: Good, m: &MarketView) -> f32 {
    m.sales + w.econ.import_rate[good as usize] + (0.6 * m.target - m.shed).max(0.0) / DAYS_PER_WEEK as f32
}

pub(super) fn market_view(w: &World, good: Good) -> MarketView {
    let mut m = MarketView { sales: 0.0, can_make: 0.0, shed: 0.0, target: 0.0, fewest: usize::MAX, most: 0 };
    for f in &w.firms {
        if f.kind.output() != Some(good) || !f.open || f.suspended { continue; }
        let n = f.workers.len();
        m.sales += f.econ.sales_rate;
        m.can_make += daily_output(w, f.kind, n as f32 * avg_effort(w, f.id)) * 6.0 / DAYS_PER_WEEK as f32;
        m.shed += f.econ.shed;
        m.target += shed_target(f);
        if n < places(f) { m.fewest = m.fewest.min(n); }
        m.most = m.most.max(n);
    }
    m
}

/// The stock a producer likes to have in the shed: some days of what it usually sells.
fn shed_target(f: &Firm) -> f32 {
    let usual = if f.econ.sales_rate > 0.0 { f.econ.sales_rate } else { f.avg_sales };
    // Calibrates days of usual sales a producer likes in the shed.
    (usual * 2.0).max(3.0)
}

fn is_owner_at(w: &World, p: PersonId, fid: FirmId) -> bool { w.person(p).job.as_ref().map(|j| j.firm == fid && j.owner).unwrap_or(false) }

// ------------------------------------------------------------ morning plan

pub(crate) fn plan_firms(w: &mut World) {
    if w.weekday() == 0 { market::drift_trader(w); }
    for g in 0..N_GOODS {
        let today = std::mem::take(&mut w.econ.imported_today[g]);
        w.econ.import_rate[g] += 2.0 * TREND * (today - w.econ.import_rate[g]);
    }
    // What the cheapest idle hand in town would work for (see `EconState::idle_reserve`).
    let day = w.day();
    let mut least = f32::MAX;
    for i in 0..w.persons.len() {
        let p = &w.persons[i];
        if !p.present || p.job.is_some() || p.jailed_until.is_some() || !(ADULT_AGE..ELDER_AGE).contains(&p.age_on(day)) { continue; }
        least = least.min(labour::reservation_wage(w, p.id));
    }
    w.econ.idle_reserve = if least < f32::MAX { least.max(1.0) } else { 0.0 };
    for i in 0..w.firms.len() { plan_firm(w, FirmId(i as u32)); }
}

/// A public body: its head-count (`capacity`) and wage (`wage_offer`) are set
/// by whoever created it. Post vacancies up to the target while the treasury
/// can pay, dismiss above it.
fn plan_org(w: &mut World, fid: FirmId) {
    let (jur, target, wage, kind, name) = {
        let f = &mut w.firms[fid.ix()];
        f.yesterday = f.today;
        f.today = Ledger::default();
        f.open = true;
        f.suspended = false;
        f.sell_price = 0.0;
        (f.jur, f.capacity as usize, f.wage_offer, f.kind, f.name.clone())
    };
    let ws = w.firms[fid.ix()].workers.clone();
    for p in &ws {
        if let Some(j) = w.persons[p.ix()].job.as_mut() { if j.firm == fid { j.wage = wage; } }
    }
    while w.firms[fid.ix()].workers.len() > target {
        let Some(&p) = w.firms[fid.ix()].workers.last() else { break };
        leave_job(w, p, &format!("Dismissed from the {name}."));
        w.firms[fid.ix()].workers.retain(|x| *x != p);
    }
    let treasury = w.polity.jurisdictions.get(jur.ix()).map(|j| j.treasury).unwrap_or(0.0);
    let n = w.firms[fid.ix()].workers.len();
    // Nobody is taken on whom the treasury could not keep: ten days of the newcomer's
    // pay in hand, beside three of everyone else's. (A post offered from a nearly empty
    // chest is given up again within the week, before the newcomer's work has brought
    // anything in - and a town that has lost its clerk never gets its books kept again.)
    w.firms[fid.ix()].vacancies = if treasury > wage * (10.0 + 3.0 * n as f32) { target.saturating_sub(n) as u32 } else { 0 };
    if kind == FirmKind::Works {
        // What the crew is for is written in the statute that funds it.
        let mut found = None;
        for (s, _, c) in w.active_clauses() {
            if let Clause::PublicWorks(pw) = c {
                if s.jur != jur { continue; }
                let exact = pw.jobs as usize == target && (pw.wage - wage).abs() < 0.01;
                if exact || found.is_none() { found = Some(pw.project); }
                if exact { break; }
            }
        }
        if let Some(p) = found { w.firms[fid.ix()].econ.project = p; }
    }
}

fn plan_firm(w: &mut World, fid: FirmId) {
    let kind = w.firms[fid.ix()].kind;
    if kind.is_org() { plan_org(w, fid); return; }
    let today = w.day();

    // --- Yesterday's books.
    let last = {
        let f = &mut w.firms[fid.ix()];
        let d = f.today;
        let profit = d.revenue - d.wages - d.input_cost - d.tax;
        let operated = d.produced > 0.0 || d.sold > 0.0 || d.wages > 0.0;
        f.avg_profit = 0.75 * f.avg_profit + 0.25 * profit;
        f.avg_sales = 0.7 * f.avg_sales + 0.3 * d.sold;
        f.econ.loss_days = if operated && profit < -0.5 { f.econ.loss_days + 1 } else { f.econ.loss_days.saturating_sub(1) };
        f.yesterday = d;
        f.today = Ledger::default();
        d
    };
    if !w.firms[fid.ix()].open && !try_reopen(w, fid) { return; }
    let Some(mgr) = ensure_manager(w, fid) else {
        // Nobody to run it: it stands idle until someone is taken on to do so.
        // A co-operative or state firm takes the first comer; private owners
        // with nobody of their own to put in charge hire if the till can pay.
        let f = &mut w.firms[fid.ix()];
        f.vacancies = match f.owner { Owner::Household(_) => (f.cash > f.wage_offer) as u32, Owner::None => 0, _ => 1 };
        f.suspended = true;
        return;
    };

    // --- A firm shut yesterday because its work is forbidden opens its doors
    // again this morning: the manager faces the choice afresh when work or
    // trade begins. After three whole days shut, the hands are let go.
    {
        let jailed = w.person(mgr).jailed_until.is_some();
        let f = &mut w.firms[fid.ix()];
        let idle = f.econ.shut_day == Some(today - 1) && last.produced <= 0.0 && last.sold <= 0.0;
        f.econ.idle_days = if idle { f.econ.idle_days + 1 } else { 0 };
        f.illicit = f.econ.cap.map(|c| c.0);
        f.suspended = jailed && f.workers.len() <= 1;
    }
    if w.firms[fid.ix()].econ.idle_days == 3 { while lay_off(w, fid, "the work is forbidden now") {} }
    if w.firms[fid.ix()].suspended { w.firms[fid.ix()].vacancies = 0; return; }

    let ws = w.firms[fid.ix()].workers.clone();
    let n = ws.len();
    let eff = avg_effort(w, fid);
    let ref_worker = ws.iter().copied().find(|p| !is_owner_at(w, *p, fid)).unwrap_or(mgr);
    // A wage subsidy makes each hand cheaper to the employer.
    let wcost = 1.0 - law::subsidy_rate(w, ref_worker, Priced::Wage).clamp(0.0, 0.95);
    let median = w.stats.median_wage.max(1.0);
    let owner = w.firms[fid.ix()].owner;
    let coop = matches!(owner, Owner::Coop(_));
    let state = matches!(owner, Owner::State(_));
    // Whom the manager has in mind when a price rule depends on the buyer.
    let rep = w.firms[fid.ix()].econ.last_buyer.filter(|b| w.persons.get(b.ix()).map(|p| p.present).unwrap_or(false)).unwrap_or(mgr);

    if is_service(kind) {
        // --- Service firms price by how busy they are and staff to demand.
        // Calibrates cups one tavern hand can serve in a day.
        let per_staff = match kind { FirmKind::Tavern => 18.0, FirmKind::Clinic => 7.0, _ => 14.0 };
        let demand = if kind == FirmKind::School { w.persons.iter().filter(|p| p.present && p.enrolled).count() as f32 } else { w.firms[fid.ix()].avg_sales };
        let util = demand / (n.max(1) as f32 * per_staff);
        let base = base_price(kind);
        let floor = if kind == FirmKind::Tavern { market_price(w, Good::Ale) * input_per_unit(kind) * 1.15 } else { base * 0.2 };
        {
            let f = &mut w.firms[fid.ix()];
            // Calibrates how busy a service must be before it raises its price, and how idle before it cuts it.
            if util > 0.9 { f.price *= 1.035; } else if util < 0.5 { f.price *= 0.96; }
            f.price = f.price.min(base * 6.0).max(floor);
        }
        let sell = quote(w, &w.firms[fid.ix()], rep).0;
        let f = &mut w.firms[fid.ix()];
        f.sell_price = sell;
        let want = ((demand / (per_staff * 0.8)).ceil().max(1.0) as usize).min(places(f));
        let rev_per_staff = (last.revenue - last.input_cost) / n.max(1) as f32;
        f.econ.mrp = rev_per_staff;
        f.vacancies = (n < want && (f.avg_profit > -1.0 || n == 0) && rev_per_staff > f.wage_offer * wcost * 0.8) as u32;
        let thin = n > want && n > 1;
        f.econ.low_days = if thin { f.econ.low_days + 1 } else { 0 };
        if kind == FirmKind::Tavern { f.input *= 0.99; }
        // Calibrates days of too little work before a hand is let go: one slack week is not a trend.
        if thin && f.econ.low_days >= 6 {
            f.econ.low_days = 0;
            lay_off(w, fid, "not enough custom");
        }
    } else if let Some(good) = kind.output() {
        // --- Producers: price by stock against what usually sells.
        let gate = import_price(w, good);
        let hi = gate * 1.7;
        // What the trader pays sets a floor: nobody sells at home for less than they can get at the gate.
        let abroad = market::export_price(w, good);
        // What the manager has seen lately: slow averages, since one market day's rush is not a trend.
        let (sales, made, shed, settled) = {
            // A firm new to its manager's eye is taken to be selling what its present hands make.
            let expected = daily_output(w, kind, n as f32 * eff) * 6.0 / DAYS_PER_WEEK as f32;
            let f = &mut w.firms[fid.ix()];
            let stock = f.stock;
            let e = &mut f.econ;
            if e.watched == 0 {
                e.sales_rate = expected;
                e.made_rate = expected;
                e.shed = stock;
            } else {
                // Custom comes in a weekly round (market days, the rest day), so sales and output are reckoned by the week.
                e.week_sold += last.sold;
                e.week_made += last.produced;
                e.week_days += 1;
                if e.week_days >= DAYS_PER_WEEK {
                    let d = e.week_days as f32;
                    e.sales_rate = 0.5 * e.sales_rate + 0.5 * e.week_sold / d;
                    e.made_rate = 0.5 * e.made_rate + 0.5 * e.week_made / d;
                    (e.week_sold, e.week_made, e.week_days) = (0.0, 0.0, 0);
                }
                e.shed += 2.0 * TREND * (stock - e.shed);
            }
            e.watched = e.watched.saturating_add(1);
            (e.sales_rate, e.made_rate, e.shed, e.watched > DAYS_PER_WEEK)
        };
        let target = shed_target(&w.firms[fid.ix()]);
        // What a unit costs to make with the present hands: their wages, the going wage for
        // each owner's own day, and the materials that go into it.
        let unit_cost = {
            let made = daily_output(w, kind, n as f32 * eff);
            let (mut pay, mut owners) = (0.0f32, 0.0f32);
            for p in &ws { if let Some(j) = w.person(*p).job.as_ref() { if j.owner { owners += 1.0; } else { pay += j.wage; } } }
            let materials = kind.input().map(|g| market_price(w, g)).unwrap_or(0.0) * input_per_unit(kind);
            if made > 0.5 { (pay + owners * median) / made + materials } else { 0.0 }
        };
        let plenty = { let m = market_view(w, good); m.can_make > m.sales * 1.03 };
        {
            let f = &mut w.firms[fid.ix()];
            // The price follows how the shed has stood over some days, not one day's emptiness after market.
            // (Faster when townspeople are having to buy the good from the trader at his price.)
            let dear_abroad = w.econ.import_rate[good as usize] > 0.03 * sales.max(1.0);
            // (And not at all while the town's makers can already make more than they sell: a shed
            // emptied by the week's custom is then no sign that more would be paid.)
            // Calibrates daily price steps: slow enough (1-2%) that prices do not chase one market day.
            if shed < 0.35 * target && (dear_abroad || !plenty) {
                // (Never past what the trader asks at the gate: above that, custom simply goes to him.)
                let step = if dear_abroad || shed < 0.1 * target { 1.02 } else { 1.01 };
                f.price = (f.price * step).min((gate * 0.98).max(f.price));
            }
            // Calibrates how full the shed must stand (against its target) before the price is cut, and cut faster.
            else if shed > 2.0 * target { f.price *= 0.98; }
            else if shed > 1.0 * target { f.price *= 0.99; }
            // Nobody goes on selling for much less than the goods cost to make (they make
            // fewer instead) - unless the shed is overflowing and they must be got rid of.
            // Calibrates nobody sells below cost unless overstocked: keeps a glut from starting a price war that empties the firms.
            // (Nor can cost be asked where the trader sells for less.)
            let floor = (unit_cost * if f.stock > 4.0 * target { 0.5 } else { 1.0 }).min(gate * 0.98);
            f.price = f.price.min(hi).max((good.base_price() * 0.25).max(floor).max(abroad));
        }
        let sell = quote(w, &w.firms[fid.ix()], rep).0;
        w.firms[fid.ix()].sell_price = sell;
        // Hands are taken on and let go by what the good usually fetches, not by one day's ticket.
        let usual = {
            let e = &mut w.firms[fid.ix()].econ;
            if e.usual_price <= 0.0 { e.usual_price = sell; } else { e.usual_price += TREND * (sell - e.usual_price); }
            e.usual_price
        };

        // --- Hiring: one more pair of hands is worth what they would add to the day's takings.
        let in_px = kind.input().map(|g| market_price(w, g)).unwrap_or(0.0);
        let p_net = usual * (1.0 - law::sale_tax_rate(w, fid, good).clamp(0.0, 0.95)) - in_px * input_per_unit(kind);
        let out = |l: usize| daily_output(w, kind, l as f32 * eff);
        let (cap, cash, loss_days, wage_offer) = {
            let f = &w.firms[fid.ix()];
            (places(f), f.cash, f.econ.loss_days, f.wage_offer)
        };
        // More output fetches the going price only if customers would take it; otherwise it is
        // worth what the trader would give. A manager judges that as anyone at market can: by
        // what all who make the good sell between them, what they can make, and how their sheds
        // stand. One firm's own sales say little - custom goes to whichever stall is cheapest
        // that week.
        //
        // `short`: the town's makers cannot between them make what would sell (what does sell,
        // what townspeople have lately bought from the trader instead, and enough to bring low
        // sheds back up) by at least half of what one more hand here would make - and this is
        // the firm with the fewest hands, whose turn it is to take one on.
        // `piling`: goods are standing unsold and the town's makers could meet their custom
        // without this firm's last hand - and this is the firm with the most hands.
        let week = 6.0 / DAYS_PER_WEEK as f32;
        let m = market_view(w, good);
        let wanted = wanted_of(w, good, &m);
        let _ = made;
        // Calibrates how much of one more hand's output must be wanted before a place is opened.
        let short = settled && n == m.fewest && wanted - m.can_make > 0.5 * (out(n + 1) - out(n)) * week;
        // A business just set up takes on the hands its founder reckoned on (`enterprise`): it has
        // custom to win, not custom to wait for.
        let starting = { let e = &w.firms[fid.ix()].econ; e.founded_day.is_some_and(|d| today - d < 56) && n < 1 + e.crew_plan as usize };
        let short = short || starting;
        let piling = settled && n > 0 && n == m.most && m.shed > m.target && m.can_make - (out(n) - out(n - 1)) * week >= m.sales * 1.02;
        let abroad_net = abroad - in_px * input_per_unit(kind);
        let mrp_next = (out(n + 1) - out(n)) * if short { p_net.max(abroad_net) } else { abroad_net };
        let mrp_last = if n > 0 { (out(n) - out(n - 1)) * (p_net * if piling { 0.5 } else { 1.0 }).max(abroad_net) } else { f32::INFINITY };
        if coop {
            // Members admit another while that does not thin their own share below what they could earn elsewhere.
            let avg_now = out(n) * p_net / n.max(1) as f32;
            let avg_next = out(n + 1) * p_net / (n + 1) as f32;
            let solidarity = if n > 0 { ws.iter().map(|p| w.person(*p).prefs[Pref::Community]).sum::<f32>() / n as f32 } else { 0.5 };
            let f = &mut w.firms[fid.ix()];
            f.econ.mrp = mrp_next;
            f.vacancies = (n < cap && short && avg_next >= (avg_now * 0.9).max(median * (1.2 - 0.3 * solidarity))) as u32;
            f.wage_offer = avg_next.max(1.0);
        } else {
            let junior = junior_of(w, fid);
            let f = &mut w.firms[fid.ix()];
            f.econ.mrp = mrp_next;
            f.vacancies = (n < cap && mrp_next > wage_offer * wcost * 1.05) as u32;
            if f.vacancies > 0 {
                // A place nobody takes is a place that pays too little.
                f.econ.unfilled += 1;
                if f.econ.unfilled >= 2 { f.wage_offer = (mrp_next * 0.97 / wcost).min(f.wage_offer * 1.08); }
            } else {
                f.econ.unfilled = 0;
                // Another hand would not pay at this wage: while there is anyone in town looking for
                // work, try offering less - down to what the cheapest of them would take, and no
                // further. (What the hand would make is worth the going price if customers would
                // take it, and what the trader gives if not: so when work is short at home, labour
                // gets cheap enough to be worth employing for the trader, and no cheaper.)
                let idle = w.econ.idle_reserve;
                if n < cap && idle > 0.0 { f.wage_offer = (f.wage_offer * 0.985).max(idle * 0.95).max(1.0).min(f.wage_offer); }
            }
            // A hand is let go when goods are piling up and the firm could do without them, when they
            // bring in less than half their wage whatever the price, or when the till is empty.
            // Calibrates a hand is kept while they bring in at least half their wage, unless goods are piling up.
            let surplus = junior.map(|(_, wage)| (piling && mrp_last < wage * wcost * 0.8) || mrp_last < wage * wcost * 0.5 || (cash < -5.0 && loss_days > 2)).unwrap_or(false);
            f.econ.low_days = if surplus { f.econ.low_days + 1 } else { 0 };
            // Calibrates days of too little work before a hand is let go: one slack week is not a trend.
            if surplus && f.econ.low_days >= 6 {
                f.econ.low_days = 0;
                lay_off(w, fid, "not enough work to cover the wage");
            }
        }
        // Stock spoils.
        let f = &mut w.firms[fid.ix()];
        if good == Good::Food { f.stock *= 0.97; } else if good == Good::Ale { f.stock *= 0.995; }
    }

    // --- Wages drift toward the going offer when the firm prospers and are cut when it bleeds.
    if !coop {
        let (offer, profit, loss_days) = { let f = &w.firms[fid.ix()]; (f.wage_offer, f.avg_profit, f.econ.loss_days) };
        for p in w.firms[fid.ix()].workers.clone() {
            // (A wage is not cut through a legal floor: whether to pay under it is weighed at the 08:00 round, not drifted into.)
            let floor = if loss_days >= 4 && !state { w.person(p).job.as_ref().and_then(|j| law::price_bounds(w, Priced::Wage, p, j.wage)).map(|b| b.min).unwrap_or(0.0) } else { 0.0 };
            let Some(j) = w.persons[p.ix()].job.as_mut() else { continue };
            if j.owner || j.firm != fid { continue; }
            if j.wage < offer * 0.97 && profit > 0.0 { j.wage += (offer - j.wage) * 0.25; }
            // Calibrates daily wage cut at a firm losing money: wages are sticky downward.
            if loss_days >= 4 && !state && j.wage * 0.99 >= floor { j.wage *= 0.99; }
        }
    }
    if w.firms[fid.ix()].econ.idle_days > 0 { w.firms[fid.ix()].vacancies = 0; }

    // --- The till: owners take profit out and put money in when it is empty.
    // Coins only move here: till to household (through `law::pay_income`),
    // household to till, till to and from the treasury.
    let reserve = (last.wages + last.input_cost).max(8.0) * 4.0 + 15.0;
    let (cash, loss_days) = { let f = &w.firms[fid.ix()]; (f.cash, f.econ.loss_days) };
    match owner {
        Owner::Household(h) => {
            if cash > reserve {
                let payout = (cash - reserve) * 0.6;
                let to = if is_owner_at(w, mgr, fid) { Some(mgr) } else if h.ix() < w.households.len() { w.head_of(h) } else { None };
                if let Some(to) = to {
                    w.firms[fid.ix()].cash -= payout;
                    money::pay(w, to, payout, IncomeKind::Profit);
                }
            } else if cash < 0.0 && h.ix() < w.households.len() {
                let put = (-cash).min(w.households[h.ix()].money.max(0.0) * 0.5);
                w.households[h.ix()].money -= put;
                w.firms[fid.ix()].cash += put;
            }
            if w.firms[fid.ix()].cash < -10.0 && loss_days > 5 { close_firm(w, fid, "it could not pay its way"); }
        }
        Owner::State(j) => {
            if cash > reserve {
                w.firms[fid.ix()].cash -= cash - reserve;
                money::to_treasury(w, j, cash - reserve);
            } else if cash < 0.0 {
                let put = money::from_treasury(w, j, -cash);
                w.firms[fid.ix()].cash += put;
            }
            if w.firms[fid.ix()].cash < -40.0 { close_firm(w, fid, "the treasury could not keep it running"); }
        }
        Owner::Coop(_) => { if cash < -30.0 && loss_days > 6 { close_firm(w, fid, "the co-operative ran out of money"); } }
        Owner::None => { if cash < -10.0 && loss_days > 5 { close_firm(w, fid, "nobody would stand behind it"); } }
    }
}

/// A shuttered firm reopens when whoever stands behind it can stake it again.
fn try_reopen(w: &mut World, fid: FirmId) -> bool {
    let (owner, closed, cash, name) = { let f = &w.firms[fid.ix()]; (f.owner, f.econ.closed_day, f.cash, f.name.clone()) };
    // (Whoever gave a business up as not worth their while does not open it again; it is for someone else to try.)
    if w.day() - closed < 5 || w.firms[fid.ix()].econ.given_up { return false; }
    match owner {
        Owner::Household(h) if h.ix() < w.households.len() => {
            let stake = (20.0 - cash).max(40.0);
            if w.households[h.ix()].money <= stake + 20.0 { return false; }
            // The owners' own coins go into the till.
            w.households[h.ix()].money -= stake;
            w.firms[fid.ix()].cash += stake;
        }
        Owner::State(j) => { if w.polity.jurisdictions.get(j.ix()).map(|j| j.treasury).unwrap_or(0.0) < 40.0 { return false; } }
        Owner::Coop(_) => { if cash < -30.0 { return false; } }
        _ => return false,
    }
    let f = &mut w.firms[fid.ix()];
    f.open = true;
    f.econ.loss_days = 0;
    w.chronicle("economy", format!("{name} has reopened."));
    true
}

/// Whoever runs the firm day to day: the sitting manager if still on the
/// staff; else an adult of the owning household; else the ablest hand.
fn ensure_manager(w: &mut World, fid: FirmId) -> Option<PersonId> {
    let (owner, kind, name) = {
        let f = &w.firms[fid.ix()];
        if let Some(m) = f.manager {
            let p = w.person(m);
            if p.present && p.job.as_ref().map(|j| j.firm == fid).unwrap_or(false) { return Some(m); }
        }
        (f.owner, f.kind, f.name.clone())
    };
    let today = w.day();
    let mut found = None;
    if let Owner::Household(h) = owner {
        if h.ix() < w.households.len() {
            let mut cands: Vec<PersonId> = w.adults_of(h).into_iter().filter(|c| {
                let p = w.person(*c);
                p.age_on(today) < 72.0 && p.job.as_ref().map(|j| j.firm == fid || !j.owner).unwrap_or(true)
            }).collect();
            cands.sort_by(|a, b| w.person(*b).skill.total_cmp(&w.person(*a).skill).then(a.cmp(b)));
            if let Some(&c) = cands.first() {
                if !w.person(c).job.as_ref().map(|j| j.firm == fid).unwrap_or(false) {
                    leave_job(w, c, "");
                    w.persons[c.ix()].job = Some(Job { firm: fid, wage: 0.0, role: kind.role(), since_day: today, owner: true });
                    if !w.firms[fid.ix()].workers.contains(&c) { w.firms[fid.ix()].workers.push(c); }
                    w.note(c, "work", format!("Took over the running of {name}."));
                }
                if let Some(j) = w.persons[c.ix()].job.as_mut() { j.owner = true; j.wage = 0.0; }
                found = Some(c);
            }
        }
    }
    if found.is_none() {
        let mut best: Option<(f32, PersonId)> = None;
        for &p in &w.firms[fid.ix()].workers {
            let x = w.person(p);
            if !x.present || !x.job.as_ref().map(|j| j.firm == fid).unwrap_or(false) { continue; }
            let score = x.skill + x.education;
            if best.map(|(s, _)| score > s).unwrap_or(true) { best = Some((score, p)); }
        }
        found = best.map(|(_, p)| p);
        if let (Some(m), Owner::State(_)) = (found, owner) {
            let floor = w.stats.median_wage * 1.2;
            if let Some(j) = w.persons[m.ix()].job.as_mut() { j.wage = j.wage.max(floor); }
        }
    }
    w.firms[fid.ix()].manager = found;
    found
}

/// The most recently hired hand who is neither owner nor manager, and their wage.
fn junior_of(w: &World, fid: FirmId) -> Option<(PersonId, f32)> {
    let f = &w.firms[fid.ix()];
    let mut pick: Option<(i32, PersonId, f32)> = None;
    for &p in &f.workers {
        if Some(p) == f.manager { continue; }
        let Some(j) = w.person(p).job.as_ref() else { continue };
        if j.owner || j.firm != fid { continue; }
        if pick.map(|(d, _, _)| j.since_day > d).unwrap_or(true) { pick = Some((j.since_day, p, j.wage)); }
    }
    pick.map(|(_, p, wage)| (p, wage))
}

/// Let the newest hand go. False if there is nobody to let go.
pub(crate) fn lay_off(w: &mut World, fid: FirmId, why: &str) -> bool {
    let Some((p, _)) = junior_of(w, fid) else { return false };
    let msg = lay_off_note(&w.firms[fid.ix()].name, why);
    leave_job(w, p, &msg);
    true
}

pub(crate) fn close_firm(w: &mut World, fid: FirmId, why: &str) {
    let name = w.firms[fid.ix()].name.clone();
    for p in w.firms[fid.ix()].workers.clone() {
        let owner = is_owner_at(w, p, fid);
        leave_job(w, p, &if owner { format!("{name} has shut its doors.") } else { format!("{name} has shut. I am out of work.") });
    }
    let today = w.day();
    let f = &mut w.firms[fid.ix()];
    f.workers.clear();
    f.manager = None;
    f.open = false;
    f.vacancies = 0;
    f.econ.closed_day = today;
    let text = if why.is_empty() { format!("{name} has closed.") } else { format!("{name} has closed: {why}.") };
    w.chronicle("economy", text);
}

// ---------------------------------------------------------- the 08:00 round

/// Business hours: each firm settles where it stands on price and wage rules,
/// checks that it may lawfully keep its people, buys the day's inputs and
/// sells any glut to the trader.
pub(crate) fn business_round(w: &mut World) {
    // Whether each worker may lawfully be kept is asked daily while some rule
    // forbids employing somebody, and weekly otherwise (so the wish is on record).
    let employ_rule = w.active_clauses().any(|(_, _, c)| matches!(c, Clause::Conduct(c) if c.action == Action::Employ && c.mode == Mode::Forbid));
    let check_employ = employ_rule || w.weekday() == 0;
    for i in 0..w.firms.len() {
        let fid = FirmId(i as u32);
        let (kind, mgr) = {
            let f = &w.firms[i];
            if f.kind.is_org() || !f.open || f.suspended { continue; }
            let Some(mgr) = f.manager else { continue };
            (f.kind, mgr)
        };
        decide_cap(w, fid, mgr);
        review_staff(w, fid, mgr, check_employ);
        if w.firms[i].econ.idle_days > 0 || !w.firms[i].open { continue; }
        if kind == FirmKind::Tavern {
            let f = &w.firms[i];
            let need = (f.avg_sales * input_per_unit(kind)).max(2.0);
            if f.input < need * 1.3 { let q = need * 2.2 - f.input; firm_buy(w, fid, Good::Ale, q); }
        } else if let Some(input) = kind.input() {
            let n = w.firms[i].workers.len() as f32;
            let need = daily_output(w, kind, n * avg_effort(w, fid)) * input_per_unit(kind);
            let have = w.firms[i].input;
            if have < need * 1.2 { firm_buy(w, fid, input, need * 2.0 + 1.0 - have); }
        }
        if kind.output().is_some() {
            let f = &w.firms[i];
            let target = shed_target(f);
            if f.stock > 3.5 * target { export_glut(w, fid, 2.5 * target); }
        }
    }
}

/// Legal price limits. Under a floor the firm charges the floor. Over a
/// ceiling the manager chooses: honour it in `sell_price`, or sell above it
/// and take the risk (`Firm::illicit`). State firms always honour it.
fn decide_cap(w: &mut World, fid: FirmId, mgr: PersonId) {
    let (kind, price, owner, sales, place, last_buyer) = { let f = &w.firms[fid.ix()]; (f.kind, f.price, f.owner, f.avg_sales, f.place, f.econ.last_buyer) };
    let Some(target) = priced_of(kind) else { return };
    let rep = last_buyer.filter(|b| w.persons.get(b.ix()).map(|p| p.present).unwrap_or(false)).unwrap_or(mgr);
    let today = w.day();
    let mut cap = None;
    let mut sell = price;
    if let Some(b) = law::price_bounds(w, target, rep, price) {
        let k = measure(kind);
        let (lo, hi) = (b.min * k, b.max * k);
        if price > hi {
            let hi = hi.max(0.01);
            let gain = (price - hi) * sales.max(1.0) * if matches!(owner, Owner::Coop(_)) { 0.5 } else { 1.0 };
            let at = if is_service(kind) || w.map.market.ix() >= w.places.len() { place } else { w.map.market };
            let defy = !matches!(owner, Owner::State(_)) && would_defy(w, mgr, b.statute, b.clause, gain, at, Trail::Seen, 3.0, price);
            tally(w, b.statute, defy);
            if defy { cap = Some((b.statute, b.clause as u32)); } else {
                sell = hi;
                // What obeying costs them today.
                w.persons[mgr.ix()].felt.constrained += gain;
            }
        } else if price < lo {
            sell = lo;
            tally(w, b.statute, false);
        }
    }
    let f = &mut w.firms[fid.ix()];
    f.econ.cap = cap;
    f.sell_price = sell;
    if let Some((sid, _)) = cap { f.illicit = Some(sid); } else if !conduct::defying(f, Action::Produce, today) && !conduct::defying(f, Action::Sell, today) { f.illicit = None; }
}

/// Wage limits and the lawfulness of each person's employment.
fn review_staff(w: &mut World, fid: FirmId, mgr: PersonId, check_employ: bool) {
    let (owner, place, mrp, name) = { let f = &w.firms[fid.ix()]; (f.owner, f.place, f.econ.mrp, f.name.clone()) };
    if matches!(owner, Owner::Coop(_)) { return; }
    let state = matches!(owner, Owner::State(_));
    for p in w.firms[fid.ix()].workers.clone() {
        let Some((mut wage, boss)) = w.person(p).job.as_ref().filter(|j| j.firm == fid).map(|j| (j.wage, j.owner)) else { continue };
        if boss { continue; }
        if let Some(b) = law::price_bounds(w, Priced::Wage, p, wage) {
            if wage < b.min {
                // Under the legal wage: pay up, or keep paying short and hope the books are not read.
                let gap = b.min - wage;
                let defy = !state && would_defy(w, mgr, b.statute, b.clause, gap * 2.0, place, Trail::Paper, 1.0, wage);
                tally(w, b.statute, defy);
                if !defy {
                    wage = b.min;
                } else if w.rng.chance(0.2) {
                    let what = format!("paying {} below the legal wage", w.person(p).full_name());
                    if report_rule(w, mgr, b.statute, b.clause, place, Trail::Paper, gap, gap, what, Some(p), None, wage) { wage = b.min; }
                }
            } else if wage > b.max {
                wage = b.max.max(0.0);
                tally(w, b.statute, false);
            }
            if let Some(j) = w.persons[p.ix()].job.as_mut() { j.wage = wage; }
        }
        if check_employ {
            let mut act = Act::new(Action::Employ, place, (mrp - wage + 2.0).max(1.0));
            act.wage = wage;
            act.other = Some(p);
            act.firm = Some(fid);
            let lawful = if state { law::permitted(w, mgr, &act) } else { law::attempt(w, mgr, &act).proceeds() };
            if !lawful { leave_job(w, p, &format!("{name} can no longer lawfully employ me.")); }
        }
    }
}

// --------------------------------------------------------------- production

/// Every slot: turn the effort of the workers on site into goods (or, for a
/// works crew, into amenity or progress on a house), then reset it.
pub(crate) fn produce(w: &mut World) {
    for i in 0..w.firms.len() {
        let e = w.firms[i].effort_now;
        if e == 0.0 { continue; }
        w.firms[i].effort_now = 0.0;
        if nothing(e) { continue; }
        let kind = w.firms[i].kind;
        let a = productivity(kind);
        if a > 0.0 {
            if !w.firms[i].open || w.firms[i].suspended { continue; }
            if !conduct::production_allowed(w, FirmId(i as u32)) { continue; }
            let mut out = a * tech_factor(w, kind) * yield_of(e) / SLOTS_PER_HOUR as f32;
            let per = input_per_unit(kind);
            let f = &mut w.firms[i];
            if per > 0.0 {
                let need = out * per;
                if f.input < need { out *= f.input.max(0.0) / need.max(1e-9); }
                f.input = (f.input - out * per).max(0.0);
            }
            f.stock += out;
            f.today.produced += out;
        } else if kind == FirmKind::Works {
            let (jur, project) = (w.firms[i].jur, w.firms[i].econ.project);
            match project {
                Project::Amenities => { if let Some(j) = w.polity.jurisdictions.get_mut(jur.ix()) { j.amenity = (j.amenity + e * 0.0135).min(100.0); } }
                Project::Housing => w.firms[i].econ.progress += e / SLOTS_PER_HOUR as f32,
                Project::None => {}
            }
        }
    }
}

// ------------------------------------------------------------------ payroll

/// Is today this person's day of rest from a public body: the rest day for
/// clerks, crews and scholars; for the watch, the day their unit's roster gives them.
fn resting(w: &World, fid: FirmId, p: PersonId) -> bool {
    let f = &w.firms[fid.ix()];
    let person = w.person(p);
    if !person.present || person.jailed_until.is_some() { return false; }
    if f.kind == FirmKind::Watch { crate::enforce::rest_day(w, p) } else { w.is_rest_day() }
}

/// Pay `p` the `due` coins they have earned at `fid`. Returns what was paid.
///
/// A private firm pays from its till (which may run a small tab); a state
/// firm from its till and then its jurisdiction's treasury; a public body
/// from the treasury alone. The household is credited by `law::pay_income`.
pub(crate) fn pay_wage(w: &mut World, fid: FirmId, p: PersonId, due: f32) -> f32 {
    if nothing(due) { return 0.0; }
    let (org, owner, jur, cash) = { let f = &w.firms[fid.ix()]; (f.kind.is_org(), f.owner, f.jur, f.cash) };
    let amt;
    if org || matches!(owner, Owner::State(_)) {
        let from_till = if org { 0.0 } else { due.min(cash.max(0.0)) };
        let from_treasury = if due - from_till > 1e-4 { money::from_treasury(w, jur, due - from_till) } else { 0.0 };
        amt = from_till + from_treasury;
        let f = &mut w.firms[fid.ix()];
        f.cash -= from_till;
        f.today.wages += amt;
        // A wage the treasury promised and did not pay is a shortfall of the jurisdiction's.
        if due - amt > 0.01 { if let Some(j) = w.polity.jurisdictions.get_mut(jur.ix()) { j.shortfall_today += due - amt; } }
    } else {
        amt = due.min((cash + 10.0).max(0.0));
        w.firms[fid.ix()].cash -= amt;
        // A wage subsidy is drawn by the employer on what was actually paid.
        let sub = law::subsidy(w, p, Priced::Wage, amt).clamp(0.0, amt);
        let f = &mut w.firms[fid.ix()];
        f.cash += sub;
        f.today.wages += amt - sub;
    }
    money::pay(w, p, amt, IncomeKind::Wage);
    amt
}

/// End of day: wages for the slots worked. A firm that cannot pay loses its
/// people after two days; so does a treasury that cannot.
pub(crate) fn payroll(w: &mut World) {
    for i in 0..w.firms.len() {
        let fid = FirmId(i as u32);
        let ws = w.firms[i].workers.clone();
        if ws.is_empty() { continue; }
        let (coop, name, watch, org) = {
            let f = &w.firms[i];
            (matches!(f.owner, Owner::Coop(_)), f.name.clone(), f.kind == FirmKind::Watch, f.kind.is_org())
        };
        // A co-operative shares out what is in the till beyond a float for tomorrow's inputs.
        let (mut pool, mut total) = (0.0, 0u32);
        if coop {
            let f = &w.firms[i];
            pool = (f.cash - 12.0 - f.yesterday.input_cost * 2.0).max(0.0);
            total = ws.iter().map(|p| w.person(*p).work.slots_today).sum();
        }
        for p in ws {
            let slots = std::mem::take(&mut w.persons[p.ix()].work.slots_today);
            // Those in the town's service are kept by the day, their day of rest included
            // (a watch of three at ten coins a day costs the treasury thirty, every day).
            if slots == 0 && org && resting(w, fid, p) {
                if let Some(wage) = w.persons[p.ix()].job.as_ref().filter(|j| j.firm == fid && !j.owner).map(|j| j.wage) {
                    if pay_wage(w, fid, p, wage) >= wage * 0.85 { w.persons[p.ix()].work.unpaid_days = 0; }
                }
                continue;
            }
            if slots == 0 { continue; }
            let person = &mut w.persons[p.ix()];
            person.skill = (person.skill + 0.0025).min(1.0);
            let Some((wage, boss)) = person.job.as_ref().filter(|j| j.firm == fid).map(|j| (j.wage, j.owner)) else { continue };
            if coop {
                let share = if total > 0 { pool * slots as f32 / total as f32 } else { 0.0 };
                let f = &mut w.firms[i];
                f.cash -= share;
                f.today.wages += share;
                if let Some(j) = w.persons[p.ix()].job.as_mut() { j.wage = j.wage * 0.7 + share * 0.3; }
                money::pay(w, p, share, IncomeKind::Wage);
                continue;
            }
            if boss { continue; }
            let due = wage * (slots as f32 / FULL_PAY_SLOTS).min(1.0);
            let amt = pay_wage(w, fid, p, due);
            if amt < due * 0.85 {
                w.persons[p.ix()].work.unpaid_days += 1;
                if w.persons[p.ix()].work.unpaid_days >= 2 {
                    leave_job(w, p, &format!("{name} has not paid me in full for days. I quit."));
                    if watch { let who = w.person(p).full_name(); w.chronicle_about("politics", format!("{who} left the {name} over unpaid wages."), vec![p], None); }
                } else {
                    w.note(p, "money", format!("{name} could only pay {amt:.1} of the {due:.1} coins I earned today."));
                }
            } else {
                w.persons[p.ix()].work.unpaid_days = 0;
            }
        }
    }
    for p in &mut w.persons { p.work.slots_today = 0; }
}
