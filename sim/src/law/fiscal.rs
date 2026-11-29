//! Money flowing between people and treasuries: income and its withholding,
//! evasion and audits, the weekly levies, sales taxes and tariffs, price
//! limits, subsidies, transfers and the mint.
//!
//! A levy is paid to, and a grant drawn from, the treasury of the statute's
//! own jurisdiction. A person answers to a ward's levies and grants if they
//! live there; a sale is taxed where the seller stands; property is taxed
//! where it stands.
use super::ctx::*;
use super::index::{ensure, idx};
use super::*;
use crate::decide;
use crate::enforce::{self, Offence, Trail};
use crate::expr::{Scope, Value};
use crate::scope::{PersonScope, TownScope};

// -------------------------------------------------------------- treasuries

/// Start a new day's books on first use: yesterday's revenue, spending and
/// shortfall figures have been read by then.
pub(crate) fn open_books(w: &mut World) {
    let day = w.day();
    if w.law.books_day == day { return; }
    w.law.books_day = day;
    for j in w.polity.jurisdictions.iter_mut() {
        j.revenue_today = 0.0;
        j.spending_today = 0.0;
        j.shortfall_today = 0.0;
    }
    for p in w.persons.iter_mut() { p.fiscal.short_today = 0.0; }
}

/// Spend from a treasury (never below zero). Returns what was actually paid.
pub fn treasury_pay(w: &mut World, jur: JurId, amount: f32, statute: Option<StatuteId>) -> f32 {
    if !positive(amount) || jur.ix() >= w.polity.jurisdictions.len() { return 0.0; }
    open_books(w);
    let j = &mut w.polity.jurisdictions[jur.ix()];
    let paid = amount.min(j.treasury.max(0.0));
    if paid <= 0.0 { return 0.0; }
    j.treasury -= paid;
    j.spending_today += paid;
    if let Some(s) = statute.and_then(|sid| w.statute_mut(sid)) { s.stats.paid_out += paid; }
    paid
}

/// Pay into a treasury.
pub fn treasury_collect(w: &mut World, jur: JurId, amount: f32, statute: Option<StatuteId>) {
    if !positive(amount) || jur.ix() >= w.polity.jurisdictions.len() { return; }
    open_books(w);
    let j = &mut w.polity.jurisdictions[jur.ix()];
    j.treasury += amount;
    j.revenue_today += amount;
    if let Some(s) = statute.and_then(|sid| w.statute_mut(sid)) { s.stats.revenue += amount; }
}

/// Hand back coins a treasury paid out and that were not, after all, spent.
pub(crate) fn treasury_refund(w: &mut World, jur: JurId, amount: f32, statute: Option<StatuteId>) {
    if !positive(amount) || jur.ix() >= w.polity.jurisdictions.len() { return; }
    let j = &mut w.polity.jurisdictions[jur.ix()];
    j.treasury += amount;
    j.spending_today = (j.spending_today - amount).max(0.0);
    if let Some(s) = statute.and_then(|sid| w.statute_mut(sid)) { s.stats.paid_out = (s.stats.paid_out - amount).max(0.0); }
}

/// Record that a jurisdiction owed `amount` today and could not pay it
/// (benefits, wages, compensation). `life` reads `Jurisdiction::shortfall_today`.
pub fn treasury_shortfall(w: &mut World, jur: JurId, amount: f32) {
    if !positive(amount) || jur.ix() >= w.polity.jurisdictions.len() { return; }
    open_books(w);
    w.polity.jurisdictions[jur.ix()].shortfall_today += amount;
}

// ------------------------------------------------------- what a law has cost

/// Note that a statute cost (negative) or paid (positive) a person some coins.
pub(crate) fn record_impact(w: &mut World, p: PersonId, sid: StatuteId, coins: f32) {
    if coins == 0.0 || p.ix() >= w.persons.len() { return; }
    let list = &mut w.persons[p.ix()].fiscal.impact;
    match list.iter_mut().find(|i| i.statute == sid) {
        Some(i) => i.today += coins,
        None => list.push(Impact { statute: sid, today: coins, avg: 0.0 }),
    }
}

/// Fold yesterday's impacts into the weekly average.
pub(crate) fn fold_impacts(w: &mut World) {
    for p in w.persons.iter_mut() {
        if p.fiscal.impact.is_empty() { continue; }
        for i in p.fiscal.impact.iter_mut() {
            i.avg = i.avg * (6.0 / 7.0) + i.today / 7.0;
            i.today = 0.0;
        }
        p.fiscal.impact.retain(|i| i.avg.abs() > 0.005);
    }
}

/// What a statute has actually cost (negative) or paid (positive) this person
/// lately, in coins a day: taxes withheld and paid, benefits and subsidies
/// received, fees, and the value of things they held back from doing.
pub fn lived_impact(w: &World, p: PersonId, sid: StatuteId) -> f32 {
    w.persons.get(p.ix()).and_then(|x| x.fiscal.impact.iter().find(|i| i.statute == sid)).map(|i| i.avg * (6.0 / 7.0) + i.today / 7.0).unwrap_or(0.0)
}

