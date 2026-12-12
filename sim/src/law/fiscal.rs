//! Money flowing between people, firms and treasuries: income and its
//! withholding, evasion and audits, the weekly levies, sales and payroll
//! taxes, tariffs, tolls and death duties, price limits, subsidies,
//! transfers and the mint.
//!
//! A levy is paid to, and a grant drawn from, the treasury of the statute's
//! own jurisdiction. A person answers to a district's levies and grants if
//! they live there; a sale is taxed where it is made; land and buildings are
//! taxed where they stand; a firm's payroll and nuisance where it works.
//!
//! Where each base is collected (the doors other modules must call):
//!  * income, wage, profit, rent_income, interest: `pay_income`, withheld as it is paid (economy's payroll,
//!    dividends and gig pay; housing's rents; lenders' interest; gov's salaries; transfers here);
//!  * sale: `sale_tax` on every sale (economy::buy / buy_service);
//!  * payroll: `payroll_tax` at the day's close (economy's payroll);
//!  * firm_profit: `profit_tax` as a firm books a day's profit (economy's close of the day);
//!  * import, export: `collect_tariff` when goods cross with the traders (economy);
//!  * toll: `toll` on arrival at a place (life);
//!  * inheritance: `inheritance_tax` when an estate passes (demography);
//!  * wealth, land_value, building_value, head, vacancy, nuisance: here, on the first morning of each week,
//!    reckoned per owner from `Holdings` and per firm from its lines.
use super::ctx::*;
use super::index::{ensure, idx, Index, LevyRef, Ref};
use super::*;
use crate::decide;
use crate::enforce::{self, Offence, Trail};
use crate::expr::{Scope, Value};
use crate::scope::{FirmScope, PersonScope, TownScope};

// -------------------------------------------------------------- the levy scope

/// The scope a levy's `rate` and `who` are read in: a base scope (person, firm or town) with `amount` (and for
/// border levies `good`) laid over it, and two functions for schedules: `marginal(x, [thresholds], [rates])` - the
/// tax on `x` under marginal brackets - and `effective(x, [thresholds], [rates])`, that tax as a fraction of `x`.
pub(crate) struct LevyScope<'a> {
    pub base: &'a dyn Scope,
    pub vars: &'a [(&'a str, Value)],
}
pub(crate) const LEVY_FUNCS: [&str; 2] = ["marginal", "effective"];

/// The tax on `x` under marginal brackets: rate `r[i]` on the part of `x` above `t[i]` (and below `t[i+1]`).
pub(crate) fn marginal(x: f64, t: &[f64], r: &[f64]) -> f64 {
    let mut tax = 0.0;
    for i in 0..t.len().min(r.len()) {
        let lo = t[i];
        let hi = t.get(i + 1).copied().unwrap_or(f64::INFINITY);
        if x > lo { tax += (x.min(hi) - lo) * r[i]; }
    }
    tax.max(0.0)
}
fn nums(v: Option<&Value>) -> Vec<f64> { match v { Some(Value::List(l)) => l.iter().map(|x| x.num()).collect(), Some(x) => vec![x.num()], None => Vec::new() } }
impl Scope for LevyScope<'_> {
    fn get(&self, path: &[String]) -> Value {
        if path.len() == 1 { if let Some((_, v)) = self.vars.iter().find(|(k, _)| *k == path[0]) { return v.clone(); } }
        self.base.get(path)
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> {
        match name {
            "marginal" | "effective" => {
                let x = args.first().map(|v| v.num()).unwrap_or(0.0);
                let tax = marginal(x, &nums(args.get(1)), &nums(args.get(2)));
                Some(Value::Num(if name == "marginal" { tax } else if x > 0.0 { tax / x } else { 0.0 }))
            }
            _ => self.base.call(name, args),
        }
    }
}

/// Does a levy bind this person, and at what rate (a fraction of the base, or coins for the bases counted in
/// coins), with `amount` bound to the base? Person scope.
pub(crate) fn levy_rate(w: &World, l: &Levy, p: PersonId, amount: f32) -> Option<f32> {
    let person = PersonScope { w, pid: p, extra: &[] };
    let vars = [("amount", Value::from(amount))];
    let sc = LevyScope { base: &person, vars: &vars };
    if !truth(&l.who, &sc) { return None; }
    Some(clamp_rate(l.base, number(&l.rate, &sc, 0.0)))
}
/// As `levy_rate`, for the bases that fall on firms (firm scope).
pub(crate) fn firm_levy_rate(w: &World, l: &Levy, f: FirmId, amount: f32) -> Option<f32> {
    let firm = FirmScope { w, firm: f, extra: &[] };
    let vars = [("amount", Value::from(amount))];
    let sc = LevyScope { base: &firm, vars: &vars };
    if !truth(&l.who, &sc) { return None; }
    Some(clamp_rate(l.base, number(&l.rate, &sc, 0.0)))
}
/// As `levy_rate`, for border levies (town scope with `amount` and `good`).
pub(crate) fn border_levy_rate(w: &World, l: &Levy, good: GoodId, amount: f32) -> Option<f32> {
    let town = TownScope { w, subject: None };
    let name = w.codex.goods.get(good.ix()).map(|g| g.name.clone()).unwrap_or_default();
    let vars = [("amount", Value::from(amount)), ("good", Value::from(name))];
    let sc = LevyScope { base: &town, vars: &vars };
    if !truth(&l.who, &sc) { return None; }
    Some(clamp_rate(l.base, number(&l.rate, &sc, 0.0)))
}
/// Is a base counted in coins (a head tax, a toll, a vacancy or nuisance charge) rather than as a share?
pub(crate) fn in_coins(b: LevyBase) -> bool { matches!(b, LevyBase::Head | LevyBase::Toll | LevyBase::Vacancy | LevyBase::Nuisance) }
fn clamp_rate(b: LevyBase, r: f32) -> f32 {
    if !r.is_finite() { return 0.0; }
    if in_coins(b) { r.max(0.0) } else if b == LevyBase::Import { r.clamp(0.0, 5.0) } else { r.clamp(0.0, 1.0) }
}

// ------------------------------------------------------- what a law has cost

/// Note that a statute cost (negative) or paid (positive) a person some coins.
pub(crate) fn record_impact(w: &mut World, p: PersonId, sid: StatuteId, coins: f32) {
    if coins == 0.0 || !coins.is_finite() || p.ix() >= w.persons.len() { return; }
    let list = &mut w.persons[p.ix()].fiscal.impact;
    match list.iter_mut().find(|i| i.statute == sid) {
        Some(i) => i.today += coins,
        None => list.push(Impact { statute: sid, today: coins, avg: 0.0 }),
    }
}

