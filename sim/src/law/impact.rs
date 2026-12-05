//! What a rule means to one person, in coins a day: first-order effects only,
//! read off their own record and their own remembered wishes. Anything that
//! works through other people's behaviour is left to forecasts.
//!
//! Where the direct view is blind (it says 0): what agencies, plans, zoning and
//! districts will do for or to anyone (only the chance of a job with a new
//! agency is reckoned); tariffs and sales levies borne through prices by buyers
//! (a seller's own share is reckoned); death duties (nobody plans on dying);
//! event rules waiting on events; offices, bodies, procedures, courts, rights,
//! competences, the mint and instruments; what a public debt costs later.
use super::ctx::*;
use super::index::{idx, Key, Ref};
use super::*;
use crate::decide;
use crate::expr::{eval_bool, eval_num, Value};
use crate::scope::{self, PersonScope, WishScope};

/// Days over which a one-off gain or loss of property is spread to compare it with daily flows.
const PROPERTY_HORIZON: f32 = 60.0;

/// A person as a rule would see them, optionally supposing they did (or did not) hold one particular status.
struct View<'a> {
    w: &'a World,
    p: PersonId,
    has: Option<(&'a str, bool)>,
    /// What one reading of a statute for everyone has already reckoned town-wide (`direct_impacts`).
    town: Option<&'a Town>,
}

/// The town-wide parts of a clause's reckoning, worked out once for the first person and reused for the rest
/// (`direct_impacts`): who a selector picks, what others want to steal, what land and firms a property rule moves,
/// how many are idle. Keyed by the address of the rule's part (and the jurisdiction), so nested and repealed
/// clauses are told apart.
#[derive(Default)]
struct Town {
    memo: std::cell::RefCell<std::collections::HashMap<(u8, usize, u32), Memo>>,
}
enum Memo {
    /// Everyone's remembered wish to steal, coins a day (each person's own share included), and all households' wealth.
    Shield { wanted: f32, all: f32 },
    /// A selector's pool: how many it chooses, how many are in it, and for each person their place in it (u32::MAX
    /// if not in it).
    Pool { size: f32, len: f32, rank: Vec<u32> },
    /// Land a property rule moves: (old owner, new owner, value, what the new owner pays).
    Land(Vec<(Owner, Owner, f32, f32)>),
    /// Firms a property rule takes, and what each is worth.
    Firms(Vec<(FirmId, f32)>),
    Idle(f32),
    /// What households subject to a jurisdiction have beyond their needs, all told (a forced loan's base).
    Spare(f32),
}
impl Town {
    fn get<T>(&self, key: (u8, usize, u32), make: impl FnOnce() -> Memo, read: impl FnOnce(&Memo) -> T) -> T {
        if let Some(m) = self.memo.borrow().get(&key) { return read(m); }
        let m = make();
        let out = read(&m);
        self.memo.borrow_mut().insert(key, m);
        out
    }
}
impl<'a> View<'a> {
    fn truth(&self, e: &str, extra: &[(&str, f32)]) -> bool {
        if is_everyone(e) { return true; }
        let base = PersonScope { w: self.w, pid: self.p, extra };
        match self.has { Some((status, value)) => eval_bool(e, &WithHas { base: &base, status, value }, false), None => eval_bool(e, &base, false) }
    }
    fn num(&self, e: &str, extra: &[(&str, f32)], default: f32) -> f32 {
        let base = PersonScope { w: self.w, pid: self.p, extra };
        match self.has { Some((status, value)) => eval_num(e, &WithHas { base: &base, status, value }, default), None => eval_num(e, &base, default) }
    }
    /// A levy's rate for them, with `amount` bound (None if it does not bind them).
    fn levy(&self, l: &Levy, amount: f32) -> Option<f32> {
        let base = PersonScope { w: self.w, pid: self.p, extra: &[] };
        let vars = [("amount", Value::from(amount))];
        let r = |sc: &dyn crate::expr::Scope| -> Option<f32> {
            let ls = fiscal::LevyScope { base: sc, vars: &vars };
            if !truth(&l.who, &ls) { return None; }
            let x = number(&l.rate, &ls, 0.0);
            Some(if !x.is_finite() { 0.0 } else if fiscal::in_coins(l.base) { x.max(0.0) } else { x.clamp(0.0, 1.0) })
        };
        match self.has { Some((status, value)) => r(&WithHas { base: &base, status, value }), None => r(&base) }
    }
    /// A condition replayed against a remembered act.
    fn wish(&self, e: &str, wish: &Wish) -> bool {
        if is_everyone(e) { return true; }
        let base = WishScope { w: self.w, pid: self.p, wish };
        match self.has { Some((status, value)) => eval_bool(e, &WithHas { base: &base, status, value }, false), None => eval_bool(e, &base, false) }
    }
    /// Someone else, as they are.
    fn of(&self, p: PersonId) -> View<'a> { View { w: self.w, p, has: if p == self.p { self.has } else { None }, town: self.town } }
    /// The town-wide memo, when reading for everyone as they are (never when supposing a status).
    fn memo(&self) -> Option<&'a Town> { if self.has.is_none() { self.town } else { None } }
}

/// The number of days a person's remembered wishes cover.
fn wish_span(w: &World, person: &Person) -> f32 {
    let oldest = person.wishes.iter().map(|x| x.day).min().unwrap_or(w.day());
    (w.day() - oldest + 1).max(1) as f32
}

/// Does an expression ask about this status (`has("status")`)?
fn mentions(e: &str, status: &str) -> bool {
    if e.len() < status.len() + 2 { return false; }
    let e = e.to_ascii_lowercase();
    let s = status.to_ascii_lowercase();
    e.contains(&format!("\"{s}\"")) || e.contains(&format!("'{s}'"))
}

fn clause_mentions(c: &Clause, status: &str) -> bool { super::review::exprs_of(c).iter().any(|e| mentions(e, status)) }

/// Does any rule in force turn on this status? (If none does, holding it is worth nothing in coin.)
pub(crate) fn status_matters(w: &World, status: &str) -> bool { w.active_clauses().any(|(_, _, c)| clause_mentions(c, status)) }

fn adults_in(w: &World, h: HouseholdId) -> f32 { w.adults_of(h).len().max(1) as f32 }

// ------------------------------------------------------------- per clause