// ------------------------------------------------------------------ levies

fn bases_for(kind: IncomeKind) -> &'static [LevyBase] {
    match kind {
        IncomeKind::Wage => &[LevyBase::Income, LevyBase::Wage],
        IncomeKind::Profit => &[LevyBase::Income, LevyBase::Profit],
        IncomeKind::Rent => &[LevyBase::Income, LevyBase::RentIncome],
        IncomeKind::Transfer | IncomeKind::Other => &[],
    }
}

/// The rate a levy asks of this person (a fraction of its base, or coins for
/// a head tax), or None if it does not apply to them.
pub(crate) fn levy_rate(w: &World, l: &Levy, p: PersonId, extra: &[(&str, f32)]) -> Option<f32> {
    if !person_truth_with(w, &l.who, p, extra) { return None; }
    let r = person_num(w, &l.rate, p, extra, 0.0);
    Some(if l.base == LevyBase::Head { r.max(0.0) } else { r.clamp(0.0, 1.0) })
}

fn tally_today(w: &mut World, r: &Ref, broken: bool) {
    if let Some(s) = w.statute_mut(r.statute) {
        if broken { s.stats.today_offences += 1 } else { s.stats.today_refrained += 1 }
    }
}

fn add_owed(w: &mut World, p: PersonId, r: &Ref, t: f32) {
    let owed = &mut w.persons[p.ix()].fiscal.owed;
    match owed.iter_mut().find(|(s, c, _)| *s == r.statute && *c == r.clause) {
        Some(e) => e.2 += t,
        None => owed.push((r.statute, r.clause, t)),
    }
}

/// Pay a person. Withholds income taxes (unless they are hiding this income),
/// credits their household, records it. Returns the net amount received.
pub fn pay_income(w: &mut World, p: PersonId, amount: f32, kind: IncomeKind) -> f32 {
    if !positive(amount) || p.ix() >= w.persons.len() { return 0.0; }
    ensure(w);
    {
        let inc = &mut w.persons[p.ix()].income;
        match kind {
            IncomeKind::Wage => inc.wage += amount,
            IncomeKind::Profit => inc.profit += amount,
            IncomeKind::Rent => inc.rent += amount,
            IncomeKind::Transfer => inc.transfer += amount,
            IncomeKind::Other => inc.other += amount,
        }
    }
    let mut tax = 0.0;
    let bases = bases_for(kind);
    if bases.iter().any(|b| !w.law.index.levies(*b).is_empty()) {
        // (levy, coins due, hidden?)
        let mut dues: Vec<(Ref, f32, bool)> = Vec::new();
        {
            let w0: &World = w;
            let extra = [("amount", amount)];
            let evading = &w0.person(p).fiscal.evading;
            for b in bases {
                for r in w0.law.index.levies(*b) {
                    if !subject_to(w0, p, r.jur) { continue; }
                    let Some(l) = r.levy(w0) else { continue };
                    let Some(rate) = levy_rate(w0, l, p, &extra) else { continue };
                    if rate <= 0.0 { continue; }
                    dues.push((*r, amount * rate, evading.contains(&(r.statute, r.clause))));
                }
            }
        }
        for (r, t, hidden) in dues {
            if hidden {
                add_owed(w, p, &r, t);
                tally_today(w, &r, true);
            } else {
                let t = t.min(amount - tax);
                if t > 0.0 {
                    treasury_collect(w, r.jur, t, Some(r.statute));
                    record_impact(w, p, r.statute, -t);
                    tax += t;
                }
                tally_today(w, &r, false);
            }
        }
    }
    w.persons[p.ix()].income.tax += tax;
    w.hh_of_mut(p).money += amount - tax;
    amount - tax
}

/// The marginal tax rate this person expects on another coin of wages.
pub fn expected_wage_tax(w: &World, p: PersonId, wage: f32) -> f32 {
    if p.ix() >= w.persons.len() { return 0.0; }
    let ix = idx(w);
    let person = w.person(p);
    let extra = [("amount", wage), ("wage", wage), ("income", person.income.avg.max(wage))];
    let mut rate = 0.0;
    for b in [LevyBase::Income, LevyBase::Wage] {
        for r in ix.levies(b) {
            if !subject_to(w, p, r.jur) || person.fiscal.evading.contains(&(r.statute, r.clause)) { continue; }
            if let Some(x) = r.levy(w).and_then(|l| levy_rate(w, l, p, &extra)) { rate += x; }
        }
    }
    rate.min(0.98)
}

// ----------------------------------------------------- sales and the border

/// The good a firm's sales are taxed as.
pub(crate) fn firm_good(f: &Firm) -> Option<Good> { f.kind.output().or(if f.kind == FirmKind::Tavern { Some(Good::Ale) } else { None }) }

