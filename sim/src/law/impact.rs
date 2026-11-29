//! What a rule means to one person, in coins a day: first-order effects
//! only, read off their own record and their own remembered wishes. Anything
//! that works through other people's behaviour is left to forecasts.
use super::ctx::*;
use super::index::idx;
use super::*;
use crate::decide;
use crate::expr::{eval_bool, eval_num};
use crate::scope::{self, PersonScope, WishScope};

/// Days over which a one-off gain or loss of property is spread to compare it with daily flows.
const PROPERTY_HORIZON: f32 = 60.0;

/// A person as a rule would see them, optionally supposing they did (or did
/// not) hold one particular status.
struct View<'a> {
    w: &'a World,
    p: PersonId,
    has: Option<(&'a str, bool)>,
}
impl<'a> View<'a> {
    fn truth(&self, e: &str, extra: &[(&str, f32)]) -> bool {
        if is_everyone(e) { return true; }
        let base = PersonScope { w: self.w, pid: self.p, extra };
        match self.has {
            Some((status, value)) => eval_bool(e, &WithHas { base: &base, status, value }, false),
            None => eval_bool(e, &base, false),
        }
    }
    fn num(&self, e: &str, extra: &[(&str, f32)], default: f32) -> f32 {
        let base = PersonScope { w: self.w, pid: self.p, extra };
        match self.has {
            Some((status, value)) => eval_num(e, &WithHas { base: &base, status, value }, default),
            None => eval_num(e, &base, default),
        }
    }
    /// A condition replayed against a remembered act.
    fn wish(&self, e: &str, wish: &Wish) -> bool {
        if is_everyone(e) { return true; }
        let base = WishScope { w: self.w, pid: self.p, wish };
        match self.has {
            Some((status, value)) => eval_bool(e, &WithHas { base: &base, status, value }, false),
            None => eval_bool(e, &base, false),
        }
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

fn clause_mentions(c: &Clause, status: &str) -> bool {
    match c {
        Clause::Conduct(c) => mentions(&c.who, status) || mentions(&c.when, status),
        Clause::Levy(l) => mentions(&l.who, status) || mentions(&l.rate, status),
        Clause::Transfer(t) => mentions(&t.who, status) || mentions(&t.amount, status),
        Clause::Subsidy(s) => mentions(&s.who, status) || mentions(&s.fraction, status),
        Clause::Price(p) => mentions(&p.who, status) || mentions(&p.min, status) || mentions(&p.max, status),
        _ => false,
    }
}

/// Does any rule in force turn on this status? (If none does, holding it is worth nothing in coin.)
pub(crate) fn status_matters(w: &World, status: &str) -> bool { w.active_clauses().any(|(_, _, c)| clause_mentions(c, status)) }

// ------------------------------------------------------------- per clause

/// What a levy would take from this person, coins a day.
fn levy_cost(v: &View, l: &Levy, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    let person = w.person(p);
    let h = person.household;
    match l.base {
        LevyBase::Income | LevyBase::Wage | LevyBase::Profit | LevyBase::RentIncome => {
            if !subject_to(w, p, jur) { return 0.0; }
            let (wage, profit, rent) = fiscal::income_record(w, p);
            let base = match l.base { LevyBase::Income => wage + profit + rent, LevyBase::Wage => wage, LevyBase::Profit => profit, _ => rent };
            if base <= 0.0 { return 0.0; }
            let extra = [("amount", base)];
            if !v.truth(&l.who, &extra) { return 0.0; }
            base * v.num(&l.rate, &extra, 0.0).clamp(0.0, 1.0)
        }
        LevyBase::Wealth => {
            if !w.is_adult(p) || !subject_to(w, p, jur) { return 0.0; }
            let wealth = (w.household(h).wealth / w.adults_of(h).len().max(1) as f32).max(0.0);
            let extra = [("amount", wealth)];
            if !v.truth(&l.who, &extra) { return 0.0; }
            wealth * v.num(&l.rate, &extra, 0.0).clamp(0.0, 1.0) / 7.0
        }
        LevyBase::Property => {
            if !w.is_adult(p) { return 0.0; }
            let Some(head) = w.head_of(h) else { return 0.0 };
            let value: f32 = w.places.iter().filter(|pl| pl.owner == Owner::Household(h) && within(w, pl.ward, jur)).map(|pl| pl.value).sum();
            if value <= 0.0 { return 0.0; }
            let extra = [("amount", value)];
            let hv = v.of(head);
            if !hv.truth(&l.who, &extra) { return 0.0; }
            value * hv.num(&l.rate, &extra, 0.0).clamp(0.0, 1.0) / 7.0 / w.adults_of(h).len().max(1) as f32
        }
        LevyBase::Head => {
            if !w.is_adult(p) || !subject_to(w, p, jur) { return 0.0; }
            let extra = [("amount", 1.0)];
            let due: f32 = w.members(h).into_iter().map(|m| { let mv = v.of(m); if mv.truth(&l.who, &extra) { mv.num(&l.rate, &extra, 0.0).max(0.0) } else { 0.0 } }).sum();
            due / 7.0 / w.adults_of(h).len().max(1) as f32
        }
        LevyBase::Sale => {
            // Falls on the seller: counted for someone who owns and runs the firm.
            let Some(j) = person.job.as_ref().filter(|j| j.owner) else { return 0.0 };
            let Some(f) = w.firms.get(j.firm.ix()) else { return 0.0 };
            let Some(good) = fiscal::firm_good(f) else { return 0.0 };
            if f.manager != Some(p) || !binds_at(w, jur, f.place) { return 0.0; }
            fiscal::sale_rate(w, l, f, good, 1.0).unwrap_or(0.0) * f.avg_sales.max(0.0) * f.sell_price.max(0.0)
        }
        // Borne through prices and by heirs: not a first-order daily cost to anyone.
        LevyBase::Import | LevyBase::Export | LevyBase::Inheritance => 0.0,
    }
}

/// What a transfer would pay this person (and the children they answer for), coins a day.
fn transfer_gain(v: &View, t: &Transfer, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    if !w.is_adult(p) || !subject_to(w, p, jur) { return 0.0; }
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

/// What a person usually spends on something, coins a day, from their remembered purchases and their record.
fn usual_spend(w: &World, p: PersonId, target: Priced) -> f32 {
    let person = w.person(p);
    let h = w.household(person.household);
    let adults = w.adults_of(h.id).len().max(1) as f32;
    let adult = w.is_adult(p);
    match target {
        Priced::Food | Priced::Wood | Priced::Wares | Priced::Ale => {
            let buys: Vec<&Wish> = person.wishes.iter().filter(|x| x.action == Action::Buy).collect();
            if buys.is_empty() {
                // No memory to go on: an adult eats about a unit of food a day.
                return if target == Priced::Food && adult { w.stats.price[Good::Food as usize] } else { 0.0 };
            }
            buys.iter().filter(|x| x.good.map(Priced::of_good) == Some(target)).map(|x| x.price * x.quantity).sum::<f32>() / wish_span(w, person)
        }
        Priced::Rent => match h.home.map(|hm| w.place(hm)) {
            Some(pl) if adult && pl.tenant == Some(h.id) => pl.rent / adults,
            _ => 0.0,
        },
        Priced::Education => {
            if !adult { return 0.0; }
            w.members(h.id).into_iter().filter(|m| w.person(*m).enrolled).count() as f32 * w.stats.school_price / adults
        }
        Priced::Healthcare => w.stats.clinic_price * ((100.0 - person.needs.health) / 100.0).clamp(0.0, 1.0) * 0.1,
        Priced::Wage => 0.0,
    }
}

fn subsidy_gain(v: &View, s: &Subsidy, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    if s.target == Priced::Wage {
        // Paid to the employer of matching workers.
        let Some(j) = w.person(p).job.as_ref().filter(|j| j.owner) else { return 0.0 };
        let Some(f) = w.firms.get(j.firm.ix()) else { return 0.0 };
        return f.workers.iter().filter(|m| **m != p && subject_to(w, **m, jur)).map(|m| {
            let mv = v.of(*m);
            let wage = w.person(*m).job.as_ref().map(|j| j.wage).unwrap_or(0.0);
            if mv.truth(&s.who, &[]) { wage * mv.num(&s.fraction, &[], 0.0).clamp(0.0, 1.0) } else { 0.0 }
        }).sum();
    }
    if !subject_to(w, p, jur) || !v.truth(&s.who, &[]) { return 0.0; }
    v.num(&s.fraction, &[], 0.0).clamp(0.0, 1.0) * usual_spend(w, p, s.target)
}

/// How far a price rule would move a price for the person it is judged on:
/// negative if capped, positive if raised to a floor, 0 if it does not bind.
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

fn price_gain(v: &View, r: &PriceRule, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    let person = w.person(p);
    let h = person.household;
    let adults = w.adults_of(h).len().max(1) as f32;
    let owned_firm = person.job.as_ref().filter(|j| j.owner).and_then(|j| w.firms.get(j.firm.ix())).filter(|f| f.manager == Some(p) && binds_at(w, jur, f.place));
    match r.target {
        Priced::Wage => {
            let mut g = 0.0;
            if let Some(j) = person.job.as_ref().filter(|j| !j.owner) {
                if w.firms.get(j.firm.ix()).map(|f| binds_at(w, jur, f.place)).unwrap_or(false) { g += squeeze(v, r, j.wage); }
            }
            if let Some(f) = owned_firm {
                for m in f.workers.iter().filter(|m| **m != p) {
                    if let Some(j) = w.person(*m).job.as_ref().filter(|j| !j.owner) { g -= squeeze(&v.of(*m), r, j.wage); }
                }
            }
            g
        }
        Priced::Rent => {
            if !w.is_adult(p) { return 0.0; }
            let mut g = 0.0;
            if let Some(pl) = w.household(h).home.map(|hm| w.place(hm)).filter(|pl| pl.tenant == Some(h) && within(w, pl.ward, jur)) {
                g -= squeeze(v, r, pl.rent) / adults;
            }
            for pl in w.places.iter().filter(|pl| pl.owner == Owner::Household(h) && pl.kind == PlaceKind::Home && within(w, pl.ward, jur)) {
                let Some(tenant) = pl.tenant.and_then(|t| w.head_of(t)) else { continue };
                g += squeeze(&v.of(tenant), r, pl.rent) / adults;
            }
            g
        }
        target => {
            let mut g = 0.0;
            // As a buyer: on what they usually buy, at what they usually pay.
            let good_price = match target {
                Priced::Food => w.stats.price[Good::Food as usize],
                Priced::Wood => w.stats.price[Good::Wood as usize],
                Priced::Wares => w.stats.price[Good::Wares as usize],
                Priced::Ale => w.stats.price[Good::Ale as usize],
                Priced::Healthcare => w.stats.clinic_price,
                _ => w.stats.school_price,
            };
            if good_price > 0.0 && subject_to(w, p, jur) {
                let units = usual_spend(w, p, target) / good_price;
                g -= squeeze(v, r, good_price) * units;
            }
            // As a seller: on what their own firm sells.
            if let Some(f) = owned_firm {
                let sells = match target {
                    Priced::Healthcare => f.kind == FirmKind::Clinic,
                    Priced::Education => f.kind == FirmKind::School,
                    t => fiscal::firm_good(f).map(Priced::of_good) == Some(t),
                };
                if sells {
                    // Judged as it would be for an ordinary customer: the rule's `who` is taken to hold.
                    let open = PriceRule { who: "true".into(), ..r.clone() };
                    g += squeeze(v, &open, f.sell_price) * f.avg_sales.max(0.0);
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
        Action::AttendSchool => if person.enrolled { 0.0 } else { w.stats.school_price },
        Action::HoldJob => if person.job.is_some() { 0.0 } else { 0.3 * daily },
        Action::Attend => hour / 7.0,
        Action::Vote => hour * 0.25 / DAYS_PER_YEAR as f32,
        Action::Inform => 0.02 * daily,
        _ => 0.0,
    }
}

/// What a ban on theft keeps safe for this person, coins a day: their share -
/// by what their household has to lose - of what others in town have lately
/// wanted to take. Where nobody has wanted to steal, the ban is worth nothing to anyone.
fn shielded(v: &View, c: &Conduct, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    if !w.is_adult(p) || !subject_to(w, p, jur) { return 0.0; }
    let mut wanted = 0.0;
    for o in w.persons.iter().filter(|o| o.present && o.id != p && !o.wishes.is_empty()) {
        let ov = v.of(o.id);
        let sum: f32 = o.wishes.iter().filter(|x| x.action == Action::Steal && x.value > 0.0 && within(w, x.ward, jur) && ov.wish(&c.who, x) && ov.wish(&c.when, x)).map(|x| x.value).sum();
        if sum > 0.0 { wanted += sum / wish_span(w, o); }
    }
    if wanted <= 0.0 { return 0.0; }
    let h = w.person(p).household;
    let mine = w.household(h).wealth.max(0.0) / w.adults_of(h).len().max(1) as f32;
    let all: f32 = w.households.iter().map(|x| x.wealth.max(0.0)).sum();
    if all <= 0.0 { 0.0 } else { wanted * mine / all }
}

/// What a conduct rule costs this person, coins a day: what it stops them
/// doing, less what it keeps others from doing to them.
fn conduct_flow(v: &View, c: &Conduct, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    match c.mode {
        Mode::Forbid => {
            let person = w.person(p);
            // A ban on taking what is another's also keeps their own goods safe.
            let kept = if c.action == Action::Steal { shielded(v, c, jur) } else { 0.0 };
            if person.wishes.is_empty() { return kept; }
            let lost: f32 = person.wishes.iter().filter(|x| x.action == c.action && x.value > 0.0 && within(w, x.ward, jur) && v.wish(&c.who, x) && v.wish(&c.when, x)).map(|x| x.value).sum();
            kept - lost / wish_span(w, person)
        }
        Mode::Require => {
            if !subject_to(w, p, jur) || !v.truth(&c.who, &[]) { return 0.0; }
            -duty_cost(w, p, c)
        }
    }
}

/// Property this person's household would gain or lose, spread over `PROPERTY_HORIZON` days.
fn property_flow(v: &View, select: &str, to: &Recipient, compensation: f32, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    if !w.is_adult(p) { return 0.0; }
    let h = w.person(p).household;
    let adults = w.adults_of(h).len().max(1) as f32;
    let comp = compensation.clamp(0.0, 1.0);
    let mut flow = 0.0;
    let mut turn = 0usize;
    let mut granted = false;
    for pl in w.places.iter().filter(|pl| !pl.kind.outdoor() && within(w, pl.ward, jur)) {
        if !scope::place_bool(w, select, pl.id, false) { continue; }
        // Who a selector would pick cannot be known in advance; other recipients can.
        let Some((new, sale)) = property::recipient(w, jur, pl.id, to, &[], &mut turn) else { continue };
        if new == pl.owner { continue; }
        if pl.owner == Owner::Household(h) { flow -= pl.value * (1.0 - comp) / adults; }
        match new {
            Owner::Household(nh) if nh == h => {
                // The landless are served one home each.
                if matches!(to, Recipient::Landless) && granted { continue; }
                granted = true;
                flow += (pl.value - sale.map(|(_, price)| price).unwrap_or(0.0)) / adults;
            }
            Owner::Coop(f) => {
                if let Some(firm) = w.firms.get(f.ix()).filter(|x| x.workers.contains(&p)) { flow += pl.value / firm.workers.len().max(1) as f32; }
            }
            _ => {}
        }
    }
    flow / PROPERTY_HORIZON
}

/// The people a selector would choose from, and the chance this person is among those chosen.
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

/// (chance this person is one of the party, how many the party numbers).
fn party_share(v: &View, party: &Party, jur: JurId) -> (f32, f32) {
    match party {
        Party::Treasury | Party::Subject => (0.0, 1.0),
        Party::People(sel) => chosen(v, sel, jur),
        Party::Holder { office } => {
            let holds = v.w.polity.office_by_name(jur, office).map(|o| v.w.polity.office(o).holder == Some(crate::polity::Actor::Person(v.p))).unwrap_or(false);
            (if holds { 1.0 } else { 0.0 }, 1.0)
        }
    }
}

/// What a scheduled event rule would bring this person, coins a day. Rules
/// that wait on events (births, deaths...) are not reckoned: nobody knows when they will fire.
fn event_flow(v: &View, e: &EventRule, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    let days = match &e.trigger {
        Trigger::Schedule { period, .. } => period_days(*period),
        Trigger::Event { .. } => return 0.0,
    };
    if !is_everyone(&e.condition) && !scope::town_bool(w, &e.condition, None, false) { return 0.0; }
    let mut flow = 0.0;
    for eff in &e.effects {
        match eff {
            Effect::Pay { from, to, amount } => {
                let (pays, payers) = party_share(v, from, jur);
                let (gets, payees) = party_share(v, to, jur);
                let x = v.num(amount, &[], 0.0).max(0.0);
                if pays > 0.0 {
                    let owed = x * if matches!(to, Party::Treasury) { 1.0 } else { payees };
                    flow -= pays * owed.min(w.hh_of(p).money.max(0.0));
                }
                if gets > 0.0 { flow += gets * x * if matches!(from, Party::Treasury) { 1.0 } else { payers }; }
            }
            Effect::Punish { whom, sanction, .. } => {
                let (share, _) = chosen(v, whom, jur);
                if share > 0.0 { flow -= share * decide::sanction_cost(w, p, sanction, v.num(&sanction.fine, &[], 0.0).max(0.0)); }
            }
            Effect::Give { whom, good, quantity } => {
                let (share, _) = chosen(v, whom, jur);
                if share > 0.0 { flow += share * v.num(quantity, &[], 0.0).max(0.0) * w.stats.price[*good as usize]; }
            }
            Effect::MoveProperty { select, to, compensation } => flow += property_flow(v, select, to, *compensation, jur) * days,
            Effect::SetStatus { .. } | Effect::Seat { .. } | Effect::SwapHomes { .. } => {}
        }
    }
    flow / days
}

fn works_gain(v: &View, pw: &PublicWorks, jur: JurId) -> f32 {
    let (w, p) = (v.w, v.p);
    if !w.is_adult(p) || w.person(p).job.is_some() || !subject_to(w, p, jur) || !v.truth(&pw.who, &[]) { return 0.0; }
    let rate = if w.stats.unemployment > 1.0 { w.stats.unemployment / 100.0 } else { w.stats.unemployment };
    let seekers = (rate * w.stats.adults as f32).max(1.0);
    pw.wage.max(0.0) * (pw.jobs as f32 / seekers).min(1.0)
}

/// The first-order flow of one clause to one person, coins a day.
fn clause_flow(v: &View, c: &Clause, jur: JurId, own: StatuteId, depth: u8) -> f32 {
    match c {
        Clause::Levy(l) => -levy_cost(v, l, jur),
        Clause::Transfer(t) => transfer_gain(v, t, jur),
        Clause::Subsidy(s) => subsidy_gain(v, s, jur),
        Clause::Price(r) => price_gain(v, r, jur),
        Clause::Conduct(c) => conduct_flow(v, c, jur),
        Clause::Property(pt) => property_flow(v, &pt.select, &pt.to, pt.compensation, jur),
        Clause::Event(e) => event_flow(v, e, jur),
        Clause::PublicWorks(pw) => works_gain(v, pw, jur),
        Clause::Repeal { statutes } => {
            if depth > 0 { return 0.0; }
            // Striking a statute undoes whatever it does to them now.
            let mut flow = 0.0;
            for id in statutes {
                if *id == own { continue; }
                if let Some(t) = v.w.statute(*id).filter(|t| t.is_active()) {
                    flow -= t.clauses.iter().map(|c| clause_flow(v, c, t.jur, t.id, depth + 1)).sum::<f32>();
                }
            }
            flow
        }
        _ => 0.0,
    }
}

// ------------------------------------------------------------------ public

/// What holding a status is worth to this person, in coins a day: the things
/// they have lately wanted to do that are forbidden to those without it (or
/// with it), and the payments, levies, subsidies, price limits and duties
/// that turn on it. Negative if the status is a burden.
pub fn status_value(w: &World, p: PersonId, status: &str) -> f32 {
    if p.ix() >= w.persons.len() || status.trim().is_empty() { return 0.0; }
    let status = status.trim();
    let ix = idx(w);
    let with = View { w, p, has: Some((status, true)) };
    let without = View { w, p, has: Some((status, false)) };
    let mut value = 0.0;
    let person = w.person(p);
    if !person.wishes.is_empty() {
        let turning: Vec<Ref> = ix.all_forbid().filter(|r| r.conduct(w).map(|c| mentions(&c.who, status) || mentions(&c.when, status)).unwrap_or(false)).copied().collect();
        if !turning.is_empty() {
            let mut total = 0.0;
            for wish in person.wishes.iter().filter(|x| x.value > 0.0) {
                let refs = ix.forbid(wish.action);
                if !refs.iter().any(|r| turning.contains(r)) { continue; }
                let barred = |v: &View| refs.iter().any(|r| within(w, wish.ward, r.jur) && r.conduct(w).map(|c| v.wish(&c.who, wish) && v.wish(&c.when, wish)).unwrap_or(false));
                total += wish.value * (barred(&without) as i32 - barred(&with) as i32) as f32;
            }
            value += total / wish_span(w, person);
        }
    }
    for r in ix.all_require().chain(ix.all_levies()).chain(ix.transfers.iter()).chain(ix.all_subsidies()).chain(ix.all_prices()) {
        let Some(c) = r.get(w) else { continue };
        if !clause_mentions(c, status) { continue; }
        value += clause_flow(&with, c, r.jur, r.statute, 1) - clause_flow(&without, c, r.jur, r.statute, 1);
    }
    value
}

/// The direct, first-order effect of a statute on this person in coins a day:
/// taxes they would pay, transfers they would get, subsidies on what they
/// usually buy, wishes it would forbid (at the wish's value), property they
/// would lose or gain. No second-order effects - those come from forecasts.
pub fn direct_impact(w: &World, p: PersonId, s: &Statute) -> f32 {
    if p.ix() >= w.persons.len() || !w.person(p).present { return 0.0; }
    let jur = resolve_jur(w, s);
    let v = View { w, p, has: None };
    let total: f32 = s.clauses.iter().map(|c| clause_flow(&v, c, jur, s.id, 0)).sum();
    if total.is_finite() { total } else { 0.0 }
}