/// A firm's daily take of what a levy on firms would ask of it.
fn firm_due(w: &World, l: &Levy, jur: JurId, f: &Firm) -> f32 {
    if !f.open || !binds_at(w, jur, firm_place(w, f.id)) { return 0.0; }
    let base = match l.base {
        LevyBase::Sale => f.yesterday.revenue,
        LevyBase::Payroll => f.yesterday.wages,
        LevyBase::Nuisance => f.lines.iter().map(|ln| w.codex.nuisance_of(ln.recipe) * ln.stations as f32).sum(),
        LevyBase::FirmProfit => f.avg_profit,
        _ => 0.0,
    };
    if base <= 0.0 { return 0.0; }
    fiscal::firm_levy_rate(w, l, f.id, base).unwrap_or(0.0) * base
}

/// What a levy would take from this person, coins a day.
fn levy_cost(v: &View, l: &Levy, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    let person = w.person(p);
    let h = person.household;
    let hh = w.household(h);
    let adult = w.is_adult(p);
    match l.base {
        LevyBase::Income | LevyBase::Wage | LevyBase::Profit | LevyBase::RentIncome | LevyBase::Interest => {
            if !subject(w, p, jur) { return 0.0; }
            let [wage, profit, rent, interest] = fiscal::income_record(w, p);
            let base = match l.base { LevyBase::Income => wage + profit + rent + interest, LevyBase::Wage => wage, LevyBase::Profit => profit, LevyBase::RentIncome => rent, _ => interest };
            if base <= 0.0 { return 0.0; }
            base * v.levy(l, base).unwrap_or(0.0)
        }
        LevyBase::Wealth => {
            if !adult || !subject(w, p, jur) { return 0.0; }
            let wealth = (hh.wealth / adults_in(w, h)).max(0.0);
            wealth * v.levy(l, wealth).unwrap_or(0.0) / 7.0
        }
        LevyBase::LandValue | LevyBase::BuildingValue | LevyBase::Vacancy => {
            if !adult { return 0.0; }
            let Some(head) = w.head_of(h) else { return 0.0 };
            let value: f32 = match l.base {
                LevyBase::LandValue => hh.holdings.parcels.iter().filter_map(|x| w.parcels.get(x.ix())).filter(|x| within(w, x.jur, jur)).map(|x| x.land_value.max(0.0)).sum(),
                LevyBase::BuildingValue => hh.holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing && binds_at(w, jur, b.place)).map(|b| b.value.max(0.0)).sum(),
                _ => hh.holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing && binds_at(w, jur, b.place)).flat_map(|b| b.units.iter()).filter_map(|u| w.units.get(u.ix())).filter(|u| u.tenure == Tenure::Vacant && matches!(u.kind, UnitKind::Dwelling | UnitKind::Room)).count() as f32,
            };
            if value <= 0.0 { return 0.0; }
            value * v.of(head).levy(l, value).unwrap_or(0.0) / 7.0 / adults_in(w, h)
        }
        LevyBase::Head => {
            if !adult || !subject(w, p, jur) { return 0.0; }
            let due: f32 = w.members(h).into_iter().map(|m| v.of(m).levy(l, 1.0).unwrap_or(0.0)).sum();
            due / 7.0 / adults_in(w, h)
        }
        LevyBase::Sale | LevyBase::Payroll | LevyBase::Nuisance | LevyBase::FirmProfit => {
            if !adult { return 0.0; }
            // Falls on firms: what the household's own share of each firm it owns would bear.
            let total: f32 = hh.firms.iter().filter_map(|f| w.firms.get(f.ix())).map(|f| f.share_of(Owner::Household(h)) * firm_due(w, l, jur, f)).sum();
            let per_day = if l.base == LevyBase::Nuisance { total } else { total };
            per_day / adults_in(w, h)
        }
        LevyBase::Toll => {
            let spec = super::index::PlaceSpec::parse(w, &l.place);
            let visits = person.wishes.iter().filter(|x| matches!(x.action, Action::Visit | Action::BeOutside) && spec.matches(w, x.place) && within(w, x.jur, jur)).count() as f32;
            if visits <= 0.0 { return 0.0; }
            visits / wish_span(w, person) * v.levy(l, 1.0).unwrap_or(0.0)
        }
        LevyBase::Import | LevyBase::Export | LevyBase::Inheritance => 0.0,
    }
}

/// What a transfer would pay this person (and the children they answer for), coins a day.
fn transfer_gain(v: &View, t: &Transfer, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    if !w.is_adult(p) || !subject(w, p, jur) { return 0.0; }
    let mut total = 0.0;
    if v.truth(&t.who, &[]) { total += v.num(&t.amount, &[], 0.0).max(0.0); }
    let h = w.person(p).household;
    if w.head_of(h) == Some(p) {
        for m in w.members(h) {
            if w.is_adult(m) { continue; }
            let c = v.of(m);
            if c.truth(&t.who, &[]) { total += c.num(&t.amount, &[], 0.0).max(0.0); }
        }
    }
    total / period_days(t.period)
}

/// What the person's household lately spent buying a good, coins a day, from their remembered purchases.
fn usual_spend(w: &World, p: PersonId, g: GoodId) -> (f32, f32) {
    let person = w.person(p);
    let buys: Vec<&Wish> = person.wishes.iter().filter(|x| x.action == Action::Buy && x.good == Some(g)).collect();
    if buys.is_empty() { return (0.0, 0.0); }
    let span = wish_span(w, person);
    let units: f32 = buys.iter().map(|x| x.quantity).sum::<f32>() / span;
    let spend: f32 = buys.iter().map(|x| x.price * x.quantity).sum::<f32>() / span;
    (spend, units)
}

/// The rent a household pays for its home, coins a day, and whether it leases.
fn rent_paid(w: &World, h: HouseholdId) -> f32 {
    match w.households[h.ix()].housing { Housing::Unit { unit } => match w.units.get(unit.ix()).map(|u| u.tenure) { Some(Tenure::Lease { rent, .. }) => rent, _ => 0.0 }, _ => 0.0 }
}

/// Daily interest on a household's loans as borrower and as lender.
fn interest_flows(w: &World, h: HouseholdId) -> (f32, f32) {
    let me = Owner::Household(h);
    let mut owe = 0.0;
    let mut earn = 0.0;
    for l in w.households[h.ix()].loans.iter().filter_map(|l| w.loans.get(l.ix())).filter(|l| !l.closed) {
        if l.borrower == me { owe += l.principal * l.rate; }
        if l.lender == me { earn += l.principal * l.rate; }
    }
    (owe, earn)
}