/// The rate a sales levy asks of this firm on a sale of `good` worth `amount`.
pub(crate) fn sale_rate(w: &World, l: &Levy, f: &Firm, good: Good, amount: f32) -> Option<f32> {
    if l.good.map(|g| g != good).unwrap_or(false) { return None; }
    let vars = [("amount", Value::from(amount)), ("good", Value::from(good.name())), ("firm_type", Value::from(f.kind.name())), ("firm_owner", Value::from(f.owner.kind_name()))];
    let town = TownScope { w, subject: None };
    let person;
    let base: &dyn Scope = match f.manager.filter(|m| m.ix() < w.persons.len()) {
        Some(m) => { person = PersonScope::new(w, m); &person }
        None => &town,
    };
    let sc = Overlay { base, vars: &vars };
    if !truth(&l.who, &sc) { return None; }
    Some(number(&l.rate, &sc, 0.0).clamp(0.0, 1.0))
}

fn sale_dues(w: &World, ix: &Index, firm: FirmId, good: Good, value: f32) -> Vec<(Ref, f32)> {
    let f = &w.firms[firm.ix()];
    let mut out = Vec::new();
    for r in ix.levies(LevyBase::Sale) {
        if !binds_at(w, r.jur, f.place) { continue; }
        let Some(l) = r.levy(w) else { continue };
        if let Some(rate) = sale_rate(w, l, f, good, value) {
            if rate > 0.0 { out.push((*r, value * rate)); }
        }
    }
    out
}

fn keeps_two_books(w: &World, firm: FirmId) -> bool {
    let f = &w.firms[firm.ix()];
    f.manager.is_some() && !matches!(f.owner, Owner::State(_)) && w.law.off_books.contains(&firm)
}

/// Collect sales tax on a sale by `firm`; returns the tax taken (0 if the
/// seller hides it, in which case what they owe mounts up until the audit).
/// The treasury is credited here; the caller takes the tax out of the seller's receipts.
pub fn sale_tax(w: &mut World, firm: FirmId, good: Good, value: f32) -> f32 {
    if !positive(value) || firm.ix() >= w.firms.len() { return 0.0; }
    ensure(w);
    if w.law.index.levies(LevyBase::Sale).is_empty() { return 0.0; }
    let dues = {
        let w0: &World = w;
        sale_dues(w0, &w0.law.index, firm, good, value)
    };
    if dues.is_empty() { return 0.0; }
    let hidden = keeps_two_books(w, firm);
    let mgr = w.firms[firm.ix()].manager.filter(|m| m.ix() < w.persons.len());
    let owner_manager = mgr.filter(|m| w.person(*m).job.as_ref().map(|j| j.owner).unwrap_or(false));
    let mut tax = 0.0;
    for (r, t) in dues {
        match (hidden, mgr) {
            (true, Some(m)) => {
                add_owed(w, m, &r, t);
                tally_today(w, &r, true);
            }
            _ => {
                let t = t.min(value - tax);
                if t > 0.0 {
                    treasury_collect(w, r.jur, t, Some(r.statute));
                    if let Some(m) = owner_manager { record_impact(w, m, r.statute, -t); }
                    tax += t;
                }
                tally_today(w, &r, false);
            }
        }
    }
    tax
}

/// The share of a sale of `good` this firm expects to lose to sales tax (0 if it keeps its sales off the books).
pub fn sale_tax_rate(w: &World, firm: FirmId, good: Good) -> f32 {
    if firm.ix() >= w.firms.len() { return 0.0; }
    let ix = idx(w);
    if ix.levies(LevyBase::Sale).is_empty() || keeps_two_books(w, firm) { return 0.0; }
    let f = &w.firms[firm.ix()];
    let mut rate = 0.0;
    for r in ix.levies(LevyBase::Sale) {
        if !binds_at(w, r.jur, f.place) { continue; }
        if let Some(x) = r.levy(w).and_then(|l| sale_rate(w, l, f, good, 1.0)) { rate += x; }
    }
    rate.min(0.95)
}

/// Tariffs are charged where the travelling trader deals: at the market.
fn tariff_levies(w: &World, ix: &Index, import: bool, good: Good, value: f32) -> Vec<(Ref, f32)> {
    let base = if import { LevyBase::Import } else { LevyBase::Export };
    let market = w.map.market;
    let vars = [("amount", Value::from(value)), ("good", Value::from(good.name()))];
    let town = TownScope { w, subject: None };
    let sc = Overlay { base: &town, vars: &vars };
    let mut out = Vec::new();
    for r in ix.levies(base) {
        let here = if market.ix() < w.places.len() { binds_at(w, r.jur, market) } else { r.jur == w.polity.town };
        if !here { continue; }
        let Some(l) = r.levy(w) else { continue };
        if l.good.map(|g| g != good).unwrap_or(false) || !truth(&l.who, &sc) { continue; }
        let rate = number(&l.rate, &sc, 0.0).max(0.0);
        if rate > 0.0 { out.push((*r, rate)); }
    }
    out
}

