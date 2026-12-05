//! Town-wide aggregates: what the town looks like in numbers, once a day.
//!
//! These are measurements. Several are read by people making decisions (the
//! median wage as a yardstick for a day's coin, the cost of living for how
//! much to keep by), but nothing may be *set* from them: no price is moved
//! toward `Stats::price`, and nothing at all reads `Stats::concentration`.
//!
//! When each part is current:
//!  * `refresh` (each morning, first thing; also callable at any time): wealth and ranks, medians, head-counts,
//!    work, housing, money. Walks households, people and firms once.
//!  * `markets` (inside `end_of_day`, after `economy` has closed the day's books): per-good price, units sold
//!    and concentration, from each firm's `sold_yesterday` and posted prices.
//!  * `count_day` (each night, before `life`): the day's offences, punishments, bribes and thefts from `enforce`.
//!  * `end_of_day` (last thing each night): incomes folded into their running averages and cleared, the public
//!    books summed and cleared, the day's births and deaths, and the whole appended to `World::history`.
use crate::types::*;

fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() { return 0.0; }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let m = v.len() / 2;
    if v.len() % 2 == 1 { v[m] } else { (v[m - 1] + v[m]) / 2.0 }
}

/// Inequality among some amounts, 0 (all alike) to 1 (one has everything).
pub fn gini(v: &mut [f32]) -> f32 {
    for x in v.iter_mut() { *x = x.max(0.0); }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len() as f32;
    let total: f32 = v.iter().sum();
    if v.is_empty() || total <= 0.0 { return 0.0; }
    let mut acc = 0.0;
    for (i, x) in v.iter().enumerate() { acc += (2.0 * (i as f32 + 1.0) - n - 1.0) * x; }
    acc / (n * total)
}

/// How concentrated some sellers' sales are: the sum of squared shares (1 = one seller; 1/n for n equal sellers; 0 if nothing sold).
pub fn concentration(sales: &[f32]) -> f32 {
    let total: f32 = sales.iter().map(|x| x.max(0.0)).sum();
    if total <= 0.0 { return 0.0; }
    sales.iter().map(|x| (x.max(0.0) / total).powi(2)).sum()
}

/// What a household is worth: its purse and deposits, the land and buildings it owns, its shares of firms'
/// tills, less what it owes. (Stocks in the larder are not counted.) Walks only what the household holds.
pub fn wealth_of(w: &World, h: &Household) -> f32 {
    let me = Owner::Household(h.id);
    let land: f32 = h.holdings.parcels.iter().filter_map(|p| w.parcels.get(p.ix())).map(|p| p.land_value).sum();
    let walls: f32 = h.holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing).map(|b| b.value).sum();
    let shares: f32 = h.firms.iter().filter_map(|f| w.firms.get(f.ix())).filter(|f| f.open).map(|f| f.share_of(me) * f.cash.max(0.0)).sum();
    let (mut owed, mut lent) = (0.0, 0.0);
    for l in h.loans.iter().filter_map(|l| w.loans.get(l.ix())).filter(|l| !l.closed) { if l.borrower == me { owed += l.principal; } else if l.lender == me { lent += l.principal; } }
    h.money + h.deposited() + land + walls + shares + lent - owed
}