fn subsidy_gain(v: &View, s: &Subsidy, target: Priced, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    let h = w.person(p).household;
    if let Priced::Wage(skill) = target {
        // Paid to the employer of matching workers: what the household's firms would draw.
        let mut g = 0.0;
        for f in w.household(h).firms.iter().filter_map(|f| w.firms.get(f.ix())) {
            let share = f.share_of(Owner::Household(h));
            for m in f.staff.iter().filter(|m| **m != p && subject(w, **m, jur)) {
                let Some(e) = w.person(*m).job_at(f.id) else { continue };
                if skill.is_some_and(|s| s != e.skill) { continue; }
                let mv = v.of(*m);
                if mv.truth(&s.who, &[]) { g += share * e.wage * e.terms.hours_per_week() / 7.0 * mv.num(&s.fraction, &[], 0.0).clamp(0.0, 1.0); }
            }
        }
        return g / adults_in(w, h);
    }
    if !subject(w, p, jur) || !v.truth(&s.who, &[]) { return 0.0; }
    let fr = v.num(&s.fraction, &[], 0.0).clamp(0.0, 1.0);
    let spend = match target {
        Priced::Good(g) => usual_spend(w, p, g).0,
        Priced::Rent => if w.is_adult(p) { rent_paid(w, h) / adults_in(w, h) } else { 0.0 },
        Priced::Interest => if w.is_adult(p) { interest_flows(w, h).0 / adults_in(w, h) } else { 0.0 },
        Priced::Wage(_) => 0.0,
    };
    fr * spend
}

/// How far a price rule would move a price for the person it is judged on: negative if capped, positive if
/// raised to a floor, 0 if it does not bind.
fn squeeze(v: &View, r: &PriceRule, price: f32) -> f32 {
    let extra = [("price", price)];
    if !v.truth(&r.who, &extra) { return 0.0; }
    if !r.max.trim().is_empty() {
        let x = v.num(&r.max, &extra, f32::NAN);
        if x.is_finite() && price > x { return x.max(0.0) - price; }
    }
    if !r.min.trim().is_empty() {
        let x = v.num(&r.min, &extra, f32::NAN);
        if x.is_finite() && price < x { return x - price; }
    }
    0.0
}

fn price_gain(v: &View, r: &PriceRule, target: Priced, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    let person = w.person(p);
    let h = person.household;
    let adults = adults_in(w, h);
    let firms: Vec<&Firm> = w.household(h).firms.iter().filter_map(|f| w.firms.get(f.ix())).filter(|f| f.open && binds_at(w, jur, firm_place(w, f.id))).collect();
    match target {
        Priced::Wage(skill) => {
            let mut g = 0.0;
            for e in person.jobs.iter().filter(|e| !e.owner && skill.is_none_or(|s| s == e.skill)) {
                if w.firms.get(e.firm.ix()).is_some_and(|f| binds_at(w, jur, firm_place(w, f.id))) { g += squeeze(v, r, e.wage) * e.terms.hours_per_week() / 7.0; }
            }
            if w.is_adult(p) {
                for f in &firms {
                    let share = f.share_of(Owner::Household(h));
                    for m in f.staff.iter().filter(|m| **m != p) {
                        let Some(e) = w.person(*m).job_at(f.id).filter(|e| !e.owner && skill.is_none_or(|s| s == e.skill)) else { continue };
                        g -= share * squeeze(&v.of(*m), r, e.wage) * e.terms.hours_per_week() / 7.0 / adults;
                    }
                }
            }
            g
        }
        Priced::Rent => {
            if !w.is_adult(p) { return 0.0; }
            let mut g = 0.0;
            let rent = rent_paid(w, h);
            if rent > 0.0 && w.home_jur_of(h).is_some_and(|j| within(w, j, jur)) { g -= squeeze(v, r, rent) / adults; }
            for b in w.household(h).holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| binds_at(w, jur, b.place)) {
                for u in b.units.iter().filter_map(|u| w.units.get(u.ix())) {
                    let Tenure::Lease { tenant, rent, .. } = u.tenure else { continue };
                    let Some(t) = w.answerable(tenant) else { continue };
                    g += squeeze(&v.of(t), r, rent) / adults;
                }
            }
            g
        }
        Priced::Interest => {
            if !w.is_adult(p) { return 0.0; }
            let me = Owner::Household(h);
            let mut g = 0.0;
            for l in w.household(h).loans.iter().filter_map(|l| w.loans.get(l.ix())).filter(|l| !l.closed) {
                if l.borrower == me { g -= squeeze(v, r, l.rate) * l.principal / adults; }
                if l.lender == me { if let Some(b) = w.answerable(l.borrower) { g += squeeze(&v.of(b), r, l.rate) * l.principal / adults; } }
            }
            g
        }
        Priced::Good(good) => {
            let mut g = 0.0;
            // As a buyer: on what they usually buy, at what they usually pay.
            let (spend, units) = usual_spend(w, p, good);
            if units > 0.0 && subject(w, p, jur) { g -= squeeze(v, r, spend / units) * units; }
            // As a seller: on what their own firms sell, judged as for an ordinary customer.
            if w.is_adult(p) {
                let open = PriceRule { who: "true".into(), ..r.clone() };
                for f in &firms {
                    let Some(price) = f.price_of(good) else { continue };
                    g += f.share_of(Owner::Household(h)) * squeeze(v, &open, price) * f.sold_yesterday_of(good) / adults;
                }
            }
            g
        }
    }
}

/// What a duty costs the person bound by it, coins a day (a rough reckoning of time and fees).
fn duty_cost(w: &World, p: PersonId, c: &Conduct) -> f32 {
    let daily = decide::daily_scale(w, p);
    let hour = daily / 8.0;
    let person = w.person(p);
    match c.action {
        Action::PublicLabor => c.hours_per_week.max(0.0) / 7.0 * hour,
        Action::AttendSchool => hour * 0.5,
        Action::HoldJob => if person.jobs.is_empty() { 0.3 * daily } else { 0.0 },
        Action::Attend => hour / 7.0,
        Action::Practise => hour * 0.25,
        Action::Vote => hour * 0.25 / DAYS_PER_YEAR as f32,
        Action::Inform => 0.02 * daily,
        _ => 0.0,
    }
}