/// Import (true) or export duty rate on a good, as a fraction.
pub fn tariff_rate(w: &World, import: bool, good: Good) -> f32 {
    let ix = idx(w);
    let total: f32 = tariff_levies(w, &ix, import, good, 1.0).iter().map(|(_, r)| *r).sum();
    total.min(if import { 5.0 } else { 1.0 })
}

/// Collect the duty on goods worth `value` crossing the border; returns the
/// coins taken. The caller takes them out of what the trader pays or is paid.
pub fn collect_tariff(w: &mut World, import: bool, good: Good, value: f32) -> f32 {
    if !positive(value) { return 0.0; }
    ensure(w);
    let dues = {
        let w0: &World = w;
        tariff_levies(w0, &w0.law.index, import, good, value)
    };
    let cap = if import { value * 5.0 } else { value };
    let mut tax = 0.0;
    for (r, rate) in dues {
        let t = (value * rate).min(cap - tax);
        if t > 0.0 {
            treasury_collect(w, r.jur, t, Some(r.statute));
            tax += t;
        }
    }
    tax
}

/// Death duties on an estate; returns the coins taken (the caller deducts them from what the heirs receive).
pub fn inheritance_tax(w: &mut World, deceased: PersonId, estate: f32) -> f32 {
    if !positive(estate) || deceased.ix() >= w.persons.len() { return 0.0; }
    ensure(w);
    let dues: Vec<(Ref, f32)> = {
        let w0: &World = w;
        let extra = [("amount", estate)];
        w0.law.index.levies(LevyBase::Inheritance).iter().filter(|r| subject_to(w0, deceased, r.jur))
            .filter_map(|r| r.levy(w0).and_then(|l| levy_rate(w0, l, deceased, &extra)).map(|rate| (*r, estate * rate))).collect()
    };
    let mut tax = 0.0;
    for (r, t) in dues {
        let t = t.min(estate - tax);
        if t > 0.0 {
            treasury_collect(w, r.jur, t, Some(r.statute));
            tax += t;
        }
    }
    tax
}

// ------------------------------------------------ price limits & subsidies

/// Where a price for `target` is ordinarily struck for this person: goods at
/// the market, care at the clinic, schooling at the school, rent at home,
/// wages at their workplace.
fn usual_place(w: &World, target: Priced, who: PersonId) -> Option<PlaceId> {
    let ok = |p: PlaceId| (p.ix() < w.places.len()).then_some(p);
    match target {
        Priced::Food | Priced::Wood | Priced::Wares | Priced::Ale => ok(w.map.market),
        Priced::Healthcare => w.place_of_kind(PlaceKind::Clinic),
        Priced::Education => w.place_of_kind(PlaceKind::School),
        Priced::Rent => w.home_of(who),
        Priced::Wage => w.person(who).job.as_ref().and_then(|j| w.firms.get(j.firm.ix())).and_then(|f| ok(f.place)).or_else(|| w.home_of(who)),
    }
}

fn bounds_in(w: &World, ix: &Index, target: Priced, who: PersonId, price: f32, place: Option<PlaceId>) -> Option<Bounds> {
    let extra = [("price", price)];
    let mut min: Option<(f32, Ref)> = None;
    let mut max: Option<(f32, Ref)> = None;
    for r in ix.prices(target) {
        let here = match place { Some(pl) => binds_at(w, r.jur, pl), None => subject_to(w, who, r.jur) };
        if !here { continue; }
        let Some(rule) = r.price(w) else { continue };
        if !person_truth_with(w, &rule.who, who, &extra) { continue; }
        if !rule.min.trim().is_empty() {
            let v = person_num(w, &rule.min, who, &extra, f32::NAN);
            if v.is_finite() && min.map(|(m, _)| v > m).unwrap_or(true) { min = Some((v, *r)); }
        }
        if !rule.max.trim().is_empty() {
            let v = person_num(w, &rule.max, who, &extra, f32::NAN);
            if v.is_finite() && max.map(|(m, _)| v < m).unwrap_or(true) { max = Some((v, *r)); }
        }
    }
    let lo = min.map(|(v, _)| v.max(0.0)).unwrap_or(0.0);
    let hi = max.map(|(v, _)| v.max(0.0)).unwrap_or(f32::INFINITY);
    // The rule that binds: the one this price breaks, else the ceiling, else the floor.
    let binding = match (min, max) {
        (Some((_, r)), _) if price < lo => r,
        (_, Some((_, r))) => r,
        (Some((_, r)), None) => r,
        (None, None) => return None,
    };
    Some(Bounds { min: lo, max: hi, statute: binding.statute, clause: binding.clause as usize })
}