/// Recompute the parts of `w.stats` other modules read during the day (wealth and ranks, medians, head-counts,
/// work, housing, money) without recording history. Walks households, people and firms once each.
pub fn refresh(w: &mut World) {
    let day = w.day();
    let (goods, skills) = (w.codex.goods.len(), w.codex.skills.len());
    // The per-good and per-skill columns are always as long as the codex's lists.
    if w.stats.price.len() != goods { w.stats.price = w.codex.goods.iter().map(|g| g.base_price).collect(); }
    w.stats.sold.resize(goods, 0.0);
    w.stats.concentration.resize(goods, 0.0);

    // Household wealth and ranks.
    let mut live: Vec<(usize, f32)> = Vec::new();
    for h in 0..w.households.len() {
        let wealth = wealth_of(w, &w.households[h]);
        w.households[h].wealth = wealth;
        if w.households[h].members.iter().any(|m| w.persons[m.ix()].present) { live.push((h, wealth)); }
    }
    live.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let n = live.len().max(1) as f32;
    let mut housing = HousingCount::default();
    for (rank, (h, _)) in live.iter().enumerate() {
        w.households[*h].wealth_rank = rank as u32 + 1;
        w.households[*h].wealth_pct = if live.len() > 1 { 100.0 * (1.0 - rank as f32 / (n - 1.0)) } else { 50.0 };
        match w.households[*h].housing {
            Housing::Unit { unit } => if matches!(w.units.get(unit.ix()).map(|u| u.tenure), Some(Tenure::Lease { .. })) { housing.leased += 1 } else { housing.owned += 1 },
            Housing::Guest { .. } => housing.guest += 1,
            Housing::Nightly { .. } => housing.nightly += 1,
            Housing::Rough => housing.rough += 1,
        }
    }

    // People: who there is, how they fare, what work binds them.
    let mut wages = Vec::new();
    let mut by_skill: Vec<Vec<f32>> = vec![Vec::new(); skills];
    let mut incomes = Vec::new();
    let (mut pop, mut adults, mut working_age, mut engaged, mut engagements) = (0u32, 0u32, 0u32, 0u32, 0u32);
    let (mut well, mut trust, mut hours) = (0.0f32, 0.0f32, 0.0f32);
    let mut pref_sum = [0.0f32; N_PREFS];
    let mut want_sum = [0.0f32; N_WANT];
    for p in w.persons.iter().filter(|p| p.present) {
        pop += 1;
        for want in ALL_WANTS { want_sum[want as usize] += crate::life::want_now(w, p.id, want); }
        let age = p.age_on(day);
        if age < ADULT_AGE { continue; }
        adults += 1;
        well += p.wellbeing.total;
        trust += p.trust;
        for k in 0..N_PREFS { pref_sum[k] += p.prefs.0[k]; }
        incomes.push(p.income.avg);
        engagements += p.jobs.len() as u32;
        for e in p.jobs.iter().filter(|e| !e.owner) {
            wages.push(e.wage);
            if let Some(v) = by_skill.get_mut(e.skill.ix()) { v.push(e.wage); }
        }
        if age < ELDER_AGE || !p.jobs.is_empty() {
            working_age += 1;
            hours += p.hours_per_week();
            if !p.jobs.is_empty() { engaged += 1; }
        }
    }
    let mut wealth: Vec<f32> = live.iter().map(|(_, v)| *v).collect();
    let mut rents: Vec<f32> = w.units.iter().filter(|u| u.kind == UnitKind::Dwelling).filter_map(|u| match u.tenure { Tenure::Lease { rent, .. } => Some(rent), _ => None }).collect();
    let vacant = w.units.iter().filter(|u| u.kind == UnitKind::Dwelling && u.tenure == Tenure::Vacant && w.buildings[u.building.ix()].standing).count() as u32;
    let enforcers = crate::enforce::enforcers_of(w, w.polity.town).len() as u32;
    let (deposits, lent) = (w.firms.iter().filter_map(|f| f.bank.as_ref()).map(|b| b.owed()).sum::<f32>(), w.loans.iter().filter(|l| !l.closed).map(|l| l.principal).sum::<f32>());
    let (a, people) = (adults.max(1) as f32, pop.max(1) as f32);
    let (coin, open_firms, techs) = (w.coin() as f32, w.firms.iter().filter(|f| f.open).count() as u32, w.codex.known.iter().filter(|k| **k).count() as u32);
    let treasury = w.polity.jurisdictions.get(w.polity.town.ix()).map(|j| j.treasury);

    let s = &mut w.stats;
    s.day = day;
    s.population = pop;
    s.adults = adults;
    s.households = live.len() as u32;
    s.housing = housing;
    s.vacant_dwellings = vacant;
    s.enforcers = enforcers;
    s.mean_wellbeing = well / a;
    s.trust = trust / a;
    for k in 0..N_PREFS { s.pref_mean[k] = pref_sum[k] / a; }
    for k in 0..N_WANT { s.want_mean[k] = want_sum[k] / people; }
    if !wages.is_empty() { s.median_wage = median(&mut wages); }
    s.wage = by_skill.iter_mut().map(|v| median(v)).collect();
    if !incomes.is_empty() { s.median_income = median(&mut incomes); }
    s.gini = gini(&mut wealth.clone());
    if !wealth.is_empty() { s.median_wealth = median(&mut wealth); }
    if !rents.is_empty() { s.median_rent = median(&mut rents); }
    s.engaged = engaged;
    s.idle = working_age - engaged;
    s.engagements = engagements;
    s.unemployment = if working_age > 0 { (working_age - engaged) as f32 / working_age as f32 } else { 0.0 };
    s.hours_week = if working_age > 0 { hours / working_age as f32 } else { 0.0 };
    // What living costs is reckoned from this refresh's rents (and today's prices), not the last one's: a town just founded
    // has had no refresh before, and would reckon its living without any rent.
    w.stats.cost_of_living = crate::life::cost_of_living(w);
    let s = &mut w.stats;
    s.firms = open_firms;
    s.deposits = deposits;
    s.lent = lent;
    s.techs_known = techs;
    if let Some(t) = treasury { s.treasury = t; }
    s.money_supply = coin;
}