/// What a ban on theft keeps safe for this person, coins a day: their share - by what their household has to lose -
/// of what others have lately wanted to take. Walks everyone's wishes: for screening drafts, not per slot.
fn shielded(v: &View, c: &Conduct, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    if !w.is_adult(p) || !subject(w, p, jur) { return 0.0; }
    let wants = |o: &Person| -> f32 {
        if !o.present || o.wishes.is_empty() { return 0.0; }
        let ov = v.of(o.id);
        let sum: f32 = o.wishes.iter().filter(|x| x.action == Action::Steal && x.value > 0.0 && within(w, x.jur, jur) && ov.wish(&c.who, x) && ov.wish(&c.when, x)).map(|x| x.value).sum();
        if sum > 0.0 { sum / wish_span(w, o) } else { 0.0 }
    };
    let everyone = || {
        let wanted: f32 = w.persons.iter().map(|o| wants(o)).sum();
        Memo::Shield { wanted, all: w.households.iter().map(|x| x.wealth.max(0.0)).sum() }
    };
    let (wanted, all) = match v.memo() {
        // Everyone's, less their own.
        Some(t) => {
            let (all_wanted, all) = t.get((1, c as *const Conduct as usize, jur.0), everyone, |m| match m { Memo::Shield { wanted, all } => (*wanted, *all), _ => (0.0, 0.0) });
            ((all_wanted - wants(w.person(p))).max(0.0), all)
        }
        None => {
            let wanted: f32 = w.persons.iter().filter(|o| o.id != p).map(|o| wants(o)).sum();
            if wanted <= 0.0 { return 0.0; }
            (wanted, w.households.iter().map(|x| x.wealth.max(0.0)).sum())
        }
    };
    if wanted <= 0.0 { return 0.0; }
    let h = w.person(p).household;
    let mine = w.household(h).wealth.max(0.0) / adults_in(w, h);
    if all <= 0.0 { 0.0 } else { wanted * mine / all }
}

/// What a conduct rule costs this person, coins a day: what it stops them doing, less what it keeps others from
/// doing to them.
fn conduct_flow(v: &View, c: &Conduct, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    match c.mode {
        Mode::Forbid => {
            let person = w.person(p);
            let kept = if c.action == Action::Steal { shielded(v, c, jur) } else { 0.0 };
            if person.wishes.is_empty() { return kept; }
            let key = super::index::key_of(w, &c.when);
            let lost: f32 = person.wishes.iter().filter(|x| x.action == c.action && x.value > 0.0 && key.admits_wish(x) && within(w, x.jur, jur) && v.wish(&c.who, x) && v.wish(&c.when, x)).map(|x| x.value).sum();
            kept - lost / wish_span(w, person)
        }
        Mode::Require => {
            if !subject(w, p, jur) || !v.truth(&c.who, &[]) { return 0.0; }
            -duty_cost(w, p, c)
        }
    }
}

/// Property this person's household would gain or lose, spread over `PROPERTY_HORIZON` days.
fn property_flow(v: &View, what: Holding, select: &str, to: &Recipient, compensation: f32, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    if !w.is_adult(p) { return 0.0; }
    let h = w.person(p).household;
    let me = Owner::Household(h);
    let adults = adults_in(w, h);
    let comp = compensation.clamp(0.0, 1.0);
    // The rule's part names it among all others (the select string may be empty, and so not unique).
    let key = |tag: u8| (tag, to as *const Recipient as usize, jur.0);
    let flow = match what {
        Holding::Land => {
            // What moves, from whom to whom: the same for everyone, so worked out once where it can be.
            let moves = || {
                let mut turn = 0usize;
                let mut out = Vec::new();
                for pc in w.parcels.iter().filter(|x| within(w, x.jur, jur)) {
                    if !scope::parcel_bool(w, select, pc.id, false) { continue; }
                    // Who a selector would pick cannot be known in advance; other recipients can.
                    let Some((new, sale)) = property::land_recipient(w, jur, pc.id, to, &[], &mut turn) else { continue };
                    if new == pc.owner { continue; }
                    out.push((pc.owner, new, property::parcel_value(w, pc.id), sale.map(|(_, x)| x).unwrap_or(0.0)));
                }
                out
            };
            let mine = |list: &[(Owner, Owner, f32, f32)]| {
                let (mut flow, mut granted) = (0.0, false);
                for &(owner, new, value, sale) in list {
                    if owner == me { flow -= value * (1.0 - comp) / adults; }
                    if new == me {
                        if matches!(to, Recipient::Landless) && granted { continue; }
                        granted = true;
                        flow += (value - sale) / adults;
                    }
                }
                flow
            };
            match v.memo() {
                Some(t) => t.get(key(3), || Memo::Land(moves()), |m| match m { Memo::Land(l) => mine(l), _ => 0.0 }),
                None => mine(&moves()),
            }
        }
        Holding::Firm => {
            let taken = || w.firms.iter().filter(|f| f.open && binds_at(w, jur, firm_place(w, f.id)) && scope::firm_bool(w, select, f.id, false)).map(|f| (f.id, property::firm_value(w, f.id))).collect::<Vec<_>>();
            let mine = |list: &[(FirmId, f32)]| {
                let mut flow = 0.0;
                for &(fid, value) in list {
                    let f = &w.firms[fid.ix()];
                    let mine = f.share_of(me);
                    if mine > 0.0 && !matches!(to, Recipient::Auction) { flow -= mine * value * (1.0 - comp) / adults; }
                    if matches!(to, Recipient::Occupants) && f.staff.contains(&p) && f.kind != FirmKind::Coop { flow += value / f.staff.len().max(1) as f32; }
                }
                flow
            };
            match v.memo() {
                Some(t) => t.get(key(4), || Memo::Firms(taken()), |m| match m { Memo::Firms(l) => mine(l), _ => 0.0 }),
                None => mine(&taken()),
            }
        }
    };
    flow / PROPERTY_HORIZON
}