/// Legal price limits that apply to `who` paying / being paid `price` for `target`.
/// Goods are judged at the market, care at the clinic, schooling at the
/// school, rent at the person's home and wages at their workplace; use
/// `price_bounds_at` when the deal is struck somewhere else.
pub fn price_bounds(w: &World, target: Priced, who: PersonId, price: f32) -> Option<Bounds> {
    if who.ix() >= w.persons.len() { return None; }
    let ix = idx(w);
    if ix.prices(target).is_empty() { return None; }
    bounds_in(w, &ix, target, who, price, usual_place(w, target, who))
}

/// As `price_bounds`, for a deal struck at `place`.
pub fn price_bounds_at(w: &World, target: Priced, who: PersonId, price: f32, place: PlaceId) -> Option<Bounds> {
    if who.ix() >= w.persons.len() || place.ix() >= w.places.len() { return None; }
    let ix = idx(w);
    if ix.prices(target).is_empty() { return None; }
    bounds_in(w, &ix, target, who, price, Some(place))
}

/// The most generous subsidy on `target` open to this person: (clause, fraction).
pub(crate) fn best_subsidy(w: &World, ix: &Index, who: PersonId, target: Priced) -> Option<(Ref, f32)> {
    let mut best: Option<(Ref, f32)> = None;
    for r in ix.subsidies(target) {
        if !subject_to(w, who, r.jur) { continue; }
        let Some(s) = r.subsidy(w) else { continue };
        if !person_truth(w, &s.who, who) { continue; }
        let fr = person_num(w, &s.fraction, who, &[], 0.0).clamp(0.0, 1.0);
        if fr > best.map(|(_, b)| b).unwrap_or(0.0) { best = Some((*r, fr)); }
    }
    best
}

/// Share of a purchase the treasury would cover for this buyer (0..=1).
pub fn subsidy_rate(w: &World, who: PersonId, target: Priced) -> f32 {
    if who.ix() >= w.persons.len() { return 0.0; }
    let ix = idx(w);
    if ix.subsidies(target).is_empty() { return 0.0; }
    best_subsidy(w, &ix, who, target).map(|(_, fr)| fr).unwrap_or(0.0)
}

/// Draw a subsidy on a purchase worth `gross`; returns the coins the treasury
/// covered (less than its share if the treasury is short). The caller passes
/// them on to the seller, landlord or employer.
pub fn subsidy(w: &mut World, who: PersonId, target: Priced, gross: f32) -> f32 {
    if !positive(gross) || who.ix() >= w.persons.len() { return 0.0; }
    ensure(w);
    if w.law.index.subsidies(target).is_empty() { return 0.0; }
    let best = {
        let w0: &World = w;
        best_subsidy(w0, &w0.law.index, who, target)
    };
    let Some((r, fr)) = best else { return 0.0 };
    let due = gross * fr;
    let paid = treasury_pay(w, r.jur, due, Some(r.statute));
    if paid < due - 0.01 { treasury_shortfall(w, r.jur, due - paid); }
    if paid > 0.0 { record_impact(w, who, r.statute, paid); }
    paid
}

// -------------------------------------------------- the weekly reckoning

/// A day's worth of each kind of taxable income, from a person's record:
/// (wage, profit, rent). Used to judge what hiding it is worth, and by `impact`.
pub(crate) fn income_record(w: &World, p: PersonId) -> (f32, f32, f32) {
    let person = w.person(p);
    let h = person.household;
    let adults = w.adults_of(h).len().max(1) as f32;
    let home = w.household(h).home;
    let rent: f32 = w.places.iter().filter(|pl| pl.owner == Owner::Household(h) && pl.kind == PlaceKind::Home && pl.tenant.is_some() && Some(pl.id) != home).map(|pl| pl.rent).sum::<f32>() / adults;
    match &person.job {
        Some(j) if j.owner => (0.0, (person.income.avg - rent).max(0.0), rent),
        Some(j) => (j.wage.max(0.0), 0.0, rent),
        None => (0.0, 0.0, rent),
    }
}

fn active_ref(w: &World, sid: StatuteId, clause: u32) -> Option<Ref> {
    let pos = w.statutes.iter().position(|s| s.id == sid && s.is_active())?;
    Some(Ref { statute: sid, pos: pos as u32, clause, jur: w.statutes[pos].jur })
}

fn paper_place(w: &World, p: PersonId) -> PlaceId { w.home_of(p).unwrap_or(w.person(p).loc) }