/// The day's markets, per good: what a unit sold for (sellers' posted prices weighted by what each sold
/// yesterday; unweighted over those posting a price if none sold; unchanged if nobody posts one), units sold, and
/// how concentrated the sales were. Walks firms and the goods each sells, once.
pub fn markets(w: &mut World) {
    let n = w.codex.goods.len();
    let mut sold: Vec<Vec<f32>> = vec![Vec::new(); n];
    let (mut value, mut posted, mut posters) = (vec![0.0f32; n], vec![0.0f32; n], vec![0u32; n]);
    for f in w.firms.iter().filter(|f| f.open) {
        for (g, q) in &f.sold_yesterday {
            if g.ix() >= n || *q <= 0.0 { continue; }
            sold[g.ix()].push(*q);
            value[g.ix()] += q * f.price_of(*g).unwrap_or(0.0);
        }
        for (g, p) in &f.price { if g.ix() < n && *p > 0.0 { posted[g.ix()] += p; posters[g.ix()] += 1; } }
    }
    let s = &mut w.stats;
    s.sold.resize(n, 0.0);
    s.concentration.resize(n, 0.0);
    if s.price.len() != n { s.price = w.codex.goods.iter().map(|g| g.base_price).collect(); }
    for g in 0..n {
        let total: f32 = sold[g].iter().sum();
        s.sold[g] = total;
        s.concentration[g] = concentration(&sold[g]);
        if total > 0.0 && value[g] > 0.0 { s.price[g] = value[g] / total; } else if posters[g] > 0 { s.price[g] = posted[g] / posters[g] as f32; }
    }
}

/// The day's tallies of enforcement, taken from `enforce`'s own count before `life` weighs the day:
/// `Stats::offences`, `punished`, `bribes` and `thefts` then stand until tomorrow night's count.
pub fn count_day(w: &mut World) {
    let t = w.enforce.today;
    let s = &mut w.stats;
    s.offences = t.offences;
    s.punished = t.punished;
    s.bribes = t.bribes;
    s.thefts = t.thefts;
}

/// Each person's income for the day is folded into their running averages (about a week) and the day's sums are
/// cleared. Called last thing at night, after `life` has read `Income::{wage, profit, rent, interest, transfer, tax}`.
fn fold_incomes(w: &mut World) {
    const K: f32 = 1.0 / DAYS_PER_WEEK as f32;
    for p in w.persons.iter_mut() {
        if !p.present { continue; }
        let i = &mut p.income;
        let unearned = i.profit + i.rent + i.interest + i.transfer + i.other;
        i.avg += K * (i.wage + unearned - i.avg);
        i.unearned_avg += K * (unearned - i.unearned_avg);
        *i = Income { avg: i.avg, unearned_avg: i.unearned_avg, ..Income::default() };
    }
}