/// The chance this person is among those a selector chooses, and how many it chooses.
fn chosen(v: &View, sel: &Selector, jur: JurId) -> (f32, f32) {
    let (w, p) = (v.w, v.p);
    if sel.pick == Pick::Subject { return (0.0, 1.0); }
    let n = sel.n.max(1) as usize;
    if let Some(t) = v.memo() {
        // The pool and each one's place in it (by `by`, ties to the lower number), once for everyone.
        let make = || {
            let pool: Vec<PersonId> = residents(w, jur).into_iter().filter(|m| v.of(*m).truth(&sel.filter, &[])).collect();
            let size = if sel.pick == Pick::All { pool.len() } else { pool.len().min(n) } as f32;
            let mut rank = vec![u32::MAX; w.persons.len()];
            if matches!(sel.pick, Pick::Top | Pick::Bottom) {
                let mut by: Vec<(f32, PersonId)> = pool.iter().map(|m| (v.of(*m).num(&sel.by, &[], 0.0), *m)).collect();
                let top = sel.pick == Pick::Top;
                by.sort_by(|a, b| { let o = a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal); (if top { o.reverse() } else { o }).then(a.1.cmp(&b.1)) });
                for (k, (_, m)) in by.iter().enumerate() { rank[m.ix()] = k as u32; }
            } else {
                for m in &pool { rank[m.ix()] = 0; }
            }
            Memo::Pool { size, len: pool.len() as f32, rank }
        };
        return t.get((2, sel as *const Selector as usize, jur.0), make, |m| {
            let Memo::Pool { size, len, rank } = m else { return (0.0, 1.0) };
            let place = rank.get(p.ix()).copied().unwrap_or(u32::MAX);
            if place == u32::MAX { return (0.0, *size); }
            let share = match sel.pick {
                Pick::All => 1.0,
                Pick::Random => (n as f32 / len.max(1.0)).min(1.0),
                Pick::Top | Pick::Bottom => if (place as usize) < n { 1.0 } else { 0.0 },
                Pick::Subject => 0.0,
            };
            (share, *size)
        });
    }
    let pool: Vec<PersonId> = residents(w, jur).into_iter().filter(|m| v.of(*m).truth(&sel.filter, &[])).collect();
    let size = if sel.pick == Pick::All { pool.len() } else { pool.len().min(n) } as f32;
    if !pool.contains(&p) { return (0.0, size); }
    let share = match sel.pick {
        Pick::All => 1.0,
        Pick::Random => (n as f32 / pool.len() as f32).min(1.0),
        Pick::Top | Pick::Bottom => {
            let mine = v.num(&sel.by, &[], 0.0);
            let ahead = pool.iter().filter(|m| **m != p).filter(|m| {
                let x = v.of(**m).num(&sel.by, &[], 0.0);
                if sel.pick == Pick::Top { x > mine || (x == mine && **m < p) } else { x < mine || (x == mine && **m < p) }
            }).count();
            if ahead < n { 1.0 } else { 0.0 }
        }
        Pick::Subject => 0.0,
    };
    (share, size)
}

fn purse_share(v: &View, purse: &Purse, jur: JurId) -> (f32, f32) {
    match purse {
        Purse::Treasury | Purse::Subject => (0.0, 1.0),
        Purse::People(sel) => chosen(v, sel, jur),
        Purse::Holder { office } => {
            let holds = v.w.polity.office_by_name(jur, office).map(|o| v.w.polity.office(o).holder == Some(crate::polity::Actor::Person(v.p))).unwrap_or(false);
            (if holds { 1.0 } else { 0.0 }, 1.0)
        }
    }
}

/// What a scheduled event rule would bring this person, coins a day.
fn event_flow(v: &View, e: &EventRule, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    let days = match &e.trigger { Trigger::Schedule { period, .. } => period_days(*period), Trigger::Event { .. } => return 0.0 };
    if !is_everyone(&e.condition) && !scope::town_bool(w, &e.condition, None, false) { return 0.0; }
    let mut flow = 0.0;
    for eff in &e.effects {
        match eff {
            Effect::Pay { from, to, amount } => {
                let (pays, payers) = purse_share(v, from, jur);
                let (gets, payees) = purse_share(v, to, jur);
                let x = v.num(amount, &[], 0.0).max(0.0);
                if pays > 0.0 {
                    let owed = x * if matches!(to, Purse::Treasury) { 1.0 } else { payees };
                    flow -= pays * owed.min(w.hh_of(p).money.max(0.0));
                }
                if gets > 0.0 { flow += gets * x * if matches!(from, Purse::Treasury) { 1.0 } else { payers }; }
            }
            Effect::Punish { whom, sanction, .. } => {
                let (share, _) = chosen(v, whom, jur);
                if share > 0.0 { flow -= share * decide::sanction_cost(w, p, sanction, v.num(&sanction.fine, &[], 0.0).max(0.0)); }
            }
            Effect::Give { whom, good, quantity } => {
                let (share, _) = chosen(v, whom, jur);
                if share > 0.0 { if let Some(g) = w.codex.good_named(good) { flow += share * v.num(quantity, &[], 0.0).max(0.0) * crate::economy::market_price(w, g); } }
            }
            Effect::MoveProperty { what, select, to, compensation } => flow += property_flow(v, *what, select, to, *compensation, jur) * days,
            Effect::SetStatus { .. } | Effect::Seat { .. } | Effect::SwapHomes { .. } => {}
        }
    }
    flow / days
}

/// The chance of a job with an agency this clause founds, for someone without one, times what it would pay a day.
fn jobs_gain(v: &View, c: &Clause, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    let Some(def) = enact::agency_of_clause(w, c, jur) else { return 0.0 };
    if def.staff == 0 || !w.is_adult(p) || !w.person(p).jobs.is_empty() || !subject(w, p, jur) || !v.truth(&def.eligibility, &[]) { return 0.0; }
    let count = || w.persons.iter().filter(|x| x.present && x.jobs.is_empty() && x.age_on(w.day()) >= ADULT_AGE).count().max(1) as f32;
    let idle = match v.memo() { Some(t) => t.get((5, 0, 0), || Memo::Idle(count()), |m| match m { Memo::Idle(n) => *n, _ => 1.0 }), None => count() };
    let wage = if def.wage > 0.0 { def.wage } else { w.stats.median_wage.max(w.codex.base_wage) };
    wage * 8.0 * 5.0 / 7.0 * (def.staff as f32 / idle).min(1.0)
}

/// How many adults are subject to a jurisdiction.
fn subjects(w: &World, jur: JurId) -> f32 { residents(w, jur).into_iter().filter(|p| w.is_adult(*p)).count() as f32 }

/// What a household has beyond its needs (what a forced loan reaches).
fn spare_of(w: &World, h: HouseholdId) -> f32 {
    let hh = &w.households[h.ix()];
    (hh.money - 2.0 * decide::cushion(w, hh)).max(0.0)
}

