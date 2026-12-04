//! What a rule means to one person, in coins a day: first-order effects only,
//! read off their own record and their own remembered wishes. Anything that
//! works through other people's behaviour is left to forecasts.
//!
//! Where the direct view is blind (it says 0): what agencies, plans, zoning and
//! districts will do for or to anyone (only the chance of a job with a new
//! agency is reckoned); tariffs and sales levies borne through prices by buyers
//! (a seller's own share is reckoned); death duties (nobody plans on dying);
//! event rules waiting on events; offices, bodies, procedures, courts, rights,
//! competences, the mint and instruments.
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
    fn of(&self, p: PersonId) -> View<'a> { View { w: self.w, p, has: if p == self.p { self.has } else { None } } }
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
    let mut wanted = 0.0;
    for o in w.persons.iter().filter(|o| o.present && o.id != p && !o.wishes.is_empty()) {
        let ov = v.of(o.id);
        let sum: f32 = o.wishes.iter().filter(|x| x.action == Action::Steal && x.value > 0.0 && within(w, x.jur, jur) && ov.wish(&c.who, x) && ov.wish(&c.when, x)).map(|x| x.value).sum();
        if sum > 0.0 { wanted += sum / wish_span(w, o); }
    }
    if wanted <= 0.0 { return 0.0; }
    let h = w.person(p).household;
    let mine = w.household(h).wealth.max(0.0) / adults_in(w, h);
    let all: f32 = w.households.iter().map(|x| x.wealth.max(0.0)).sum();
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
    let mut flow = 0.0;
    let mut turn = 0usize;
    let mut granted = false;
    match what {
        Holding::Land => {
            for pc in w.parcels.iter().filter(|x| within(w, x.jur, jur)) {
                if !scope::parcel_bool(w, select, pc.id, false) { continue; }
                // Who a selector would pick cannot be known in advance; other recipients can.
                let Some((new, sale)) = property::land_recipient(w, jur, pc.id, to, &[], &mut turn) else { continue };
                if new == pc.owner { continue; }
                let value = property::parcel_value(w, pc.id);
                if pc.owner == me { flow -= value * (1.0 - comp) / adults; }
                if new == me {
                    if matches!(to, Recipient::Landless) && granted { continue; }
                    granted = true;
                    flow += (value - sale.map(|(_, x)| x).unwrap_or(0.0)) / adults;
                }
            }
        }
        Holding::Firm => {
            for f in w.firms.iter().filter(|f| f.open && binds_at(w, jur, firm_place(w, f.id))) {
                if !scope::firm_bool(w, select, f.id, false) { continue; }
                let value = property::firm_value(w, f.id);
                let mine = f.share_of(me);
                if mine > 0.0 && !matches!(to, Recipient::Auction) { flow -= mine * value * (1.0 - comp) / adults; }
                if matches!(to, Recipient::Occupants) && f.staff.contains(&p) && f.kind != FirmKind::Coop { flow += value / f.staff.len().max(1) as f32; }
            }
        }
    }
    flow / PROPERTY_HORIZON
}

/// The chance this person is among those a selector chooses, and how many it chooses.
fn chosen(v: &View, sel: &Selector, jur: JurId) -> (f32, f32) {
    let (w, p) = (v.w, v.p);
    if sel.pick == Pick::Subject { return (0.0, 1.0); }
    let pool: Vec<PersonId> = residents(w, jur).into_iter().filter(|m| v.of(*m).truth(&sel.filter, &[])).collect();
    let n = sel.n.max(1) as usize;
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
    let idle = w.persons.iter().filter(|x| x.present && x.jobs.is_empty() && x.age_on(w.day()) >= ADULT_AGE).count().max(1) as f32;
    let wage = if def.wage > 0.0 { def.wage } else { w.stats.median_wage.max(w.codex.base_wage) };
    wage * 8.0 * 5.0 / 7.0 * (def.staff as f32 / idle).min(1.0)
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
        Clause::Repeal { statutes } => {
            if depth > 0 { return 0.0; }
            // Striking a statute undoes whatever it does to them now.
            let mut flow = 0.0;
            for id in statutes {
                if *id == own { continue; }
                if let Some(t) = w.statute(*id).filter(|t| t.is_active()) {
                    flow -= t.clauses.iter().enumerate().filter(|(i, _)| t.clause_binds(*i)).map(|(_, c)| clause_flow(v, c, t.jur, t.id, depth + 1)).sum::<f32>();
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
    let with = View { w, p, has: Some((status, true)) };
    let without = View { w, p, has: Some((status, false)) };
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
        value += clause_flow(&with, c, r.jur, r.statute, 1) - clause_flow(&without, c, r.jur, r.statute, 1);
    }
    let _ = Key::Any;
    if value.is_finite() { value } else { 0.0 }
}

/// See `law::direct_impact`.
pub fn direct_impact(w: &World, p: PersonId, s: &Statute) -> f32 {
    if p.ix() >= w.persons.len() || !w.person(p).present { return 0.0; }
    let jur = resolve_jur(w, s);
    let v = View { w, p, has: None };
    let total: f32 = s.clauses.iter().enumerate().filter(|(i, _)| !s.struck.contains(&(*i as u32))).map(|(_, c)| clause_flow(&v, c, jur, s.id, 0)).sum();
    if total.is_finite() { total } else { 0.0 }
}