/// Morning: fold yesterday's impacts and income by kind into their weekly averages. Arrears under a statute no
/// longer in force are owed by nobody.
pub(crate) fn fold_day(w: &mut World) {
    let gone: Vec<StatuteId> = w.persons.iter().flat_map(|p| p.fiscal.arrears.iter().map(|a| a.0)).filter(|sid| !w.statute(*sid).is_some_and(|s| s.is_active())).collect();
    for p in w.persons.iter_mut() {
        let f = &mut p.fiscal;
        if !gone.is_empty() { f.arrears.retain(|a| !gone.contains(&a.0)); }
        f.short_today = 0.0;
        f.owed_today = 0.0;
        f.deferred_today = 0.0;
        for k in 0..4 {
            f.avg_kind[k] = f.avg_kind[k] * (6.0 / 7.0) + f.today_kind[k] / 7.0;
            f.recent_kind[k] = 0.5 * f.recent_kind[k] + 0.5 * f.today_kind[k];
            f.today_kind[k] = 0.0;
        }
        if f.impact.is_empty() { continue; }
        for i in f.impact.iter_mut() {
            i.avg = i.avg * (6.0 / 7.0) + i.today / 7.0;
            i.today = 0.0;
        }
        f.impact.retain(|i| i.avg.abs() > 0.005);
    }
}

/// See `law::lived_impact`.
pub fn lived_impact(w: &World, p: PersonId, sid: StatuteId) -> f32 {
    w.persons.get(p.ix()).and_then(|x| x.fiscal.impact.iter().find(|i| i.statute == sid)).map(|i| i.avg * (6.0 / 7.0) + i.today / 7.0).unwrap_or(0.0)
}

// ------------------------------------------------------------------ income

fn kind_ix(kind: IncomeKind) -> Option<usize> {
    match kind { IncomeKind::Wage => Some(0), IncomeKind::Profit => Some(1), IncomeKind::Rent => Some(2), IncomeKind::Interest => Some(3), _ => None }
}
pub(crate) fn bases_for(kind: IncomeKind) -> &'static [LevyBase] {
    match kind {
        IncomeKind::Wage => &[LevyBase::Income, LevyBase::Wage],
        IncomeKind::Profit => &[LevyBase::Income, LevyBase::Profit],
        IncomeKind::Rent => &[LevyBase::Income, LevyBase::RentIncome],
        IncomeKind::Interest => &[LevyBase::Income, LevyBase::Interest],
        IncomeKind::Transfer | IncomeKind::Other => &[],
    }
}

fn tally_today(w: &mut World, r: &Ref, broken: bool) {
    if let Some(s) = w.statute_mut(r.statute) {
        if broken { s.stats.today_offences += 1 } else { s.stats.today_refrained += 1 }
    }
}

fn add_owed(w: &mut World, p: PersonId, r: &Ref, t: f32) {
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    let owed = &mut per.fiscal.owed;
    match owed.iter_mut().find(|(s, c, _)| *s == r.statute && *c == r.clause) {
        Some(e) => e.2 += t,
        None => owed.push((r.statute, r.clause, t)),
    }
}

/// The levies due on a payment of this kind to this person: (levy, coins, hidden?).
fn income_dues(w: &World, ix: &Index, p: PersonId, amount: f32, kind: IncomeKind, honest: bool) -> Vec<(Ref, f32, bool)> {
    let mut dues = Vec::new();
    let evading = &w.person(p).fiscal.evading;
    for b in bases_for(kind) {
        for lr in ix.levies(*b) {
            if !subject(w, p, lr.r.jur) { continue; }
            let Some(l) = lr.r.levy(w) else { continue };
            let Some(rate) = levy_rate(w, l, p, amount) else { continue };
            if rate <= 0.0 { continue; }
            dues.push((lr.r, amount * rate, !honest && evading.contains(&(lr.r.statute, lr.r.clause))));
        }
    }
    dues
}

/// See `law::pay_income`.
#[track_caller]
pub fn pay_income(w: &mut World, payer: Owner, p: PersonId, gross: f32, kind: IncomeKind) -> f32 {
    if !positive(gross) || p.ix() >= w.persons.len() { return 0.0; }
    let h = w.persons[p.ix()].household;
    if h.ix() >= w.households.len() { return 0.0; }
    let tag = std::mem::replace(&mut w.ledger.tag, match kind { IncomeKind::Wage => "pay: wage", IncomeKind::Profit => "pay: profit", IncomeKind::Rent => "pay: rent", IncomeKind::Interest => "pay: interest", IncomeKind::Transfer => "pay: transfer", IncomeKind::Other => "pay: other" });
    let paid = w.transfer(payer, Owner::Household(h), gross);
    w.ledger.tag = tag;
    if paid <= 0.0 { return 0.0; }
    if let Owner::State(j) = payer { if let Some(x) = w.polity.jurisdictions.get_mut(j.ix()) { x.spending_today += paid; } }
    {
        let per = &mut w.persons[p.ix()];
        let inc = &mut per.income;
        match kind { IncomeKind::Wage => inc.wage += paid, IncomeKind::Profit => inc.profit += paid, IncomeKind::Rent => inc.rent += paid, IncomeKind::Interest => inc.interest += paid, IncomeKind::Transfer => inc.transfer += paid, IncomeKind::Other => inc.other += paid }
        if let Some(k) = kind_ix(kind) { per.fiscal.today_kind[k] += paid; }
    }
    ensure(w);
    let mut tax = 0.0;
    if w.law.index.has_levies(bases_for(kind)) {
        let dues = {
            let w0: &World = w;
            income_dues(w0, &w0.law.index, p, paid, kind, false)
        };
        for (r, t, hidden) in dues {
            if hidden {
                add_owed(w, p, &r, t);
                tally_today(w, &r, true);
            } else {
                let t = t.min(paid - tax);
                if t > 0.0 {
                    let got = super::treasury_collect(w, r.jur, Owner::Household(h), t, Some(r.statute));
                    record_impact(w, p, r.statute, -got);
                    tax += got;
                }
                tally_today(w, &r, false);
            }
        }
    }
    w.persons[p.ix()].income.tax += tax;
    paid - tax
}

/// See `law::expected_tax`.
pub fn expected_tax(w: &World, p: PersonId, amount: f32, kind: IncomeKind) -> f32 {
    if p.ix() >= w.persons.len() || !positive(amount) { return 0.0; }
    let ix = idx(w);
    if !ix.has_levies(bases_for(kind)) { return 0.0; }
    let person = w.person(p);
    let total: f32 = income_dues(w, &ix, p, amount, kind, true).iter().filter(|(r, _, _)| !person.fiscal.evading.contains(&(r.statute, r.clause))).map(|(_, t, _)| *t).sum();
    total.min(amount)
}