/// Borrowing, to one person: while the treasury is failing to pay transfers, what it lets be paid of theirs (for as
/// long as the borrowing lasts, set against how short the treasury runs); and if the loan is forced, what lending
/// against their will costs them (the return later is worth less to them than the coin now). What the debt costs
/// later falls on whoever pays the treasury's way then: not a first-order flow.
fn borrow_flow(v: &View, b: &Borrowing, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    if !w.is_adult(p) || !subject(w, p, jur) { return 0.0; }
    let mut flow = 0.0;
    let term = b.term_weeks.max(1.0) * DAYS_PER_WEEK as f32;
    if b.on_shortfall {
        let j = w.polity.jur(jur);
        let short = if j.books.is_empty() { j.shortfall_today } else { j.books.iter().map(|d| d[2]).sum::<f32>() / j.books.len() as f32 };
        if short > 0.0 {
            let risk = super::debt::default_risk(w, jur, None, 0.0);
            let cover = (b.limit.max(0.0) * (1.0 - risk) / term / short).min(1.0);
            for s in w.statutes.iter().filter(|s| s.is_active() && s.jur == jur && s.stats.unpaid > 0.0) {
                for (i, c) in s.clauses.iter().enumerate() {
                    if let Clause::Transfer(t) = c { if s.clause_binds(i) { flow += transfer_gain(v, t, jur) * s.stats.unpaid.clamp(0.0, 1.0) * cover; } }
                }
            }
            // What it borrows is owed back later with its interest, by the treasury and so by those who pay its
            // way: their share (one adult's), weighed now as they weigh a sum later (`decide::lending_value`: the
            // impatient care less for what falls due later).
            let used = cover * short;
            let adults = match v.memo() { Some(t) => t.get((10, 0, jur.0), || Memo::Spare(subjects(w, jur)), |m| match m { Memo::Spare(n) => *n, _ => 1.0 }), None => subjects(w, jur) };
            let later = decide::lending_value(w, p, b.rate, 0.0, 0.0, term);
            flow -= used / adults.max(1.0) * later;
        }
    }
    if b.compulsory && b.lenders.contains(&Lender::Residents) {
        let h = w.person(p).household;
        if w.head_of(h) == Some(p) {
            let total = || w.households.iter().filter(|x| !x.members.is_empty() && w.head_of(x.id).is_some_and(|q| subject(w, q, jur))).map(|x| spare_of(w, x.id)).sum::<f32>();
            let all = match v.memo() { Some(t) => t.get((9, 0, jur.0), || Memo::Spare(total()), |m| match m { Memo::Spare(n) => *n, _ => 0.0 }), None => total() };
            if all > 0.0 {
                let forced = spare_of(w, h) * (b.limit / all).min(1.0);
                let risk = super::debt::default_risk(w, jur, Some(p), 0.0);
                let worth = decide::lending_value(w, p, b.rate, risk, super::debt::loss_if_default(b.on_default), term);
                flow -= forced * (1.0 - worth).max(0.0) / term;
            }
        }
    }
    flow
}

/// The first-order flow of one clause to one person, coins a day.
fn clause_flow(v: &View, c: &Clause, jur: JurId, own: StatuteId, depth: u8) -> f32 {
    let w = v.w;
    match c {
        Clause::Levy(l) => -levy_cost(v, l, jur),
        Clause::Transfer(t) => transfer_gain(v, t, jur),
        Clause::Subsidy(s) => resolve_priced(&w.codex, &s.target, &s.skill).map(|t| subsidy_gain(v, s, t, jur)).unwrap_or(0.0),
        Clause::Price(r) => resolve_priced(&w.codex, &r.target, &r.skill).map(|t| price_gain(v, r, t, jur)).unwrap_or(0.0),
        Clause::Conduct(c) => conduct_flow(v, c, jur),
        Clause::Property(pt) => property_flow(v, pt.what, &pt.select, &pt.to, pt.compensation, jur),
        Clause::Event(e) => event_flow(v, e, jur),
        Clause::Agency(_) | Clause::PublicWorks(_) | Clause::Unit(_) | Clause::Clerks { .. } => jobs_gain(v, c, jur),
        Clause::Borrow(b) => borrow_flow(v, b, jur),
        Clause::Repeal { statutes } | Clause::Suspend { statutes, .. } => {
            if depth > 0 { return 0.0; }
            // Striking (or suspending) a statute undoes whatever it does to them now.
            let mut flow = 0.0;
            for id in statutes {
                if *id == own { continue; }
                if let Some(t) = w.statute(*id).filter(|t| t.is_active()) {
                    flow -= t.clauses.iter().enumerate().filter(|(i, _)| t.clause_binds(*i)).map(|(_, c)| clause_flow(v, c, t.jur, t.id, depth + 1) * kept(c, t)).sum::<f32>();
                }
            }
            flow
        }
        _ => 0.0,
    }
}

/// See `law::status_value`.
pub fn status_value(w: &World, p: PersonId, status: &str) -> f32 {
    if p.ix() >= w.persons.len() || status.trim().is_empty() { return 0.0; }
    let status = status.trim();
    let ix = idx(w);
    let with = View { w, p, has: Some((status, true)), town: None };
    let without = View { w, p, has: Some((status, false)), town: None };
    let mut value = 0.0;
    let person = w.person(p);
    if !person.wishes.is_empty() {
        let turning: Vec<Ref> = ix.all_forbid().filter(|f| f.r.conduct(w).map(|c| mentions(&c.who, status) || mentions(&c.when, status)).unwrap_or(false)).map(|f| f.r).collect();
        if !turning.is_empty() {
            let mut total = 0.0;
            for wish in person.wishes.iter().filter(|x| x.value > 0.0) {
                let refs = ix.forbid(wish.action);
                if !refs.iter().any(|f| turning.contains(&f.r)) { continue; }
                let barred = |v: &View| refs.iter().any(|f| f.key.admits_wish(wish) && within(w, wish.jur, f.r.jur) && f.r.conduct(w).map(|c| v.wish(&c.who, wish) && v.wish(&c.when, wish)).unwrap_or(false));
                total += wish.value * (barred(&without) as i32 - barred(&with) as i32) as f32;
            }
            value += total / wish_span(w, person);
        }
    }
    let others: Vec<Ref> = ix.all_require().copied().chain(ix.all_levies().map(|l| l.r)).chain(ix.transfers.iter().copied()).chain(ix.subsidies.iter().map(|(_, r)| *r)).chain(ix.prices.iter().map(|(_, r)| *r)).collect();
    for r in others {
        let Some(c) = r.get(w) else { continue };
        if !clause_mentions(c, status) { continue; }
        let k = w.statute(r.statute).map(|s| kept(c, s)).unwrap_or(1.0);
        value += k * (clause_flow(&with, c, r.jur, r.statute, 1) - clause_flow(&without, c, r.jur, r.statute, 1));
    }
    let _ = Key::Any;
    if value.is_finite() { value } else { 0.0 }
}

/// What of a clause's first-order flow will in fact be paid: a transfer only the share the treasury can be
/// expected to pay (`StatuteStats::unpaid`), everything else in full.
fn kept(c: &Clause, s: &Statute) -> f32 { if matches!(c, Clause::Transfer(_)) { 1.0 - s.stats.unpaid.clamp(0.0, 1.0) } else { 1.0 } }