/// Put a hidden tax debt before the enforcement chain (clerks, registers, a
/// court). True if the evader was caught.
fn prosecute(w: &mut World, p: PersonId, r: &Ref, l: &Levy, owed: f32, what: String, exposure: f32) -> bool {
    let fine = owed * l.evasion_fine_multiple.max(0.0);
    let sanction = Sanction { fine: format!("{fine}"), jail_days: l.evasion_jail_days.max(0.0), ..Default::default() };
    let tally = |w: &World| (w.person(p).convictions, w.statute(r.statute).map(|s| s.stats.punished).unwrap_or(0));
    let before = tally(w);
    let off = Offence { offender: p, statute: r.statute, clause: r.clause as usize, place: paper_place(w, p), trail: Trail::Paper, gain: owed, stake: owed, what, sanction, fine, victim: None, exposure };
    let stopped = enforce::report_offence(w, off);
    let after = tally(w);
    stopped || after.0 > before.0 || after.1 > before.1
}

/// A hidden debt comes up for audit: if the evader is caught the back tax is
/// taken (on top of whatever the court imposed); if not it is lost for good.
fn settle_evasion(w: &mut World, p: PersonId, r: &Ref, l: &Levy, owed: f32, what: String, exposure: f32) -> bool {
    let caught = w.person(p).present && prosecute(w, p, r, l, owed, what, exposure);
    if caught {
        let h = w.hh_of_mut(p);
        let back = owed.min(h.money.max(0.0));
        h.money -= back;
        treasury_collect(w, r.jur, back, Some(r.statute));
        w.persons[p.ix()].income.tax += back;
        record_impact(w, p, r.statute, -back);
    } else if let Some(s) = w.statute_mut(r.statute) {
        s.stats.evaded += owed;
    }
    caught
}

/// Audit what was hidden last week.
fn audit(w: &mut World) {
    for pi in 0..w.persons.len() {
        if w.persons[pi].fiscal.owed.is_empty() { continue; }
        let owed = std::mem::take(&mut w.persons[pi].fiscal.owed);
        let p = PersonId(pi as u32);
        for (sid, clause, amount) in owed {
            if amount < 0.05 { continue; }
            let Some(r) = active_ref(w, sid, clause) else { continue };
            let Some(l) = r.levy(w).cloned() else { continue };
            if let Some(s) = w.statute_mut(sid) { s.stats.offences += 1; }
            // Sales kept off the books show only in the seller's own; income is as exposed as its source.
            let exposure = if l.base == LevyBase::Sale { 1.0 } else { income_exposure(w, p) };
            settle_evasion(w, p, &r, &l, amount, format!("hiding {} coins of tax", coins(amount)), exposure);
        }
    }
}

struct Temptation { r: Ref, gain: f32, p_detect: f32, cost: f32 }

/// How plainly hidden income shows in the books (`Offence::exposure`). What an
/// employer pays out is written down twice, in their books and in the
/// taker's, so a clerk who looks at either finds it; a public payroll is the
/// clerks' own. What an owner or landlord takes is written only where they
/// choose to write it.
fn income_exposure(w: &World, p: PersonId) -> f32 {
    match &w.person(p).job {
        // Calibrates how plainly income shows in the books by its source: a public wage cannot be hidden, a private wage hardly, an owner's takings often.
        Some(j) if !j.owner => if matches!(w.firms.get(j.firm.ix()).map(|f| f.owner), Some(Owner::State(_))) { 3.0 } else { 1.6 },
        _ => 0.5,
    }
}

fn evasion_cost(w: &World, p: PersonId, l: &Levy, due: f32) -> f32 {
    let s = Sanction { jail_days: l.evasion_jail_days.max(0.0), ..Default::default() };
    decide::sanction_cost(w, p, &s, due * (1.0 + l.evasion_fine_multiple.max(0.0)))
}

/// Each adult decides, levy by levy, whether to hide next week's income.
fn choose_evasion(w: &mut World) {
    let bases = [LevyBase::Income, LevyBase::Wage, LevyBase::Profit, LevyBase::RentIncome];
    if bases.iter().all(|b| w.law.index.levies(*b).is_empty()) {
        for p in w.persons.iter_mut() { p.fiscal.evading.clear(); }
        return;
    }
    for p in w.present_adults() {
        w.persons[p.ix()].fiscal.evading.clear();
        let mut tempt: Vec<Temptation> = Vec::new();
        {
            let w0: &World = w;
            let (wage, profit, rent) = income_record(w0, p);
            if wage + profit + rent <= 0.0 { continue; }
            let trail = income_exposure(w0, p);
            for (base, daily) in [(LevyBase::Income, wage + profit + rent), (LevyBase::Wage, wage), (LevyBase::Profit, profit), (LevyBase::RentIncome, rent)] {
                if daily <= 0.0 { continue; }
                for r in w0.law.index.levies(base) {
                    if !subject_to(w0, p, r.jur) { continue; }
                    let Some(l) = r.levy(w0) else { continue };
                    let Some(rate) = levy_rate(w0, l, p, &[("amount", daily)]) else { continue };
                    let due = daily * 7.0 * rate;
                    if due < 0.3 { continue; }
                    let p_detect = (enforce::detection_chance(w0, p, r.statute, paper_place(w0, p), Trail::Paper) * trail).clamp(0.0, 0.95);
                    tempt.push(Temptation { r: *r, gain: due, p_detect, cost: evasion_cost(w0, p, l, due) });
                }
            }
        }
        for t in tempt {
            if decide::would_break(w, p, t.r.statute, t.gain, t.p_detect, t.cost) {
                w.persons[p.ix()].fiscal.evading.push((t.r.statute, t.r.clause));
            }
        }
    }
}