/// Recompute `w.stats` and append to `w.history` (not in forks). Per-day counters that other modules add to are
/// recorded and then reset; the enforcement tallies stand until `count_day` replaces them.
pub fn end_of_day(w: &mut World) {
    fold_incomes(w);
    markets(w);
    refresh(w);
    w.stats.revenue = w.polity.jurisdictions.iter().map(|j| j.revenue_today).sum();
    w.stats.spending = w.polity.jurisdictions.iter().map(|j| j.spending_today).sum();
    w.stats.shortfall = w.polity.jurisdictions.iter().map(|j| j.shortfall_today).sum();
    w.stats.births = w.demo.births_today;
    w.stats.deaths = w.demo.deaths_today;
    w.stats.arrivals = w.demo.arrivals_today;
    w.stats.departures = w.demo.departures_today;
    w.stats.protesters = w.persons.iter().filter(|p| p.present && p.civic.out_today).count() as u32;
    if !w.is_fork() {
        let snap = w.stats.clone();
        w.history.push(snap);
        if w.history.len() > 1500 { w.history.remove(0); }
    }
    let s = &mut w.stats;
    s.births = 0; s.deaths = 0; s.arrivals = 0; s.departures = 0;
    for j in w.polity.jurisdictions.iter_mut() {
        j.books.push([j.revenue_today, j.spending_today, j.shortfall_today]);
        if j.books.len() > DAYS_PER_WEEK as usize { j.books.remove(0); }
        j.revenue_today = 0.0; j.spending_today = 0.0; j.shortfall_today = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn measures_measure() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&mut [4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(median(&mut []), 0.0);
        assert_eq!(gini(&mut [5.0, 5.0, 5.0]), 0.0);
        assert!(gini(&mut [0.0, 0.0, 0.0, 9.0]) > 0.7);
        assert_eq!(concentration(&[10.0]), 1.0);
        assert!((concentration(&[5.0, 5.0, 5.0, 5.0]) - 0.25).abs() < 1e-6);
        assert_eq!(concentration(&[]), 0.0);
    }

    #[test]
    fn the_tiny_town_is_counted() {
        let (mut w, t) = tiny_world();
        refresh(&mut w);
        let s = w.stats.clone();
        assert_eq!(s.population as usize, w.present().len());
        assert_eq!(s.adults as usize, w.present_adults().len());
        assert_eq!(s.households, 5);
        assert_eq!(s.housing.owned + s.housing.leased + s.housing.guest + s.housing.nightly + s.housing.rough, 5);
        assert!(s.housing.leased >= 1 && s.housing.guest >= 1 && s.housing.owned >= 2);
        assert!(s.engaged >= 4 && s.idle >= 1 && s.engagements > s.engaged, "someone holds two engagements, someone none");
        assert!(s.unemployment > 0.0 && s.unemployment < 1.0);
        assert_eq!((s.price.len(), s.wage.len(), s.concentration.len()), (w.codex.goods.len(), w.codex.skills.len(), w.codex.goods.len()));
        assert!(s.median_wage > 0.0 && s.median_rent > 0.0 && s.cost_of_living > 0.0);
        assert!((s.money_supply as f64 - w.coin()).abs() < 1e-2);
        // The household that owns the works and two buildings is the richest.
        assert_eq!(w.hh_of(t.owner).wealth_rank, 1);
        assert!(w.hh_of(t.owner).wealth > w.hh_of(t.owner).money);
        assert_eq!(s.firms, 4);
    }

    #[test]
    fn markets_are_measured_from_what_firms_sold() {
        let (mut w, t) = tiny_world();
        let g = a_consumable(&w);
        w.firms[t.works.ix()].set_price(g, 2.0);
        w.firms[t.works.ix()].sold_yesterday = vec![(g, 30.0)];
        w.firms[t.venue.ix()].set_price(g, 4.0);
        w.firms[t.venue.ix()].sold_yesterday = vec![(g, 10.0)];
        markets(&mut w);
        assert_eq!(w.stats.sold[g.ix()], 40.0);
        assert!((w.stats.price[g.ix()] - 2.5).abs() < 1e-5);
        assert!((w.stats.concentration[g.ix()] - (0.75f32 * 0.75 + 0.25 * 0.25)).abs() < 1e-5);
        assert!((crate::economy::share_of_market(&w, t.works, g) - 0.75).abs() < 1e-5);
        // A good nobody sold keeps its last price; one only posted takes the mean posting.
        let other = w.codex.goods.iter().find(|x| x.id != g).unwrap().id;
        let before = w.stats.price[other.ix()];
        w.firms[t.works.ix()].price.retain(|(k, _)| *k != other);
        w.firms[t.venue.ix()].price.retain(|(k, _)| *k != other);
        w.firms[t.bank.ix()].price.retain(|(k, _)| *k != other);
        markets(&mut w);
        assert_eq!(w.stats.price[other.ix()], before);
        assert_eq!(w.stats.concentration[other.ix()], 0.0);
    }
}