/// See `law::direct_impact`.
pub fn direct_impact(w: &World, p: PersonId, s: &Statute) -> f32 {
    if p.ix() >= w.persons.len() || !w.person(p).present { return 0.0; }
    let jur = resolve_jur(w, s);
    let v = View { w, p, has: None, town: None };
    let pool = pool_of(w, s, jur);
    let total: f32 = s.clauses.iter().enumerate().filter(|(i, _)| !s.struck.contains(&(*i as u32))).map(|(_, c)| clause_flow(&v, c, jur, s.id, 0) * kept(c, s)).sum::<f32>() + pool_flow(&v, pool.as_ref(), jur);
    if total.is_finite() { total } else { 0.0 }
}

/// What a statute does to the share of their due that the other transfers of its jurisdiction are paid, while the
/// treasury pays them pro rata: `before` and `after` it (or, for one in force, without it and with it), and which
/// statutes' payments that share governs.
struct Pool { before: f32, after: f32, others: Vec<StatuteId> }

/// Transfers paid out of the same treasury share what it has for them pro rata when it is short (`disburse`): a
/// statute that adds to what they are owed, or to what it has, or strikes one of them, moves what each of the
/// others is paid. What it has for them is what they are paid now and whatever room the treasury has beyond that
/// (`law::headroom`); what they are owed, each one's claim lately (`StatuteStats::owed_day`). For a bill: what it
/// promises (sampled as the treasury's clerks would), what its levies would raise and its borrowing allow, less the
/// claims and revenue of the statutes it strikes. For a statute in force: the same without it. None when it moves
/// nothing (no shortfall now or after, or no other transfer to share with).
fn pool_of(w: &World, s: &Statute, jur: JurId) -> Option<Pool> {
    let pays = |x: &Statute| x.clauses.iter().enumerate().any(|(i, c)| x.clause_binds(i) && matches!(c, Clause::Transfer(t) if t.period != Period::Once));
    let all: Vec<&Statute> = w.statutes.iter().filter(|x| x.is_active() && x.jur == jur && pays(x)).collect();
    if all.is_empty() { return None; }
    let binds = |i: usize| !s.struck.contains(&(i as u32));
    let struck: Vec<StatuteId> = if s.is_active() { Vec::new() } else {
        s.clauses.iter().enumerate().filter(|(i, _)| binds(*i)).filter_map(|(_, c)| match c { Clause::Repeal { statutes } => Some(statutes.clone()), _ => None }).flatten().filter(|id| *id != s.id).collect()
    };
    let others: Vec<StatuteId> = all.iter().map(|x| x.id).filter(|id| *id != s.id && !struck.contains(id)).collect();
    if others.is_empty() { return None; }
    let owed: f32 = all.iter().map(|x| x.stats.owed_day.max(0.0)).sum();
    let paid: f32 = all.iter().map(|x| x.stats.owed_day.max(0.0) * (1.0 - x.stats.unpaid.clamp(0.0, 1.0))).sum();
    let has = paid + super::headroom(w, jur).max(0.0);
    let share = |has: f32, owed: f32| if owed > 0.0 { (has / owed).clamp(0.0, 1.0) } else { 1.0 };
    let day = w.day();
    let revenue = |x: &Statute| x.stats.revenue / (day - x.enacted_day.unwrap_or(day)).max(DAYS_PER_WEEK as i32) as f32;
    let now = share(has, owed);
    let (before, after) = if s.is_active() {
        // Without it: its claim gone, and what its levies bring in.
        (share(has - revenue(s), owed - s.stats.owed_day.max(0.0)), now)
    } else {
        let gone: Vec<&Statute> = all.iter().copied().filter(|x| struck.contains(&x.id)).collect();
        let transfers: Vec<&Transfer> = s.clauses.iter().enumerate().filter(|(i, _)| binds(*i)).filter_map(|(_, c)| match c { Clause::Transfer(t) if t.period != Period::Once => Some(t), _ => None }).collect();
        let levies: Vec<&Levy> = s.clauses.iter().enumerate().filter(|(i, _)| binds(*i)).filter_map(|(_, c)| match c { Clause::Levy(l) => Some(l), _ => None }).collect();
        let (sample, scale) = if transfers.is_empty() && levies.is_empty() { (Vec::new(), 0.0) } else { books_sample(w, jur) };
        let promised = promised_of(w, &transfers, &sample, scale);
        let raised = if levies.is_empty() { 0.0 } else { levies_ask(w, jur, &sample, scale, &levies) * yield_factor(w, jur, &sample, scale) };
        let credit: f32 = s.clauses.iter().enumerate().filter(|(i, _)| binds(*i)).filter_map(|(_, c)| match c { Clause::Borrow(b) => Some(super::debt::credit_of(w, jur, b)), _ => None }).sum();
        let less_owed: f32 = gone.iter().map(|x| x.stats.owed_day.max(0.0)).sum();
        let less_has: f32 = gone.iter().map(|x| revenue(x)).sum();
        (now, share(has + raised + credit - less_has, owed + promised - less_owed))
    };
    if (after - before).abs() < 1e-3 { return None; }
    Some(Pool { before, after, others })
}

/// What a statute's move of the pro rata share (`pool_of`) means to one person: their due from the others, by how
/// much more or less of it is paid.
fn pool_flow(v: &View, pool: Option<&Pool>, jur: JurId) -> f32 {
    let Some(pool) = pool else { return 0.0 };
    let w = v.w;
    let mut due = 0.0;
    for id in &pool.others {
        let Some(x) = w.statute(*id) else { continue };
        for (i, c) in x.clauses.iter().enumerate() {
            if let Clause::Transfer(t) = c { if t.period != Period::Once && x.clause_binds(i) { due += transfer_gain(v, t, jur); } }
        }
    }
    due * (pool.after - pool.before)
}

/// What the transfers promise a day to those `sample` stands for (each standing for `scale`).
fn promised_of(w: &World, transfers: &[&Transfer], sample: &[PersonId], scale: f32) -> f32 {
    let mut promised = 0.0f32;
    for &p in sample {
        for t in transfers {
            if person_truth(w, &t.who, p) { promised += person_num(w, &t.amount, p, &[], 0.0).max(0.0) / period_days(t.period); }
        }
    }
    promised * scale
}

/// People a treasury's clerks would look at to reckon a statute's yield and its cost.
const BOOKS_SAMPLE: usize = 200;

/// A sample of those subject to `jur` (every so many in id order), and how many each stands for.
fn books_sample(w: &World, jur: JurId) -> (Vec<PersonId>, f32) {
    let people = residents(w, jur);
    if people.is_empty() { return (people, 0.0); }
    let step = (people.len() / BOOKS_SAMPLE).max(1);
    let scale = people.len() as f32 / people.len().div_ceil(step) as f32;
    (people.into_iter().step_by(step).collect(), scale)
}