/// Each seller decides whether to keep a second set of books this week.
fn choose_off_books(w: &mut World) {
    w.law.off_books.clear();
    if w.law.index.levies(LevyBase::Sale).is_empty() { return; }
    for fi in 0..w.firms.len() {
        let mut tempt: Vec<Temptation> = Vec::new();
        let mgr;
        {
            let w0: &World = w;
            let f = &w0.firms[fi];
            if !f.open || matches!(f.owner, Owner::State(_)) { continue; }
            let Some(m) = f.manager.filter(|m| m.ix() < w0.persons.len() && w0.person(*m).present) else { continue };
            let Some(good) = firm_good(f) else { continue };
            mgr = m;
            for r in w0.law.index.levies(LevyBase::Sale) {
                if !binds_at(w0, r.jur, f.place) { continue; }
                let Some(l) = r.levy(w0) else { continue };
                let Some(rate) = sale_rate(w0, l, f, good, 1.0) else { continue };
                let due = f.avg_sales.max(0.0) * f.sell_price.max(0.0) * 7.0 * rate;
                if due <= 0.5 { continue; }
                // A co-operative's manager keeps only a share of what is hidden.
                let gain = due * if matches!(f.owner, Owner::Coop(_)) { 0.4 } else { 1.0 };
                let p_detect = enforce::detection_chance(w0, m, r.statute, f.place, Trail::Paper).clamp(0.0, 0.95);
                tempt.push(Temptation { r: *r, gain, p_detect, cost: evasion_cost(w0, m, l, due) });
            }
        }
        for t in tempt {
            if decide::would_break(w, mgr, t.r.statute, t.gain, t.p_detect, t.cost) {
                w.law.off_books.push(FirmId(fi as u32));
                break;
            }
        }
    }
}