// ----------------------------------------------------- sales and payroll

fn keeps_two_books(w: &World, firm: FirmId) -> bool {
    w.law.off_books.contains(&firm) && w.firms.get(firm.ix()).is_some_and(|f| !f.is_agency() && f.manager.is_some())
}

/// The sales levies due on a sale of `good` worth `value` by `firm` at `place`: (levy, coins).
fn sale_dues(w: &World, ix: &Index, firm: FirmId, good: GoodId, value: f32, place: PlaceId) -> Vec<(Ref, f32)> {
    let mut out = Vec::new();
    for lr in ix.levies(LevyBase::Sale) {
        if lr.good.is_some_and(|g| g != good) || !binds_at(w, lr.r.jur, place) { continue; }
        let Some(l) = lr.r.levy(w) else { continue };
        let Some(rate) = firm_levy_rate(w, l, firm, value) else { continue };
        if rate <= 0.0 { continue; }
        if !is_everyone(&l.what) {
            let mut act = Act::new(Action::Sell, place, value).firm(firm);
            act.good = Some(good);
            act.price = w.firms.get(firm.ix()).and_then(|f| f.price_of(good)).unwrap_or(value);
            act.quantity = if act.price > 0.0 { value / act.price } else { 1.0 };
            act.share_of_market = crate::economy::share_of_market(w, firm, good);
            if !act_truth(w, &l.what, firm_person(w, firm).unwrap_or(NOBODY), &act) { continue; }
        }
        out.push((lr.r, value * rate));
    }
    out
}

/// Take what is due from a firm's till, or (off the books) note it as owed by its manager. Returns what was taken.
fn take_from_firm(w: &mut World, firm: FirmId, dues: Vec<(Ref, f32)>, cap: f32) -> f32 {
    let hidden = keeps_two_books(w, firm);
    let mgr = w.firms[firm.ix()].manager;
    let owner = w.firms[firm.ix()].principal();
    let owner_person = match owner { Owner::Household(h) => w.head_of(h), _ => None };
    let mut tax = 0.0;
    for (r, t) in dues {
        match (hidden, mgr) {
            (true, Some(m)) => { add_owed(w, m, &r, t); tally_today(w, &r, true); }
            _ => {
                let t = t.min(cap - tax);
                if t > 0.0 {
                    let got = super::treasury_collect(w, r.jur, Owner::Firm(firm), t, Some(r.statute));
                    if let Some(op) = owner_person { record_impact(w, op, r.statute, -got); }
                    tax += got;
                }
                tally_today(w, &r, false);
            }
        }
    }
    if tax > 0.0 { w.firms[firm.ix()].today.tax += tax; }
    tax
}

/// See `law::sale_tax`.
pub fn sale_tax(w: &mut World, firm: FirmId, good: GoodId, value: f32, place: PlaceId) -> f32 {
    if !positive(value) || firm.ix() >= w.firms.len() { return 0.0; }
    ensure(w);
    if w.law.index.levies(LevyBase::Sale).is_empty() { return 0.0; }
    let dues = { let w0: &World = w; sale_dues(w0, &w0.law.index, firm, good, value, place) };
    if dues.is_empty() { return 0.0; }
    take_from_firm(w, firm, dues, value)
}

/// See `law::sale_tax_rate`.
pub fn sale_tax_rate(w: &World, firm: FirmId, good: GoodId) -> f32 {
    if firm.ix() >= w.firms.len() { return 0.0; }
    let ix = idx(w);
    if ix.levies(LevyBase::Sale).is_empty() || keeps_two_books(w, firm) { return 0.0; }
    let place = firm_place(w, firm);
    let price = w.firms[firm.ix()].price_of(good).unwrap_or(1.0).max(0.01);
    let total: f32 = sale_dues(w, &ix, firm, good, price, place).iter().map(|(_, t)| *t).sum();
    (total / price).min(0.95)
}

fn payroll_dues(w: &World, ix: &Index, firm: FirmId, wages: f32) -> Vec<(Ref, f32)> {
    let place = firm_place(w, firm);
    let mut out = Vec::new();
    for lr in ix.levies(LevyBase::Payroll) {
        if !binds_at(w, lr.r.jur, place) { continue; }
        let Some(l) = lr.r.levy(w) else { continue };
        if let Some(rate) = firm_levy_rate(w, l, firm, wages) { if rate > 0.0 { out.push((lr.r, wages * rate)); } }
    }
    out
}

/// See `law::payroll_tax`.
pub fn payroll_tax(w: &mut World, firm: FirmId, wages: f32) -> f32 {
    if !positive(wages) || firm.ix() >= w.firms.len() { return 0.0; }
    ensure(w);
    if w.law.index.levies(LevyBase::Payroll).is_empty() { return 0.0; }
    let dues = { let w0: &World = w; payroll_dues(w0, &w0.law.index, firm, wages) };
    take_from_firm(w, firm, dues, f32::INFINITY)
}

fn profit_dues(w: &World, ix: &Index, firm: FirmId, profit: f32) -> Vec<(Ref, f32)> {
    let place = firm_place(w, firm);
    let mut out = Vec::new();
    for lr in ix.levies(LevyBase::FirmProfit) {
        if !binds_at(w, lr.r.jur, place) { continue; }
        let Some(l) = lr.r.levy(w) else { continue };
        if let Some(rate) = firm_levy_rate(w, l, firm, profit) { if rate > 0.0 { out.push((lr.r, profit * rate)); } }
    }
    out
}

/// See `law::profit_tax`.
pub fn profit_tax(w: &mut World, firm: FirmId, profit: f32) -> f32 {
    if !positive(profit) || firm.ix() >= w.firms.len() { return 0.0; }
    ensure(w);
    if w.law.index.levies(LevyBase::FirmProfit).is_empty() { return 0.0; }
    let dues = { let w0: &World = w; profit_dues(w0, &w0.law.index, firm, profit) };
    take_from_firm(w, firm, dues, profit)
}

/// See `law::reserve_floor`.
pub fn reserve_floor(w: &World, bank: FirmId) -> f32 {
    let Some(f) = w.firms.get(bank.ix()) else { return 0.0 };
    if f.bank.is_none() { return 0.0; }
    let ix = idx(w);
    if ix.reserves.is_empty() { return 0.0; }
    let place = firm_place(w, bank);
    let mut floor = 0.0f32;
    for r in &ix.reserves {
        if !binds_at(w, r.jur, place) { continue; }
        let Some(rule) = r.reserve(w) else { continue };
        if !crate::scope::firm_bool(w, &rule.who, bank, true) { continue; }
        let ratio = crate::scope::firm_num(w, &rule.ratio, bank, 0.0);
        if ratio.is_finite() { floor = floor.max(ratio.clamp(0.0, 1.0)); }
    }
    floor
}