/// What levies would ask a day of those sampled (scaled up to everyone), on their present records: what is levied
/// on what people own no more than they have in hand to pay a week's due from.
fn levies_ask(w: &World, jur: JurId, sample: &[PersonId], scale: f32, levies: &[&Levy]) -> f32 {
    if levies.is_empty() { return 0.0; }
    let town = Town::default();
    let mut asked = 0.0;
    for &p in sample {
        let v = View { w, p, has: None, town: Some(&town) };
        let hh = w.household(w.person(p).household);
        let cash = (hh.money.max(0.0) / adults_in(w, hh.id)) / DAYS_PER_WEEK as f32;
        let earns = super::fiscal::books_income(w, p);
        for l in levies {
            // Income levies on what people earn now (`law::taxable_income`); the rest as they would bear them.
            let due = match l.base {
                LevyBase::Income | LevyBase::Wage | LevyBase::Profit | LevyBase::RentIncome | LevyBase::Interest => {
                    if !subject(w, p, jur) { 0.0 } else {
                        let [wage, profit, rent, interest] = earns;
                        let base = match l.base { LevyBase::Income => wage + profit + rent + interest, LevyBase::Wage => wage, LevyBase::Profit => profit, LevyBase::RentIncome => rent, _ => interest };
                        if base > 0.0 { base * super::fiscal::levy_rate(w, l, p, base).unwrap_or(0.0) } else { 0.0 }
                    }
                }
                _ => levy_cost(&v, l, jur),
            };
            asked += if matches!(l.base, LevyBase::Wealth | LevyBase::LandValue | LevyBase::BuildingValue | LevyBase::Head) { due.min(cash) } else { due };
        }
    }
    asked * scale
}

/// What the treasury of `jur` has lately been paid of what the levies in force ask, as its books show (0.05..=1).
/// Where none is in force, or its books have no day in them yet, what the jurisdiction it lies in finds (0.8 at the
/// top, before any record).
fn yield_factor(w: &World, jur: JurId, sample: &[PersonId], scale: f32) -> f32 {
    let levies: Vec<&Levy> = w.statutes.iter().filter(|s| s.is_active() && s.jur == jur)
        .flat_map(|s| s.clauses.iter().enumerate().filter(|(i, _)| s.clause_binds(*i)).filter_map(|(_, c)| match c { Clause::Levy(l) => Some(l), _ => None })).collect();
    let unrecorded = w.polity.jurisdictions.get(jur.ix()).is_none_or(|j| j.books.is_empty());
    if levies.is_empty() || unrecorded {
        return match w.polity.jurisdictions.get(jur.ix()).and_then(|j| j.parent) { Some(up) if up != jur => levy_yield_factor(w, up), _ => 0.8 };
    }
    let asked = levies_ask(w, jur, sample, scale, &levies);
    if !(asked > 0.0) { return 0.8; }
    (super::takings(w, jur) / asked).clamp(0.05, 1.0)
}

/// See `law::levy_yield_factor`.
pub fn levy_yield_factor(w: &World, jur: JurId) -> f32 {
    let (sample, scale) = books_sample(w, jur);
    yield_factor(w, jur, &sample, scale)
}

/// See `law::expected_unpaid`.
pub fn expected_unpaid(w: &World, s: &Statute) -> f32 {
    let jur = resolve_jur(w, s);
    let binds = |i: usize| !s.struck.contains(&(i as u32));
    let transfers: Vec<&Transfer> = s.clauses.iter().enumerate().filter(|(i, _)| binds(*i)).filter_map(|(_, c)| match c { Clause::Transfer(t) if t.period != Period::Once => Some(t), _ => None }).collect();
    if transfers.is_empty() { return 0.0; }
    let levies: Vec<&Levy> = s.clauses.iter().enumerate().filter(|(i, _)| binds(*i)).filter_map(|(_, c)| match c { Clause::Levy(l) => Some(l), _ => None }).collect();
    let (sample, scale) = books_sample(w, jur);
    if sample.is_empty() { return 0.0; }
    let promised = promised_of(w, &transfers, &sample, scale);
    if !(promised > 0.0) { return 0.0; }
    // Its own levies would bring in what they ask in the measure that those in force do.
    let raised = if levies.is_empty() { 0.0 } else { levies_ask(w, jur, &sample, scale, &levies) * yield_factor(w, jur, &sample, scale) };
    // What the statutes it strikes now cost the treasury (what they owe, paid or not, less what they bring in) is
    // freed for it.
    let day = w.day();
    let freed: f32 = s.clauses.iter().filter_map(|c| match c { Clause::Repeal { statutes } => Some(statutes), _ => None }).flatten()
        .filter_map(|id| w.statute(*id)).filter(|o| o.is_active() && o.id != s.id)
        .map(|o| (o.stats.owed - o.stats.revenue) / (day - o.enacted_day.unwrap_or(day)).max(1) as f32).sum();
    // Borrowing it allows itself is room as the treasury's own is (prudently: `law::headroom`).
    let credit: f32 = s.clauses.iter().enumerate().filter(|(i, _)| binds(*i)).filter_map(|(_, c)| match c { Clause::Borrow(b) => Some(super::debt::credit_of(w, jur, b)), _ => None }).sum();
    let avail = super::headroom(w, jur) + freed + raised + credit;
    1.0 - (avail / promised).clamp(0.0, 1.0)
}

/// See `law::direct_impacts`.
pub fn direct_impacts(w: &World, s: &Statute) -> Vec<f32> { direct_impacts_of(w, s, w.persons.iter().map(|p| p.id)) }

/// See `law::direct_impacts_of`.
pub fn direct_impacts_of(w: &World, s: &Statute, who: impl IntoIterator<Item = PersonId>) -> Vec<f32> {
    let jur = resolve_jur(w, s);
    let town = Town::default();
    let pool = pool_of(w, s, jur);
    who.into_iter().map(|p| {
        if !w.persons.get(p.ix()).is_some_and(|x| x.present) { return 0.0; }
        let v = View { w, p, has: None, town: Some(&town) };
        let total: f32 = s.clauses.iter().enumerate().filter(|(i, _)| !s.struck.contains(&(*i as u32))).map(|(_, c)| clause_flow(&v, c, jur, s.id, 0) * kept(c, s)).sum::<f32>() + pool_flow(&v, pool.as_ref(), jur);
        if total.is_finite() { total } else { 0.0 }
    }).collect()
}