struct WeeklyDue { r: Ref, payer: PersonId, due: f32, what: &'static str, trail: f32 }

/// Wealth, property and head taxes fall due.
fn weekly_levies(w: &mut World) {
    let none = [LevyBase::Wealth, LevyBase::Property, LevyBase::Head].iter().all(|b| w.law.index.levies(*b).is_empty());
    if none { return; }
    let mut dues: Vec<WeeklyDue> = Vec::new();
    {
        let w0: &World = w;
        let ix = &w0.law.index;
        for h in &w0.households {
            let adults = w0.adults_of(h.id);
            let Some(payer) = w0.head_of(h.id) else { continue };
            let wealth = h.wealth / adults.len().max(1) as f32;
            for r in ix.levies(LevyBase::Wealth) {
                if !subject_to(w0, payer, r.jur) { continue; }
                let Some(l) = r.levy(w0) else { continue };
                for a in &adults {
                    if let Some(rate) = levy_rate(w0, l, *a, &[("amount", wealth)]) {
                        dues.push(WeeklyDue { r: *r, payer: *a, due: wealth.max(0.0) * rate, what: "wealth", trail: 1.0 });
                    }
                }
            }
            for r in ix.levies(LevyBase::Property) {
                let Some(l) = r.levy(w0) else { continue };
                let value: f32 = w0.places.iter().filter(|pl| pl.owner == Owner::Household(h.id) && within(w0, pl.ward, r.jur)).map(|pl| pl.value).sum();
                if value <= 0.0 { continue; }
                if let Some(rate) = levy_rate(w0, l, payer, &[("amount", value)]) {
                    // Buildings cannot be hidden: a deed is easy to check.
                    dues.push(WeeklyDue { r: *r, payer, due: value * rate, what: "property", trail: 2.5 });
                }
            }
            for r in ix.levies(LevyBase::Head) {
                if !subject_to(w0, payer, r.jur) { continue; }
                let Some(l) = r.levy(w0) else { continue };
                let due: f32 = w0.members(h.id).into_iter().filter_map(|m| levy_rate(w0, l, m, &[("amount", 1.0)])).sum();
                dues.push(WeeklyDue { r: *r, payer, due, what: "head", trail: 1.0 });
            }
        }
    }
    for d in dues {
        if d.due <= 0.01 { continue; }
        let Some(l) = d.r.levy(w).cloned() else { continue };
        let sid = d.r.statute;
        let p_detect = (enforce::detection_chance(w, d.payer, sid, paper_place(w, d.payer), Trail::Paper) * d.trail).clamp(0.0, 0.95);
        let cost = evasion_cost(w, d.payer, &l, d.due);
        if decide::would_break(w, d.payer, sid, d.due, p_detect, cost) {
            if let Some(s) = w.statute_mut(sid) { s.stats.offences += 1; }
            tally_today(w, &d.r, true);
            settle_evasion(w, d.payer, &d.r, &l, d.due, format!("dodging the {} tax", d.what), d.trail);
            continue;
        }
        tally_today(w, &d.r, false);
        let h = w.hh_of_mut(d.payer);
        let paid = d.due.min(h.money.max(0.0));
        h.money -= paid;
        treasury_collect(w, d.r.jur, paid, Some(sid));
        w.persons[d.payer.ix()].income.tax += paid;
        record_impact(w, d.payer, sid, -paid);
        if paid < d.due - 0.5 {
            w.note(d.payer, "money", format!("Could not pay the full {} tax - {} coins short.", d.what, coins(d.due - paid)));
        }
    }
}

/// The weekly reckoning (first morning of the week): audits of last week's
/// hidden income, each taxpayer's choice whether to hide next week's, and the
/// taxes that fall due weekly.
pub(crate) fn weekly(w: &mut World) {
    ensure(w);
    audit(w);
    choose_evasion(w);
    choose_off_books(w);
    weekly_levies(w);
}

// ------------------------------------------------------ transfers and mint

/// Pay out what treasuries owe people. Each jurisdiction pays pro rata if it
/// is short; the shortfall is recorded on the jurisdiction and on each person
/// left short.
pub(crate) fn disburse(w: &mut World, dues: Vec<(Ref, PersonId, f32)>) {
    if dues.is_empty() { return; }
    open_books(w);
    for ji in 0..w.polity.jurisdictions.len() {
        let jur = JurId(ji as u32);
        let total: f32 = dues.iter().filter(|(r, _, _)| r.jur == jur).map(|(_, _, a)| *a).sum();
        if total <= 0.0 { continue; }
        let scale = (w.polity.jurisdictions[ji].treasury.max(0.0) / total).min(1.0);
        let short = scale < 0.98;
        for (r, p, amount) in dues.iter().filter(|(r, _, _)| r.jur == jur) {
            let paid = treasury_pay(w, jur, amount * scale, Some(r.statute));
            if paid > 0.0 {
                let to = payee_for(w, *p);
                pay_income(w, to, paid, IncomeKind::Transfer);
                record_impact(w, to, r.statute, paid);
            }
            if short {
                let to = payee_for(w, *p);
                w.persons[to.ix()].fiscal.short_today += amount - paid;
            }
        }
        if short {
            treasury_shortfall(w, jur, total * (1.0 - scale));
            // Said when it begins and then once a fortnight while it lasts, not every morning.
            if w.law.shortfall_noted == 0 || w.day() + 1 - w.law.shortfall_noted >= 14 {
                w.law.shortfall_noted = w.day() + 1;
                let name = jur_name(w, jur).to_string();
                w.chronicle("economy", format!("The treasury of {name} could pay only {}% of what it owes in benefits.", (scale * 100.0).round() as i32));
            }
        }
    }
}

fn transfer_dues(w: &World, r: &Ref, out: &mut Vec<(Ref, PersonId, f32)>) {
    let Some(t) = r.transfer(w) else { return };
    for p in residents(w, r.jur) {
        if !person_truth(w, &t.who, p) { continue; }
        let amount = person_num(w, &t.amount, p, &[], 0.0);
        if amount > 0.0 { out.push((*r, p, amount)); }
    }
}

/// The morning's transfers: daily ones every day, weekly ones on the first day of the week, yearly ones on the first of the year.
pub(crate) fn pay_transfers(w: &mut World) {
    if w.law.index.transfers.is_empty() { return; }
    let mut dues = Vec::new();
    {
        let w0: &World = w;
        for r in &w0.law.index.transfers {
            if r.transfer(w0).map(|t| period_due(w0, t.period)).unwrap_or(false) { transfer_dues(w0, r, &mut dues); }
        }
    }
    disburse(w, dues);
}

/// A one-off transfer, paid when its statute takes effect.
pub(crate) fn pay_once(w: &mut World, r: &Ref) {
    let mut dues = Vec::new();
    transfer_dues(w, r, &mut dues);
    disburse(w, dues);
}

/// Strike new coin into a treasury. This creates money.
pub(crate) fn mint(w: &mut World, jur: JurId, amount: f32) {
    if !positive(amount) || jur.ix() >= w.polity.jurisdictions.len() { return; }
    w.polity.jurisdictions[jur.ix()].treasury += amount;
    w.law.minted += amount;
}

pub(crate) fn run_mint(w: &mut World) {
    for i in 0..w.law.index.mints.len() {
        let r = w.law.index.mints[i];
        if let Some(Clause::Mint { amount, period }) = r.get(w) {
            let (amount, period) = (*amount, *period);
            if period_due(w, period) { mint(w, r.jur, amount); }
        }
    }
}