/// See `law::payroll_tax_rate`.
pub fn payroll_tax_rate(w: &World, firm: FirmId, skill: SkillId) -> f32 {
    if firm.ix() >= w.firms.len() { return 0.0; }
    let ix = idx(w);
    if ix.levies(LevyBase::Payroll).is_empty() || keeps_two_books(w, firm) { return 0.0; }
    let f = &w.firms[firm.ix()];
    let wage = f.wage_of(skill).unwrap_or(w.codex.base_wage).max(0.01) * 8.0;
    let wages = f.yesterday.wages.max(wage);
    let total: f32 = payroll_dues(w, &ix, firm, wages).iter().map(|(_, t)| *t).sum();
    total / wages
}

// --------------------------------------------------------------- the border

/// Where the outside traders deal: the first gate (the heart if there is none).
fn trade_place(w: &World) -> PlaceId { w.map.gates.first().copied().unwrap_or(w.map.heart) }

fn tariff_dues(w: &World, ix: &Index, payer: Owner, import: bool, good: GoodId, value: f32) -> Vec<(Ref, f32)> {
    let base = if import { LevyBase::Import } else { LevyBase::Export };
    let place = trade_place(w);
    let mut out = Vec::new();
    for lr in ix.levies(base) {
        if lr.good.is_some_and(|g| g != good) || !binds_at(w, lr.r.jur, place) { continue; }
        let Some(l) = lr.r.levy(w) else { continue };
        let Some(rate) = border_levy_rate(w, l, good, value) else { continue };
        if rate <= 0.0 { continue; }
        if !is_everyone(&l.what) {
            let mut act = Act::new(if import { Action::Buy } else { Action::Sell }, place, value);
            act.good = Some(good);
            if let Owner::Firm(f) = payer { act.firm = Some(f); }
            if !act_truth(w, &l.what, w.answerable(payer).unwrap_or(NOBODY), &act) { continue; }
        }
        out.push((lr.r, rate));
    }
    out
}

/// See `law::tariff_rate`.
pub fn tariff_rate(w: &World, import: bool, good: GoodId) -> f32 {
    let ix = idx(w);
    let total: f32 = tariff_dues(w, &ix, Owner::None, import, good, 1.0).iter().map(|(_, r)| *r).sum();
    total.min(if import { 5.0 } else { 1.0 })
}

/// See `law::collect_tariff`.
pub fn collect_tariff(w: &mut World, payer: Owner, import: bool, good: GoodId, value: f32) -> f32 {
    if !positive(value) { return 0.0; }
    ensure(w);
    let base = if import { LevyBase::Import } else { LevyBase::Export };
    if w.law.index.levies(base).is_empty() { return 0.0; }
    let dues = { let w0: &World = w; tariff_dues(w0, &w0.law.index, payer, import, good, value) };
    let cap = if import { value * 5.0 } else { value };
    let mut tax = 0.0;
    for (r, rate) in dues {
        let t = (value * rate).min(cap - tax);
        if t > 0.0 { tax += super::treasury_collect(w, r.jur, payer, t, Some(r.statute)); }
    }
    if let Owner::Firm(f) = payer { if let Some(x) = w.firms.get_mut(f.ix()) { x.today.tax += tax; } }
    tax
}

// ------------------------------------------------------------------- tolls

/// The toll due from this person for entering this place, and the levy that asks it (None when there is none).
/// Cheap when no toll is in force anywhere: one look at the index.
pub fn toll_due(w: &World, p: PersonId, place: PlaceId) -> Option<(Ref, f32)> {
    if p.ix() >= w.persons.len() || place.ix() >= w.places.len() { return None; }
    let ix = idx(w);
    let tolls: &[LevyRef] = ix.levies(LevyBase::Toll);
    if tolls.is_empty() { return None; }
    let mut best: Option<(Ref, f32)> = None;
    for lr in tolls {
        if !lr.place.matches(w, place) || !binds_at(w, lr.r.jur, place) { continue; }
        let Some(l) = lr.r.levy(w) else { continue };
        if !is_everyone(&l.what) && !act_truth(w, &l.what, p, &Act::new(Action::Visit, place, 0.0)) { continue; }
        let Some(due) = levy_rate(w, l, p, 1.0) else { continue };
        if due > 0.0 { best = Some(match best { Some((r, d)) => (r, d + due), None => (lr.r, due) }); }
    }
    best
}

/// See `law::toll`.
pub fn toll(w: &mut World, p: PersonId, place: PlaceId) -> f32 {
    ensure(w);
    if w.law.index.levies(LevyBase::Toll).is_empty() { return 0.0; }
    let Some((r, due)) = toll_due(w, p, place) else { return 0.0 };
    let Some(l) = r.levy(w).cloned() else { return 0.0 };
    let h = w.person(p).household;
    let money = w.household(h).money;
    let sanction = Sanction { fine: format!("{}", due * l.evasion_fine_multiple.max(0.0)), jail_days: l.evasion_jail_days.max(0.0), ..Default::default() };
    let cost = decide::sanction_cost(w, p, &sanction, due * l.evasion_fine_multiple.max(0.0));
    let p_detect = enforce::detection_chance(w, p, r.statute, place, Trail::Seen).clamp(0.0, 1.0);
    let slips = money < due || decide::would_break(w, p, r.statute, due, p_detect, cost);
    if slips {
        let fine = due * l.evasion_fine_multiple.max(0.0);
        enforce::report_offence(w, Offence { offender: p, statute: r.statute, clause: r.clause as usize, place, trail: Trail::Seen, gain: due, stake: due, what: "slipping past the toll".into(), sanction, fine, victim: None, exposure: 1.0 });
        return 0.0;
    }
    tally_today(w, &r, false);
    let paid = super::treasury_collect(w, r.jur, Owner::Household(h), due, Some(r.statute));
    record_impact(w, p, r.statute, -paid);
    w.persons[p.ix()].income.tax += paid;
    paid
}

// ---------------------------------------------------------------- estates

/// See `law::inheritance_tax`.
pub fn inheritance_tax(w: &mut World, deceased: PersonId, estate: f32) -> f32 {
    if !positive(estate) || deceased.ix() >= w.persons.len() { return 0.0; }
    ensure(w);
    if w.law.index.levies(LevyBase::Inheritance).is_empty() { return 0.0; }
    let dues: Vec<(Ref, f32)> = {
        let w0: &World = w;
        w0.law.index.levies(LevyBase::Inheritance).iter().filter(|lr| subject(w0, deceased, lr.r.jur))
            .filter_map(|lr| lr.r.levy(w0).and_then(|l| levy_rate(w0, l, deceased, estate)).map(|rate| (lr.r, estate * rate))).collect()
    };
    let h = w.person(deceased).household;
    let mut tax = 0.0;
    for (r, t) in dues {
        let t = t.min(estate - tax);
        if t > 0.0 { tax += super::treasury_collect(w, r.jur, Owner::Household(h), t, Some(r.statute)); }
    }
    tax
}

// ------------------------------------------------ price limits & subsidies

/// Does a rule on `rule` speak to a price of `target`? (A wage rule for any craft covers every wage.)
pub(crate) fn covers(rule: Priced, target: Priced) -> bool {
    rule == target || matches!((rule, target), (Priced::Wage(None), Priced::Wage(_)))
}

/// See `law::price_bounds`.
pub fn price_bounds(w: &World, target: Priced, who: PersonId, price: f32, place: PlaceId) -> Option<Bounds> {
    let ix = idx(w);
    if !ix.prices.iter().any(|(t, _)| covers(*t, target)) { return None; }
    let who_ok = who.ix() < w.persons.len();
    let pid = if who_ok { who } else { NOBODY };
    let extra = [("price", price)];
    let mut min: Option<(f32, Ref)> = None;
    let mut max: Option<(f32, Ref)> = None;
    for (t, r) in ix.prices.iter() {
        if !covers(*t, target) { continue; }
        let here = if place.ix() < w.places.len() { binds_at(w, r.jur, place) } else { who_ok && subject(w, who, r.jur) };
        if !here { continue; }
        let Some(rule) = r.price(w) else { continue };
        if !person_truth_with(w, &rule.who, pid, &extra) { continue; }
        if !rule.min.trim().is_empty() {
            let v = person_num(w, &rule.min, pid, &extra, f32::NAN);
            if v.is_finite() && min.map(|(m, _)| v > m).unwrap_or(true) { min = Some((v, *r)); }
        }
        if !rule.max.trim().is_empty() {
            let v = person_num(w, &rule.max, pid, &extra, f32::NAN);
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

/// The most generous subsidy on `target` open to this person: (clause, fraction).
pub(crate) fn best_subsidy(w: &World, ix: &Index, who: PersonId, target: Priced) -> Option<(Ref, f32)> {
    let mut best: Option<(Ref, f32)> = None;
    for (t, r) in &ix.subsidies {
        if !covers(*t, target) || !subject(w, who, r.jur) { continue; }
        let Some(s) = r.subsidy(w) else { continue };
        if !person_truth(w, &s.who, who) { continue; }
        let fr = person_num(w, &s.fraction, who, &[], 0.0).clamp(0.0, 1.0);
        if fr > best.map(|(_, b)| b).unwrap_or(0.0) { best = Some((*r, fr)); }
    }
    best
}

/// See `law::subsidy_rate`.
pub fn subsidy_rate(w: &World, who: PersonId, target: Priced) -> f32 {
    if who.ix() >= w.persons.len() { return 0.0; }
    let ix = idx(w);
    if ix.subsidies.is_empty() { return 0.0; }
    best_subsidy(w, &ix, who, target).map(|(_, fr)| fr).unwrap_or(0.0)
}

/// See `law::subsidy`.
pub fn subsidy(w: &mut World, who: PersonId, target: Priced, gross: f32, to: Owner) -> f32 {
    if !positive(gross) || who.ix() >= w.persons.len() { return 0.0; }
    ensure(w);
    if w.law.index.subsidies.is_empty() { return 0.0; }
    let best = { let w0: &World = w; best_subsidy(w0, &w0.law.index, who, target) };
    let Some((r, fr)) = best else { return 0.0 };
    let due = gross * fr;
    let paid = super::treasury_pay(w, r.jur, to, due, Some(r.statute));
    if paid < due - 0.01 { super::treasury_shortfall(w, r.jur, due - paid); }
    if paid > 0.0 { record_impact(w, who, r.statute, paid); }
    paid
}

// -------------------------------------------------- the weekly reckoning

/// See `law::taxable_income`.
pub(crate) fn books_income(w: &World, p: PersonId) -> [f32; 4] {
    let f = &w.person(p).fiscal;
    let mut out = income_record(w, p);
    for k in 0..4 { if f.avg_kind[k] > 0.0 { out[k] = out[k].min(f.recent_kind[k]); } }
    out
}

/// A day's worth of each kind of taxable income, from a person's record: (wage, profit, rent, interest).
pub(crate) fn income_record(w: &World, p: PersonId) -> [f32; 4] {
    let per = w.person(p);
    let mut out = per.fiscal.avg_kind;
    // Someone newly engaged has no record yet: their engagements say what they will earn.
    if out[0] <= 0.0 {
        out[0] = per.jobs.iter().filter(|e| !e.owner).map(|e| e.wage * e.terms.hours_per_week()).sum::<f32>() / DAYS_PER_WEEK as f32;
    }
    out
}

fn paper_place(w: &World, p: PersonId) -> PlaceId { w.home_of(p).unwrap_or(w.person(p).loc) }

/// Put a hidden tax debt before the enforcement chain (clerks, registers, a court). True if the evader was caught.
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

/// A hidden debt comes up for audit: if the evader is caught the back tax is taken (on top of whatever the court
/// imposed); if not it is lost for good.
fn settle_evasion(w: &mut World, p: PersonId, r: &Ref, l: &Levy, owed: f32, what: String, exposure: f32) -> bool {
    let caught = w.person(p).present && prosecute(w, p, r, l, owed, what, exposure);
    if caught {
        let h = w.person(p).household;
        let back = super::treasury_collect(w, r.jur, Owner::Household(h), owed, Some(r.statute));
        w.persons[p.ix()].income.tax += back;
        record_impact(w, p, r.statute, -back);
    } else if let Some(s) = w.statute_mut(r.statute) {
        s.stats.evaded += owed;
    }
    caught
}

/// How plainly hidden income shows in the books (`Offence::exposure`). What an employer pays out is written down
/// twice, in their books and in the taker's; a public payroll is the clerks' own. What an owner or landlord
/// takes is written only where they choose to write it.
fn income_exposure(w: &World, p: PersonId) -> f32 {
    match w.person(p).main_job() {
        Some(j) if !j.owner => if w.firms.get(j.firm.ix()).is_some_and(|f| f.is_agency()) { 3.0 } else { 1.6 },
        _ => 0.5,
    }
}

/// Audit what was hidden last week.
fn audit(w: &mut World) {
    for pi in 0..w.persons.len() {
        if w.persons[pi].fiscal.owed.is_empty() { continue; }
        let owed = std::mem::take(&mut w.persons[pi].fiscal.owed);
        let p = PersonId(pi as u32);
        for (sid, clause, amount) in owed {
            if amount < 0.05 { continue; }
            let Some(r) = super::index::ref_of(w, sid, clause as usize) else { continue };
            let Some(l) = r.levy(w).cloned() else { continue };
            // Sales kept off the books show only in the seller's own; income is as exposed as its source.
            let exposure = if matches!(l.base, LevyBase::Sale | LevyBase::Payroll) { 1.0 } else { income_exposure(w, p) };
            settle_evasion(w, p, &r, &l, amount, format!("hiding {} coins of tax", coins(amount)), exposure);
        }
    }
}

struct Temptation { r: Ref, gain: f32, p_detect: f32, cost: f32 }

fn evasion_cost(w: &World, p: PersonId, l: &Levy, due: f32) -> f32 {
    let s = Sanction { jail_days: l.evasion_jail_days.max(0.0), ..Default::default() };
    decide::sanction_cost(w, p, &s, due * (1.0 + l.evasion_fine_multiple.max(0.0)))
}

/// Each adult decides, levy by levy, whether to hide next week's income.
fn choose_evasion(w: &mut World) {
    let bases = [LevyBase::Income, LevyBase::Wage, LevyBase::Profit, LevyBase::RentIncome, LevyBase::Interest];
    if !w.law.index.has_levies(&bases) {
        for p in w.persons.iter_mut() { p.fiscal.evading.clear(); }
        return;
    }
    for p in w.present_adults() {
        w.persons[p.ix()].fiscal.evading.clear();
        let mut tempt: Vec<Temptation> = Vec::new();
        {
            let w0: &World = w;
            let [wage, profit, rent, interest] = income_record(w0, p);
            if wage + profit + rent + interest <= 0.0 { continue; }
            let trail = income_exposure(w0, p);
            for (base, daily) in [(LevyBase::Income, wage + profit + rent + interest), (LevyBase::Wage, wage), (LevyBase::Profit, profit), (LevyBase::RentIncome, rent), (LevyBase::Interest, interest)] {
                if daily <= 0.0 { continue; }
                for lr in w0.law.index.levies(base) {
                    if !subject(w0, p, lr.r.jur) { continue; }
                    let Some(l) = lr.r.levy(w0) else { continue };
                    let Some(rate) = levy_rate(w0, l, p, daily) else { continue };
                    let due = daily * 7.0 * rate;
                    if due < 0.3 { continue; }
                    let p_detect = (enforce::detection_chance(w0, p, lr.r.statute, paper_place(w0, p), Trail::Paper) * trail).clamp(0.0, 0.95);
                    tempt.push(Temptation { r: lr.r, gain: due, p_detect, cost: evasion_cost(w0, p, l, due) });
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

/// Each manager decides whether to keep a second set of books this week (sales and payroll off the record).
fn choose_off_books(w: &mut World) {
    w.law.off_books.clear();
    if !w.law.index.has_levies(&[LevyBase::Sale, LevyBase::Payroll]) { return; }
    for fi in 0..w.firms.len() {
        let mut tempt: Vec<Temptation> = Vec::new();
        let mgr;
        {
            let w0: &World = w;
            let f = &w0.firms[fi];
            if !f.open || f.is_agency() { continue; }
            let Some(m) = f.manager.filter(|m| w0.persons.get(m.ix()).is_some_and(|x| x.present)) else { continue };
            mgr = m;
            let place = firm_place(w0, f.id);
            for (base, weekly) in [(LevyBase::Sale, f.yesterday.revenue * 7.0), (LevyBase::Payroll, f.yesterday.wages * 7.0)] {
                if weekly <= 0.0 { continue; }
                for lr in w0.law.index.levies(base) {
                    if !binds_at(w0, lr.r.jur, place) { continue; }
                    let Some(l) = lr.r.levy(w0) else { continue };
                    let Some(rate) = firm_levy_rate(w0, l, f.id, weekly / 7.0) else { continue };
                    let due = weekly * rate;
                    if due <= 0.5 { continue; }
                    // A co-operative's manager keeps only a share of what is hidden.
                    let gain = due * if f.kind == FirmKind::Coop { 0.4 } else { 1.0 };
                    let p_detect = enforce::detection_chance(w0, m, lr.r.statute, place, Trail::Paper).clamp(0.0, 0.95);
                    tempt.push(Temptation { r: lr.r, gain, p_detect, cost: evasion_cost(w0, m, l, due) });
                }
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

struct WeeklyDue { r: Ref, payer: Owner, person: Option<PersonId>, due: f32, what: &'static str, trail: f32 }

/// The weekly levies due from one owner of land and buildings.
fn holdings_dues(w: &World, ix: &Index, owner: Owner, person: Option<PersonId>, firm: Option<FirmId>, out: &mut Vec<WeeklyDue>) {
    let Some(hold) = w.holdings_of(owner) else { return };
    let pid = person.unwrap_or(NOBODY);
    let rate_for = |l: &Levy, amount: f32| match firm { Some(f) if person.is_none() => firm_levy_rate(w, l, f, amount), _ => levy_rate(w, l, pid, amount) };
    for lr in ix.levies(LevyBase::LandValue) {
        let Some(l) = lr.r.levy(w) else { continue };
        let value: f32 = hold.parcels.iter().filter_map(|p| w.parcels.get(p.ix())).filter(|p| within(w, p.jur, lr.r.jur)).map(|p| p.land_value.max(0.0)).sum();
        if value <= 0.0 { continue; }
        if let Some(rate) = rate_for(l, value) { out.push(WeeklyDue { r: lr.r, payer: owner, person, due: value * rate, what: "land", trail: 2.5 }); }
    }
    for lr in ix.levies(LevyBase::BuildingValue) {
        let Some(l) = lr.r.levy(w) else { continue };
        let value: f32 = hold.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing && binds_at(w, lr.r.jur, b.place)).map(|b| b.value.max(0.0)).sum();
        if value <= 0.0 { continue; }
        if let Some(rate) = rate_for(l, value) { out.push(WeeklyDue { r: lr.r, payer: owner, person, due: value * rate, what: "building", trail: 2.5 }); }
    }
    for lr in ix.levies(LevyBase::Vacancy) {
        let Some(l) = lr.r.levy(w) else { continue };
        let empty = hold.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing && binds_at(w, lr.r.jur, b.place))
            .flat_map(|b| b.units.iter()).filter_map(|u| w.units.get(u.ix())).filter(|u| u.tenure == Tenure::Vacant && matches!(u.kind, UnitKind::Dwelling | UnitKind::Room)).count() as f32;
        if empty <= 0.0 { continue; }
        if let Some(rate) = rate_for(l, empty) { out.push(WeeklyDue { r: lr.r, payer: owner, person, due: empty * rate, what: "vacancy", trail: 2.0 }); }
    }
}

/// Wealth, land, building, head, vacancy and nuisance levies fall due.
fn weekly_levies(w: &mut World) {
    let bases = [LevyBase::Wealth, LevyBase::LandValue, LevyBase::BuildingValue, LevyBase::Head, LevyBase::Vacancy, LevyBase::Nuisance];
    debug_assert!(bases.iter().all(|b| super::collected_weekly(*b)));
    if !w.law.index.has_levies(&bases) { return; }
    let mut dues: Vec<WeeklyDue> = Vec::new();
    {
        let w0: &World = w;
        let ix = &w0.law.index;
        for h in &w0.households {
            let adults = w0.adults_of(h.id);
            let Some(head) = w0.head_of(h.id) else { continue };
            let me = Owner::Household(h.id);
            let wealth = h.wealth / adults.len().max(1) as f32;
            for lr in ix.levies(LevyBase::Wealth) {
                if !subject(w0, head, lr.r.jur) { continue; }
                let Some(l) = lr.r.levy(w0) else { continue };
                for a in &adults {
                    if let Some(rate) = levy_rate(w0, l, *a, wealth.max(0.0)) { dues.push(WeeklyDue { r: lr.r, payer: me, person: Some(*a), due: wealth.max(0.0) * rate, what: "wealth", trail: 1.0 }); }
                }
            }
            for lr in ix.levies(LevyBase::Head) {
                if !subject(w0, head, lr.r.jur) { continue; }
                let Some(l) = lr.r.levy(w0) else { continue };
                let due: f32 = w0.members(h.id).into_iter().filter_map(|m| levy_rate(w0, l, m, 1.0)).sum();
                dues.push(WeeklyDue { r: lr.r, payer: me, person: Some(head), due, what: "head", trail: 1.0 });
            }
            holdings_dues(w0, ix, me, Some(head), None, &mut dues);
        }
        for f in w0.firms.iter().filter(|f| f.open) {
            let me = Owner::Firm(f.id);
            if !f.holdings.parcels.is_empty() || !f.holdings.buildings.is_empty() { holdings_dues(w0, ix, me, None, Some(f.id), &mut dues); }
            for lr in ix.levies(LevyBase::Nuisance) {
                let Some(l) = lr.r.levy(w0) else { continue };
                // Nuisance made in the week: each station worked at a recipe's nuisance per batch, a batch a day.
                let made: f32 = f.lines.iter().filter(|ln| w0.buildings.get(ln.site.ix()).is_some_and(|b| binds_at(w0, lr.r.jur, b.place)))
                    .map(|ln| w0.codex.nuisance_of(ln.recipe) * ln.stations as f32 * DAYS_PER_WEEK as f32).sum();
                if made <= 0.0 { continue; }
                if let Some(rate) = firm_levy_rate(w0, l, f.id, made) { dues.push(WeeklyDue { r: lr.r, payer: me, person: None, due: made * rate, what: "nuisance", trail: 2.0 }); }
            }
        }
    }
    for d in dues {
        if d.due <= 0.01 { continue; }
        let Some(l) = d.r.levy(w).cloned() else { continue };
        let sid = d.r.statute;
        // Who decides whether to pay: the person named, or whoever answers for the firm.
        let decider = d.person.or_else(|| match d.payer { Owner::Firm(f) => firm_person(w, f), _ => None });
        if let Some(p) = decider.filter(|p| w.persons.get(p.ix()).is_some_and(|x| x.present)) {
            let p_detect = (enforce::detection_chance(w, p, sid, paper_place(w, p), Trail::Paper) * d.trail).clamp(0.0, 0.95);
            let cost = evasion_cost(w, p, &l, d.due);
            if decide::would_break(w, p, sid, d.due, p_detect, cost) {
                settle_evasion(w, p, &d.r, &l, d.due, format!("dodging the {} tax", d.what), d.trail);
                continue;
            }
        }
        tally_today(w, &d.r, false);
        let paid = super::treasury_collect(w, d.r.jur, d.payer, d.due, Some(sid));
        if let Some(p) = d.person {
            w.persons[p.ix()].income.tax += paid;
            record_impact(w, p, sid, -paid);
            if paid < d.due - 0.5 { w.note(p, "money", format!("Could not pay the full {} tax - {} coins short.", d.what, coins(d.due - paid))); }
        } else if let Owner::Firm(f) = d.payer {
            w.firms[f.ix()].today.tax += paid;
        }
    }
}

/// The weekly reckoning (first morning of the week): audits of last week's hidden income, each taxpayer's choice
/// whether to hide next week's, and the levies that fall due weekly.
pub(crate) fn weekly(w: &mut World) {
    ensure(w);
    audit(w);
    choose_evasion(w);
    choose_off_books(w);
    weekly_levies(w);
}

// ------------------------------------------------------ transfers and mint

/// Pay out what treasuries owe people. The state's own servants come first: what its agencies (the watch, the
/// clerks) will ask this morning to make up their day's budgets is set aside (`public::agencies_due`), so that
/// benefits voted beyond the town's means are cut rather than the watch going unpaid and walking off. Each
/// jurisdiction pays everyone the same share out of the rest if it is short. What is left unpaid is, as each
/// transfer's law says (`Shortfall`), either cut for good or carried as arrears to be paid with later payments; it
/// is recorded on the jurisdiction, on the statute (`StatuteStats::owed`, `unpaid`) and on each person left short.
pub(crate) fn disburse(w: &mut World, dues: Vec<(Ref, PersonId, f32)>) {
    let fresh = dues.len();
    disburse_with_arrears(w, dues, fresh);
}

/// `disburse`, where the dues from `fresh` on are arrears falling due again: paid with the rest (pro rata), but
/// not owed afresh, and what of them goes unpaid again stays owed without being felt as a new broken promise.
fn disburse_with_arrears(w: &mut World, dues: Vec<(Ref, PersonId, f32)>, fresh: usize) {
    if dues.is_empty() { return; }
    let mut jurs: Vec<JurId> = dues.iter().map(|(r, _, _)| r.jur).collect();
    jurs.sort_unstable();
    jurs.dedup();
    // Per statute: owed and paid today.
    let mut books: Vec<(StatuteId, f32, f32)> = Vec::new();
    for jur in jurs {
        let total: f32 = dues.iter().filter(|(r, _, _)| r.jur == jur).map(|(_, _, a)| *a).sum();
        if total <= 0.0 { continue; }
        let mut free = w.purse(Owner::State(jur)) - crate::public::agencies_due(w, jur);
        // Short: borrow a week's worth of the gap where the law allows (`Clause::Borrow`).
        if free < total && super::debt::raise(w, jur, (total - free.max(0.0)) * DAYS_PER_WEEK as f32) > 0.0 {
            free = w.purse(Owner::State(jur)) - crate::public::agencies_due(w, jur);
        }
        let scale = (free.max(0.0) / total).min(1.0);
        let short = scale < 0.98;
        for (i, (r, p, amount)) in dues.iter().enumerate().filter(|(_, (r, _, _))| r.jur == jur) {
            let late = i >= fresh;
            let to = payee_for(w, *p);
            let gross = amount * scale;
            let before = w.purse(Owner::State(jur));
            let net = pay_income(w, Owner::State(jur), to, gross, IncomeKind::Transfer);
            let paid = (before - w.purse(Owner::State(jur))).max(0.0);
            if paid > 0.0 {
                if let Some(s) = w.statute_mut(r.statute) { s.stats.paid_out += paid; }
                record_impact(w, to, r.statute, net);
            }
            let owed = if late { 0.0 } else { *amount };
            match books.iter_mut().find(|b| b.0 == r.statute) { Some(b) => { b.1 += owed; b.2 += paid; } None => books.push((r.statute, owed, paid)) }
            if late {
                let unpaid = (amount - paid).max(0.0);
                if unpaid > 0.0 {
                    let f = &mut w.persons[to.ix()].fiscal;
                    match f.arrears.iter_mut().find(|a| a.0 == r.statute) { Some(a) => a.1 += unpaid, None => f.arrears.push((r.statute, unpaid)) }
                }
                continue;
            }
            w.persons[to.ix()].fiscal.owed_today += amount;
            if short {
                let unpaid = (amount - paid).max(0.0);
                let carried = r.transfer(w).is_some_and(|t| t.shortfall == Shortfall::Arrears && t.period != Period::Once);
                let f = &mut w.persons[to.ix()].fiscal;
                f.short_today += unpaid;
                if carried && unpaid > 0.0 {
                    f.deferred_today += unpaid;
                    match f.arrears.iter_mut().find(|a| a.0 == r.statute) { Some(a) => a.1 += unpaid, None => f.arrears.push((r.statute, unpaid)) }
                }
            }
        }
        if short {
            super::treasury_shortfall(w, jur, total * (1.0 - scale));
            // Said when it begins and then once a fortnight while it lasts, not every morning.
            if w.law.shortfall_noted == 0 || w.day() + 1 - w.law.shortfall_noted >= 14 {
                w.law.shortfall_noted = w.day() + 1;
                let name = jur_name(w, jur);
                w.chronicle("economy", format!("The treasury of {name} could pay only {}% of what it owes in benefits.", (scale * 100.0).round() as i32));
            }
        }
    }
    for (sid, owed, paid) in books {
        // What goes unpaid in arrears is paid later: its record is what of all it has owed so far is still unpaid.
        let in_arrears = w.statute(sid).is_some_and(|s| s.clauses.iter().any(|c| matches!(c, Clause::Transfer(t) if t.shortfall == Shortfall::Arrears && t.period != Period::Once)));
        let days = w.statute(sid).and_then(|s| s.clauses.iter().find_map(|c| match c { Clause::Transfer(t) if t.period != Period::Once => Some(t.period), _ => None })).map(|p| match p { Period::Week => DAYS_PER_WEEK as f32, Period::Year => DAYS_PER_YEAR as f32, _ => 1.0 });
        if let Some(s) = w.statute_mut(sid) {
            s.stats.owed += owed;
            s.stats.transfers_paid += paid;
            if let Some(d) = days { s.stats.owed_day += UNPAID_SMOOTH * (owed / d - s.stats.owed_day); }
            if in_arrears {
                if s.stats.owed > 0.0 { s.stats.unpaid = (1.0 - s.stats.transfers_paid / s.stats.owed).clamp(0.0, 1.0); }
            } else if owed > 0.0 { s.stats.unpaid += UNPAID_SMOOTH * ((1.0 - paid / owed).clamp(0.0, 1.0) - s.stats.unpaid); }
        }
    }
}

/// How fast a statute's record of what it leaves unpaid follows each day's payments (about a week).
const UNPAID_SMOOTH: f32 = 0.25;

fn transfer_dues(w: &World, r: &Ref, out: &mut Vec<(Ref, PersonId, f32)>) {
    let Some(t) = r.transfer(w) else { return };
    for p in residents(w, r.jur) {
        if !person_truth(w, &t.who, p) { continue; }
        let amount = person_num(w, &t.amount, p, &[], 0.0);
        if amount > 0.0 && amount.is_finite() { out.push((*r, p, amount)); }
    }
}

/// The morning's transfers: daily ones every day, weekly ones on the first day of the week, yearly ones on the
/// first of the year. Arrears owed under a transfer fall due with its payments (and are owed afresh whatever of
/// them goes unpaid again).
pub(crate) fn pay_transfers(w: &mut World) {
    if w.law.index.transfers.is_empty() { return; }
    let mut dues = Vec::new();
    let mut deferred: Vec<StatuteId> = Vec::new();
    {
        let w0: &World = w;
        for r in &w0.law.index.transfers {
            let Some(t) = r.transfer(w0) else { continue };
            if !period_due(w0, t.period) { continue; }
            transfer_dues(w0, r, &mut dues);
            if t.shortfall == Shortfall::Arrears && !deferred.contains(&r.statute) { deferred.push(r.statute); }
        }
    }
    let fresh = dues.len();
    if !deferred.is_empty() {
        let refs: Vec<Ref> = w.law.index.transfers.iter().filter(|r| deferred.contains(&r.statute)).copied().collect();
        for per in w.persons.iter_mut().filter(|p| !p.fiscal.arrears.is_empty()) {
            let id = per.id;
            per.fiscal.arrears.retain(|(sid, owed)| {
                if !deferred.contains(sid) { return true; }
                if let Some(r) = refs.iter().find(|r| r.statute == *sid) { dues.push((*r, id, *owed)); }
                false
            });
        }
    }
    disburse_with_arrears(w, dues, fresh);
}

/// A one-off transfer, paid when its statute takes effect.
pub(crate) fn pay_once(w: &mut World, r: &Ref) {
    let mut dues = Vec::new();
    transfer_dues(w, r, &mut dues);
    disburse(w, dues);
}

/// Strike new coin into a treasury. This creates money (through the mint's door, so the count of coin stays true).
pub(crate) fn mint(w: &mut World, jur: JurId, amount: f32) -> f32 {
    if !positive(amount) || jur.ix() >= w.polity.jurisdictions.len() { return 0.0; }
    w.mint(Owner::State(jur), amount, Door::Mint)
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
