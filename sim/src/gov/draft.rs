//! Townspeople write their own laws.
//!
//! A legislator has no programme handed to them. They look at what weighs on
//! the things they care about - the parts of their own wellbeing and, as far
//! as they care for family and community, those of the people they have
//! regard for - and search the space of statutes: repeals, changes to the
//! numbers in standing statutes, and clause schemas (levies, transfers,
//! subsidies, price rules, bans and duties, public works, research,
//! enforcement, pay, constitutional reform) with parameters taken from the
//! town as it stands. Schemas supply shape; the search supplies who, what and
//! how much. Candidates are screened by their first-order effect
//! (`law::direct_impact`) on the people the legislator cares about, and the
//! best are judged by forecast.
//!
//! One rule is absolute: nobody introduces a bill that, by their own reading,
//! leaves what they care about no better off than doing nothing (`choose`).
use super::selection::{holds, seat_info, worth_base};
use super::*;
use crate::forecast::{self, Change};
use crate::{decide, law};
use std::cmp::Ordering;

/// A bill someone might introduce.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Proposal {
    pub statute: Statute,
    pub kind: BillKind,
    pub target: Option<StatuteId>,
}
impl Proposal {
    fn change(&self) -> Change {
        match self.kind { BillKind::Enact => Change::Enact(self.statute.clone()), BillKind::Repeal => Change::Repeal(self.target.unwrap_or(self.statute.id)) }
    }
}

/// How a first-order effect (days of income gained or lost per day) is read as a change in wellbeing.
pub const FIRST_ORDER: f32 = 0.3;
/// How far what weighs on a legislator steers which schemas they look at.
const PRIOR: f32 = 0.5;
/// Days a legislator waits between drafts, and that much longer again for each bill of theirs that has lately fallen.
const DRAFT_EVERY: i32 = 28;
/// Legislators who sit down to draft on any one morning.
const DRAFTS_A_DAY: usize = 1;
/// Candidates taken past the screen to be judged.
const FINALISTS: usize = 2;
/// How far down their list of promising drafts a legislator will go. If they have lately weighed all of these and found
/// them wanting, they have nothing to bring until something changes.
const SHORTLIST: usize = 4;
/// Days for which a draft someone weighed and found wanting is not weighed by them again, and a fallen bill is held against its sponsor.
const REMEMBERED: i32 = 28;
/// Days for which a statute that was struck is remembered when the same matter comes up again.
const TRIED: i32 = 168;
/// How far a crowd in the plaza against a statute weighs with whoever could strike it.
const CROWD_WEIGHS: f32 = 0.2;

/// What a bill must be worth to someone, in wellbeing, before they will go to
/// the trouble of carrying it: the hours and the exposure, by their taste for
/// leisure. Without it every trifle would be worth a bill.
pub(super) fn bother(w: &World, p: PersonId) -> f32 { 0.015 + 0.03 * w.person(p).prefs[Pref::Leisure] }

/// What a draft is, for the purpose of remembering that it has been weighed.
pub(super) fn key_of(pr: &Proposal) -> u64 {
    let text = match pr.kind {
        BillKind::Repeal => format!("repeal|{}", pr.target.unwrap_or(pr.statute.id).0),
        BillKind::Enact => format!("enact|{}|{}", pr.statute.jurisdiction, serde_json::to_string(&pr.statute.clauses).unwrap_or_default()),
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() { h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3); }
    h
}

/// What a clause is about. There is one statute on a matter at a time: a
/// legislator who wants a matter treated differently moves to amend the
/// statute that treats it (see `Gen::amendments`), and does not lay a second beside it.
fn subject(c: &Clause) -> Option<String> {
    Some(match c {
        Clause::Transfer(t) => format!("transfer|{}", t.who.trim()),
        Clause::Levy(l) => format!("levy|{:?}|{}", l.base, l.who.trim()),
        Clause::Subsidy(u) => format!("subsidy|{:?}|{}", u.target, u.who.trim()),
        Clause::Price(p) => format!("price|{:?}|{}", p.target, if p.max.trim().is_empty() { "floor" } else { "ceiling" }),
        Clause::PublicWorks(pw) => format!("works|{:?}", pw.project),
        Clause::Clerks { .. } => "clerks".to_string(),
        _ => return None,
    })
}

/// The first-order effect of a statute on one person, in coins a day (`law::direct_impact`, or a stand-in under test).
pub type Impact<'a> = &'a dyn Fn(&World, PersonId, &Statute) -> f32;

/// Whose wellbeing enters a person's reckoning, and how heavily: themselves
/// in full; household and close kin as far as they care for family; friends
/// and a few townsfolk standing for the town at large as far as they care
/// for community.
pub fn care_set(w: &World, p: PersonId) -> Vec<(PersonId, f32)> {
    let me = w.person(p);
    let mut out = vec![(p, 1.0)];
    let mut kin: Vec<PersonId> = w.households[me.household.ix()].members.clone();
    kin.extend(me.spouse);
    kin.extend(me.mother);
    kin.extend(me.father);
    kin.extend(me.children.iter().copied());
    kin.retain(|k| *k != p && w.person(*k).present);
    kin.sort();
    kin.dedup();
    kin.truncate(6);
    let fam = me.prefs[Pref::Family];
    for k in &kin { out.push((*k, fam * decide::regard(w, p, *k) / kin.len() as f32)); }
    let com = me.prefs[Pref::Community];
    let mut friends: Vec<(PersonId, f32)> = me.friends.iter().filter(|f| f.id != p && !kin.contains(&f.id) && w.persons.get(f.id.ix()).map(|x| x.present).unwrap_or(false)).map(|f| (f.id, f.affinity)).collect();
    friends.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    friends.truncate(4);
    for (f, _) in &friends { out.push((*f, 0.5 * com * decide::regard(w, p, *f) / friends.len() as f32)); }
    let others: Vec<PersonId> = w.persons.iter().filter(|x| x.present && !out.iter().any(|(q, _)| *q == x.id)).map(|x| x.id).collect();
    let k = others.len().min(4);
    for i in 0..k { out.push((others[(p.ix() * 7 + i * others.len() / k) % others.len()], 0.5 * com / k as f32)); }
    out
}

/// What weighs on the things a person cares about, by component of wellbeing.
fn burden(w: &World, p: PersonId, care: &[(PersonId, f32)]) -> [f32; N_WANTS] {
    let prefs = w.person(p).prefs;
    let mut b = [0.0; N_WANTS];
    for (q, wt) in care {
        let parts = w.person(*q).wellbeing.parts;
        for k in 0..N_WANTS { b[k] += wt * (-parts[k]).max(0.0) * prefs.0[k]; }
    }
    b
}

/// The first-order effect of a statute on those a person cares about, in
/// days of income per day. A statute that repeals others is taken net of them.
fn first_order_raw(w: &World, care: &[(PersonId, f32)], s: &Statute, impact: Impact) -> f32 {
    let struck: Vec<StatuteId> = s.clauses.iter().filter_map(|c| match c { Clause::Repeal { statutes } => Some(statutes.clone()), _ => None }).flatten().collect();
    let stripped;
    let body = if struck.is_empty() { s } else {
        let mut t = s.clone();
        t.clauses.retain(|c| !matches!(c, Clause::Repeal { .. }));
        stripped = t;
        &stripped
    };
    care.iter().map(|(q, wt)| {
        let mut v = impact(w, *q, body);
        for old in struck.iter().filter_map(|id| w.statute(*id)).filter(|o| o.is_active()) { v -= impact(w, *q, old); }
        wt * v / decide::daily_scale(w, *q)
    }).sum()
}
/// The same, read as a change in wellbeing.
pub fn first_order(w: &World, care: &[(PersonId, f32)], s: &Statute, impact: Impact) -> f32 { FIRST_ORDER * first_order_raw(w, care, s, impact) }

/// How a person comes by their reading of a proposal: the first-order
/// reckoning they can always do, and whether they have a forecast to go by.
#[derive(Clone, Copy)]
pub(super) struct Sight<'a> {
    pub impact: Impact<'a>,
    pub foresee: bool,
}
impl Sight<'static> {
    /// As in the running town: forecasts where they can be had, `law::direct_impact` otherwise.
    pub(super) fn full() -> Sight<'static> { Sight { impact: &law::direct_impact, foresee: true } }
}

/// A person's own reading of what a proposal would do for what they care
/// about, against doing nothing: the forecast as they perceive it; if no
/// forecast is to be had (or it has nothing to say about them and theirs),
/// its first-order effect on themselves and those they have regard for.
///
/// A statute already in force has also been lived under. On a motion to
/// strike one, what they and theirs have found it to be counts beside the
/// forecast, in the measure the town's way of foresight gives experience
/// (`ForecastMode`); and a crowd in the plaza against it is a reason of its
/// own for anyone the crowd might turn on.
pub(super) fn judge(w: &mut World, p: PersonId, care: &[(PersonId, f32)], pr: &Proposal, sight: Sight) -> f32 {
    let sign = if pr.kind == BillKind::Repeal { -1.0 } else { 1.0 };
    let mut seen = None;
    if sight.foresee {
        if let Some(f) = forecast::try_forecast(w, &pr.change()) {
            let v: f32 = care.iter().map(|(q, wt)| wt * f.of(*q)).sum();
            if v != 0.0 { seen = Some(decide::perceive(w, p, v)); }
        }
    }
    let Some(sid) = pr.target.filter(|_| pr.kind == BillKind::Repeal) else {
        return seen.unwrap_or_else(|| sign * first_order(w, care, &pr.statute, sight.impact));
    };
    let views: Vec<(f32, f32)> = care.iter().filter_map(|(q, wt)| w.person(*q).opinion(sid).map(|o| (*wt, o))).collect();
    let lived = if views.is_empty() { None } else { Some(-views.iter().map(|(wt, o)| wt * decide::felt_change(*o)).sum::<f32>()) };
    let crowd = CROWD_WEIGHS * (1.0 - w.person(p).prefs[Pref::Risk]) * unrest::protest_against(w, sid);
    let plain = || sign * first_order(w, care, &pr.statute, sight.impact);
    crowd + match (seen, lived, w.settings.forecast) {
        (Some(s), Some(l), ForecastMode::Blend { .. }) => { let k = 0.3 + 0.7 * w.person(p).education.clamp(0.0, 1.0); k * s + (1.0 - k) * l }
        (Some(s), _, ForecastMode::Fork { .. } | ForecastMode::Blend { .. }) => s,
        (_, Some(l), _) => l,
        (Some(s), None, _) => s,
        (None, None, _) => plain(),
    }
}

/// The gate. Of the proposals offered, the one the person judges best for
/// what they care about - and only if they judge it better than doing
/// nothing. Handed nothing but proposals that harm them, they choose none.
/// (In the running town the weighing is done a finalist at a time, by the same rule: see `on_slot`.)
#[cfg(test)]
pub(super) fn choose(w: &mut World, p: PersonId, care: &[(PersonId, f32)], offered: Vec<Proposal>, sight: Sight) -> Option<Proposal> {
    let mut best: Option<(Proposal, f32)> = None;
    for pr in offered {
        let v = judge(w, p, care, &pr, sight);
        if v > 0.0 && best.as_ref().map(|(_, b)| v > *b).unwrap_or(true) { best = Some((pr, v)); }
    }
    best.map(|(pr, _)| pr)
}

// ------------------------------------------------------- the search space

struct Cand {
    pr: Proposal,
    /// Which parts of wellbeing it might relieve (a reason to look at it, not a verdict on it).
    aims: &'static [(Pref, f32)],
    /// What it would cost the treasury in coins a day (negative: what it would bring in).
    cost: f32,
    /// A stake in it that first-order money effects do not show (a vote gained, a seat put at risk).
    extra: f32,
    score: f32,
    /// The statute it would replace, if it is an amendment.
    amends: Option<StatuteId>,
}

fn fmt(x: f32) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
fn lit(e: &str) -> Option<f32> { e.trim().parse::<f32>().ok() }

struct Gen<'a> {
    w: &'a World,
    p: PersonId,
    jur: JurId,
    jname: String,
    out: Vec<Cand>,
    matched: Vec<(String, Vec<PersonId>)>,
    /// The share of what levies ask that is in fact paid, going by the levies in force.
    comply: f32,
}

fn period_days(p: Period) -> f32 { match p { Period::Day => 1.0, Period::Week => DAYS_PER_WEEK as f32, Period::Year => DAYS_PER_YEAR as f32, Period::Once => f32::INFINITY } }

/// The share of what levies ask that is in fact paid in `jur`, going by how the levies in force are kept.
fn compliance(w: &World, jur: JurId) -> f32 {
    let kept: Vec<f32> = w.statutes.iter().filter(|s| s.is_active() && s.jur == jur && s.clauses.iter().any(|c| matches!(c, Clause::Levy(_)))).map(|s| 1.0 - s.stats.flout_rate.clamp(0.0, 1.0)).collect();
    if kept.is_empty() { 0.8 } else { kept.iter().sum::<f32>() / kept.len() as f32 }
}

impl<'a> Gen<'a> {
    fn add(&mut self, title: &str, summary: String, clauses: Vec<Clause>, aims: &'static [(Pref, f32)], cost: f32, extra: f32) {
        let mut s = Statute::draft(title, clauses);
        s.summary = summary;
        s.jurisdiction = self.jname.clone();
        self.out.push(Cand { pr: Proposal { statute: s, kind: BillKind::Enact, target: None }, aims, cost, extra, score: 0.0, amends: None });
    }
    /// People within the jurisdiction whom a condition on the records picks out.
    fn who(&mut self, expr: &str) -> Vec<PersonId> {
        if let Some((_, v)) = self.matched.iter().find(|(e, _)| e == expr) { return v.clone(); }
        let w = self.w;
        let here = self.jur;
        let whole = here == w.polity.town;
        let v: Vec<PersonId> = w.persons.iter().filter(|x| x.present && (whole || super::selection::ward_of(w, x.id) == Some(here)) && holds(w, expr, x.id)).map(|x| x.id).collect();
        self.matched.push((expr.to_string(), v.clone()));
        v
    }
    fn count(&mut self, expr: &str) -> f32 { self.who(expr).len() as f32 }

    /// A rough day's yield of a levy, from the records as they stand.
    fn revenue(&mut self, base: LevyBase, rate: f32, who: &str) -> f32 {
        let w = self.w;
        let people = self.who(who);
        let sales: f32 = w.firms.iter().filter(|f| f.open && !f.kind.is_org()).map(|f| f.avg_sales * f.sell_price).sum();
        let sum = |f: &dyn Fn(&Person) -> f32| -> f32 { people.iter().map(|q| f(w.person(*q))).sum() };
        let share = |q: &Person| -> f32 { let h = w.household(q.household); if w.is_adult(q.id) { 1.0 / w.adults_of(h.id).len().max(1) as f32 } else { 0.0 } };
        match base {
            LevyBase::Income => rate * sum(&|q| q.income.avg),
            LevyBase::Wage => rate * sum(&|q| q.job.as_ref().map(|j| j.wage).unwrap_or(0.0)),
            LevyBase::Profit => rate * sum(&|q| if q.job.as_ref().map(|j| j.owner).unwrap_or(false) { q.income.avg } else { 0.0 }),
            LevyBase::RentIncome => rate * 0.5 * sum(&|q| q.income.unearned_avg),
            LevyBase::Wealth => rate / 7.0 * sum(&|q| share(q) * w.household(q.household).wealth.max(0.0)),
            LevyBase::Property => rate / 7.0 * sum(&|q| share(q) * (w.household(q.household).wealth - w.household(q.household).money).max(0.0)),
            LevyBase::Head => rate / 7.0 * people.len() as f32,
            LevyBase::Sale => rate * sales,
            LevyBase::Import | LevyBase::Export => rate * 0.15 * sales,
            LevyBase::Inheritance => rate * 0.2,
        }
    }

    /// Groups the records can pick out, as possible receivers of a benefit.
    fn groups(&self) -> Vec<(String, String)> {
        let w = self.w;
        let me = w.person(self.p);
        let mut g: Vec<(String, String)> = [
            ("true", "everyone"), ("is_elder", "the old"), ("is_child", "children"), ("is_adult && !employed", "those without work"),
            ("children > 0", "parents"), ("wealth_percentile < 30", "the poorest households"), ("!owns_home", "those who own no home"),
            ("homeless", "the homeless"), ("is_adult && education < 0.3", "the unschooled"),
        ].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        if let Some(j) = &me.job { g.push((format!("job == \"{}\"", j.role.name()), format!("every {}", j.role.name()))); }
        if self.jur == w.polity.town {
            if let Some(wd) = super::selection::ward_of(w, self.p) { let n = w.polity.jur(wd).name.clone(); g.push((format!("ward == \"{n}\""), format!("the people of {n}"))); }
        }
        g
    }
    /// Groups the records can pick out, as possible bearers of a levy.
    fn payers(&self) -> Vec<(String, String)> {
        let rich = fmt((self.w.stats.median_income * 1.5).max(1.0));
        vec![
            ("true".to_string(), "everyone".to_string()), ("wealth_percentile > 70".to_string(), "the richest households".to_string()),
            ("is_owner".to_string(), "owners of businesses".to_string()), ("is_landlord".to_string(), "landlords".to_string()),
            (format!("income > {rich}"), format!("those earning over {rich} a day")), ("!is_owner && !is_landlord".to_string(), "those who own no business or lettings".to_string()),
        ]
    }

    /// What one clause commits the treasury to, coins a day. (Units are counted from the units that stand unless `units` is set.)
    fn outlay(&mut self, c: &Clause, units: bool) -> f32 {
        match c {
            Clause::Transfer(t) => lit(&t.amount).map(|a| a * self.count(&t.who) / period_days(t.period)).unwrap_or(0.0),
            Clause::Clerks { count, wage } => *count as f32 * wage,
            Clause::Research { per_day, .. } => *per_day,
            Clause::PublicWorks(pw) => pw.jobs as f32 * pw.wage,
            Clause::Instrument(i) if i.on => match &i.kind { InstrumentKind::Inspectors { count, wage } => *count as f32 * wage, _ => 0.0 },
            Clause::Unit(u) if units => u.staff as f32 * u.wage,
            _ => 0.0,
        }
    }
    /// What the statutes in force commit the treasury of this jurisdiction to, coins a day:
    /// stipends, the pay of the watch, clerks and inspectors, salaries, works and research -
    /// whether or not it is at present managing to pay them.
    fn committed(&mut self) -> f32 {
        let w = self.w;
        let here = self.jur;
        let mut total = 0.0;
        for s in w.statutes.iter().filter(|s| s.is_active() && s.jur == here) {
            for c in &s.clauses { total += self.outlay(c, false); }
        }
        total += w.polity.units.iter().filter(|u| !u.disbanded && u.jur == here).map(|u| u.def.staff as f32 * u.def.wage).sum::<f32>();
        total += w.polity.offices.iter().filter(|o| !o.abolished && o.jur == here && matches!(o.holder, Some(Actor::Person(_)))).map(|o| o.def.salary).sum::<f32>();
        total += w.polity.bodies.iter().filter(|b| !b.abolished && b.jur == here).map(|b| b.def.salary * b.members.len() as f32).sum::<f32>();
        total
    }

    fn spends(&mut self) {
        let w = self.w;
        let col = w.stats.cost_of_living.max(1.0);
        for (who, noun) in self.groups() {
            let n = self.count(&who);
            if n == 0.0 { continue; }
            for share in [0.3, 0.6] {
                let amount = (col * share * 10.0).round() / 10.0;
                self.add(&format!("A stipend for {noun}"), format!("{} coins a day from the treasury to {noun}.", fmt(amount)),
                    vec![Clause::Transfer(Transfer { label: format!("stipend for {noun}"), amount: fmt(amount), period: Period::Day, who: who.clone() })],
                    &[(Pref::Comfort, 0.5), (Pref::Wealth, 0.3), (Pref::Fairness, 0.3)], n * amount, 0.0);
            }
        }
        let poor = "wealth_percentile < 40";
        let (all, some) = (self.count("true"), self.count(poor));
        let per_head: [(Priced, f32, &'static [(Pref, f32)]); 8] = [
            (Priced::Food, w.stats.price[Good::Food as usize], &[(Pref::Comfort, 0.8)]),
            (Priced::Wood, 0.3 * w.stats.price[Good::Wood as usize], &[(Pref::Comfort, 0.5)]),
            (Priced::Wares, 0.2 * w.stats.price[Good::Wares as usize], &[(Pref::Comfort, 0.3)]),
            (Priced::Ale, 0.3 * w.stats.price[Good::Ale as usize], &[(Pref::Leisure, 0.5)]),
            (Priced::Healthcare, 0.05 * w.stats.clinic_price, &[(Pref::Comfort, 0.6), (Pref::Family, 0.3)]),
            (Priced::Education, 0.2 * w.stats.school_price, &[(Pref::Family, 0.6)]),
            (Priced::Rent, 0.4 * w.stats.median_rent, &[(Pref::Comfort, 0.5), (Pref::Wealth, 0.3)]),
            (Priced::Wage, 0.5 * w.stats.median_wage, &[(Pref::Wealth, 0.4), (Pref::Comfort, 0.2)]),
        ];
        for (target, spend, aims) in per_head {
            for (who, noun, n) in [("true", "everyone", all), (poor, "the poorer households", some)] {
                for fraction in [0.25, 0.5] {
                    self.add(&format!("Public aid toward {} for {noun}", target.name()), format!("The treasury pays {}% of the price of {} for {noun}.", fmt(fraction * 100.0), target.name()),
                        vec![Clause::Subsidy(Subsidy { label: format!("{} aid", target.name()), target, fraction: fmt(fraction), who: who.to_string() })], aims, n * spend * fraction, 0.0);
                }
            }
        }
        let wage = (w.stats.median_wage.max(4.0) * 10.0).round() / 10.0;
        for (project, what) in [(Project::Amenities, "the town's amenities"), (Project::Housing, "new houses")] {
            for jobs in [2u32, 4] {
                self.add(&format!("Public works on {what}"), format!("The treasury offers {jobs} jobs at {} coins a day building {what}.", fmt(wage)),
                    vec![Clause::PublicWorks(PublicWorks { label: format!("works on {what}"), jobs, wage, project, who: "is_adult".into() })],
                    &[(Pref::Comfort, 0.3), (Pref::Wealth, 0.3), (Pref::Community, 0.3)], jobs as f32 * wage, 0.0);
            }
        }
        const FIELD_AIMS: [&[(Pref, f32)]; N_FIELDS] = [
            &[(Pref::Comfort, 0.4)], &[(Pref::Comfort, 0.3)], &[(Pref::Comfort, 0.3), (Pref::Wealth, 0.2)], &[(Pref::Comfort, 0.5), (Pref::Family, 0.3)], &[(Pref::Family, 0.4)],
            &[(Pref::Comfort, 0.3)], &[(Pref::Fairness, 0.3)], &[(Pref::Security, 0.4)], &[(Pref::Security, 0.3)], &[(Pref::Wealth, 0.4)],
        ];
        for field in ALL_FIELDS {
            let running = w.active_clauses().any(|(_, _, c)| matches!(c, Clause::Research { field: f, .. } if *f == field));
            if running { continue; }
            for per_day in [2.0, 5.0] {
                self.add(&format!("Study of {}", field.name()), format!("{} coins a day from the treasury for scholars of {}.", fmt(per_day), field.name()),
                    vec![Clause::Research { field, per_day }], FIELD_AIMS[field as usize], per_day, 0.0);
            }
        }
    }

    fn funds(&mut self) {
        let grid: [(LevyBase, &str, [f32; 2], bool); 11] = [
            (LevyBase::Income, "income", [0.05, 0.15], true), (LevyBase::Wage, "wages", [0.05, 0.15], true), (LevyBase::Profit, "profits", [0.1, 0.3], true),
            (LevyBase::RentIncome, "rents received", [0.1, 0.3], true), (LevyBase::Wealth, "wealth", [0.005, 0.02], true), (LevyBase::Property, "buildings owned", [0.005, 0.02], true),
            (LevyBase::Head, "heads", [1.0, 3.0], true), (LevyBase::Sale, "sales", [0.05, 0.1], false), (LevyBase::Import, "goods brought in", [0.1, 0.3], false),
            (LevyBase::Export, "goods sent out", [0.1, 0.3], false), (LevyBase::Inheritance, "inheritances", [0.2, 0.5], false),
        ];
        for (base, what, rates, by_group) in grid {
            let payers = if by_group { self.payers() } else { vec![("true".to_string(), "everyone".to_string())] };
            for (who, noun) in payers {
                if self.count(&who) == 0.0 { continue; }
                for rate in rates {
                    let yield_ = self.comply * self.revenue(base, rate, &who);
                    let how = if base == LevyBase::Head { format!("{} coins a week from each of {noun}", fmt(rate)) } else { format!("{}% of {what}, paid by {noun}", fmt(rate * 100.0)) };
                    self.add(&format!("A levy on {what}"), format!("A levy: {how}."),
                        vec![Clause::Levy(Levy { label: format!("levy on {what}"), base, rate: fmt(rate), who: who.clone(), good: None, evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 })],
                        &[], -yield_, 0.0);
                }
            }
        }
    }

    fn rules(&mut self) {
        let w = self.w;
        let fine = fmt(w.stats.median_wage.max(4.0).round());
        let sanction = Sanction { fine: fine.clone(), ..Default::default() };
        // Limits on prices, wages and rents, set from what things cost now.
        let now: [(Priced, f32); 8] = [
            (Priced::Food, w.stats.price[0]), (Priced::Wood, w.stats.price[1]), (Priced::Wares, w.stats.price[2]), (Priced::Ale, w.stats.price[3]),
            (Priced::Healthcare, w.stats.clinic_price), (Priced::Education, w.stats.school_price), (Priced::Rent, w.stats.median_rent), (Priced::Wage, w.stats.median_wage),
        ];
        for (target, price) in now {
            if price <= 0.0 { continue; }
            if target == Priced::Wage {
                for k in [0.9, 1.1] {
                    let min = (price * k * 10.0).round() / 10.0;
                    self.add("A least wage", format!("Nobody may be paid less than {} coins a day; fine {fine}.", fmt(min)),
                        vec![Clause::Price(PriceRule { label: "least wage".into(), target, min: fmt(min), max: String::new(), who: "true".into(), sanction: sanction.clone() })], &[(Pref::Wealth, 0.5), (Pref::Fairness, 0.4)], 0.0, 0.0);
                }
                continue;
            }
            for k in [0.8, 0.95] {
                let max = (price * k * 10.0).round() / 10.0;
                self.add(&format!("A ceiling on the price of {}", target.name()), format!("Nobody may charge more than {} coins for {}; fine {fine}.", fmt(max), target.name()),
                    vec![Clause::Price(PriceRule { label: format!("{} ceiling", target.name()), target, min: String::new(), max: fmt(max), who: "true".into(), sanction: sanction.clone() })], &[(Pref::Comfort, 0.4), (Pref::Wealth, 0.3)], 0.0, 0.0);
            }
        }
        // Things forbidden and things required. Each binds whoever the records pick out; what it does to the town is for the forecast to say.
        let bans: [(&str, Action, &str, &str, &'static [(Pref, f32)]); 9] = [
            ("A curfew", Action::BeOutside, "is_night", "being out of doors at night", &[(Pref::Security, 0.6)]),
            ("A ban on ale", Action::Consume, "good == \"ale\"", "drinking ale", &[(Pref::Security, 0.3), (Pref::Family, 0.2)]),
            ("Rest-day closing", Action::Work, "is_restday", "working on the rest day", &[(Pref::Leisure, 0.6)]),
            ("A limit on the working day", Action::Work, "hours_today >= 8", "working more than eight hours in a day", &[(Pref::Leisure, 0.5), (Pref::Comfort, 0.2)]),
            ("A ban on the hiring of children", Action::Employ, "worker.age < 14", "employing anyone under fourteen", &[(Pref::Family, 0.4)]),
            ("A ban on gatherings of protest", Action::Protest, "true", "protesting", &[(Pref::Security, 0.4), (Pref::Continuity, 0.3)]),
            ("Closing the gates to newcomers", Action::Immigrate, "true", "settling in the town from outside", &[(Pref::Continuity, 0.5), (Pref::Wealth, 0.2)]),
            ("A ban on bribes", Action::Bribe, "true", "offering a bribe", &[(Pref::Fairness, 0.5)]),
            ("A ban on foraging", Action::Forage, "true", "foraging in the forest", &[(Pref::Security, 0.2)]),
        ];
        for (title, action, when, what, aims) in bans {
            if w.active_clauses().any(|(_, _, c)| matches!(c, Clause::Conduct(k) if k.mode == Mode::Forbid && k.action == action && k.when == when)) { continue; }
            self.add(title, format!("Forbids {what}; fine {fine}."), vec![Clause::Conduct(Conduct { label: title.to_string(), mode: Mode::Forbid, action, who: "true".into(), when: when.into(), place: String::new(), hours_per_week: 0.0, sanction: sanction.clone() })], aims, 0.0, 0.0);
        }
        let duties: [(&str, Action, &str, f32, &str, &'static [(Pref, f32)]); 5] = [
            ("Schooling for all children", Action::AttendSchool, "is_child && age >= 6", 0.0, "children of six and over to attend school", &[(Pref::Family, 0.4), (Pref::Community, 0.2)]),
            ("A duty to work", Action::HoldJob, "is_adult && !is_elder", 0.0, "every adult below sixty to hold a job", &[(Pref::Community, 0.2), (Pref::Fairness, 0.2)]),
            ("Labour service", Action::PublicLabor, "is_adult && !is_elder", 4.0, "every adult below sixty to give four hours a week of unpaid public labour", &[(Pref::Community, 0.3)]),
            ("A duty to vote", Action::Vote, "is_adult", 0.0, "every adult to vote when a vote is held", &[(Pref::Fairness, 0.3)]),
            ("A duty to inform", Action::Inform, "is_adult", 0.0, "every adult to report offences they witness", &[(Pref::Security, 0.4)]),
        ];
        for (title, action, who, hours, what, aims) in duties {
            if w.active_clauses().any(|(_, _, c)| matches!(c, Clause::Conduct(k) if k.mode == Mode::Require && k.action == action)) { continue; }
            self.add(title, format!("Requires {what}; fine {fine}."), vec![Clause::Conduct(Conduct { label: title.to_string(), mode: Mode::Require, action, who: who.into(), when: "true".into(), place: String::new(), hours_per_week: hours, sanction: sanction.clone() })], aims, 0.0, 0.0);
        }
    }

    fn enforcement(&mut self) {
        let w = self.w;
        let here = self.jur;
        let wage = (w.stats.median_wage.max(4.0) * 10.0).round() / 10.0;
        let commander = w.polity.offices.iter().find(|o| !o.abolished && o.def.powers.contains(&Power::Command) && w.polity.within(self.jur, o.jur)).map(|o| o.def.name.clone()).unwrap_or_default();
        let unit = |name: &str, staff: u32, shift: Shift| UnitDef {
            name: name.to_string(), staff, wage, fine_share: 0.0, bounty: 0.0, quota_per_week: 0.0, quota_penalty: 0.0, posts: "true".into(), shift,
            mandate: Vec::new(), commander: commander.clone(), armed: true, eligibility: "is_adult".into(),
        };
        for (name, shift, when) in [("Night Watch", Shift::Night, "by night"), ("Day Patrol", Shift::Day, "by day")] {
            if w.polity.units.iter().any(|u| !u.disbanded && u.def.name.eq_ignore_ascii_case(name)) { continue; }
            for staff in [2u32, 4] {
                self.add(&format!("The {name}"), format!("A unit of {staff} at {} coins a day to patrol {when}.", fmt(wage)), vec![Clause::Unit(unit(name, staff, shift))], &[(Pref::Security, 0.8)], staff as f32 * wage, 0.0);
            }
        }
        // The pay and strength of the units there are.
        for u in w.polity.units.iter().filter(|u| !u.disbanded && u.jur == here) {
            let d = &u.def;
            let mut variants: Vec<(String, UnitDef, f32, &'static [(Pref, f32)])> = vec![
                (format!("One more for the {}", d.name), UnitDef { staff: d.staff + 1, ..d.clone() }, d.wage, &[(Pref::Security, 0.6)]),
                (format!("Better pay for the {}", d.name), UnitDef { wage: (d.wage * 12.0).round() / 10.0, ..d.clone() }, d.staff as f32 * d.wage * 0.2, &[(Pref::Security, 0.4)]),
                (format!("Lower pay for the {}", d.name), UnitDef { wage: (d.wage * 8.0).round() / 10.0, ..d.clone() }, -(d.staff as f32) * d.wage * 0.2, &[]),
            ];
            if d.staff > 1 { variants.push((format!("One fewer in the {}", d.name), UnitDef { staff: d.staff - 1, ..d.clone() }, -d.wage, &[(Pref::Autonomy, 0.4)])); }
            if d.fine_share == 0.0 { variants.push((format!("A share of fines for the {}", d.name), UnitDef { fine_share: 0.25, ..d.clone() }, 0.0, &[(Pref::Security, 0.4)])); }
            if d.bounty == 0.0 { variants.push((format!("A bounty for the {}", d.name), UnitDef { bounty: 2.0, ..d.clone() }, 1.0, &[(Pref::Security, 0.4)])); }
            if d.quota_per_week == 0.0 { variants.push((format!("A quota for the {}", d.name), UnitDef { quota_per_week: 2.0, quota_penalty: 1.0, ..d.clone() }, 0.0, &[(Pref::Security, 0.3)])); }
            if d.fine_share > 0.0 || d.bounty > 0.0 || d.quota_per_week > 0.0 {
                variants.push((format!("Plain wages for the {}", d.name), UnitDef { fine_share: 0.0, bounty: 0.0, quota_per_week: 0.0, quota_penalty: 0.0, ..d.clone() }, 0.0, &[(Pref::Fairness, 0.4), (Pref::Autonomy, 0.3)]));
            }
            for (title, def, cost, aims) in variants {
                let summary = format!("The {}: {} strong at {} coins a day, {}% of fines, {} coins a conviction, quota {} a week.", def.name, def.staff, fmt(def.wage), fmt(def.fine_share * 100.0), fmt(def.bounty), fmt(def.quota_per_week));
                self.add(&title, summary, vec![Clause::Unit(def)], aims, cost, 0.0);
            }
        }
        let tools: [(&str, InstrumentKind, &str, f32, &'static [(Pref, f32)]); 7] = [
            ("Rewards for informers", InstrumentKind::InformerReward { share: 0.25, flat: 0.0 }, "Whoever reports an offence that ends in conviction gets a quarter of the fine.", 0.0, &[(Pref::Security, 0.4)]),
            ("Checks at the gates", InstrumentKind::Checkpoint { places: "type == \"gate\"".into() }, "Enforcers stop and check everyone passing the gates.", 0.0, &[(Pref::Security, 0.3)]),
            ("A register of incomes", InstrumentKind::Registry { of: Register::Income }, "Clerks keep a register of incomes.", 0.0, &[(Pref::Fairness, 0.3)]),
            ("A register of property", InstrumentKind::Registry { of: Register::Property }, "Clerks keep a register of property.", 0.0, &[(Pref::Fairness, 0.2)]),
            ("A watchpost at the market", InstrumentKind::Watchpost { places: "type == \"market\"".into() }, "A post watches the market around the clock.", 0.0, &[(Pref::Security, 0.4)]),
            ("Inspectors of the watch", InstrumentKind::Inspectors { count: 1, wage }, "An inspector watches the enforcers themselves.", wage, &[(Pref::Fairness, 0.4)]),
            ("Searches of the homes of the convicted", InstrumentKind::Search { who: "convictions > 0".into(), per_week: 1.0 }, "Homes of anyone with a conviction are searched about once a week.", 0.0, &[(Pref::Security, 0.3)]),
        ];
        let same = |a: &InstrumentKind, b: &InstrumentKind| std::mem::discriminant(a) == std::mem::discriminant(b);
        for (title, kind, summary, cost, aims) in tools {
            if w.polity.instruments.iter().any(|i| i.def.on && i.jur == self.jur && same(&i.def.kind, &kind)) { continue; }
            self.add(title, summary.to_string(), vec![Clause::Instrument(InstrumentDef { label: title.to_string(), kind, on: true })], aims, cost, 0.0);
        }
        for i in w.polity.instruments.iter().filter(|i| i.def.on && i.jur == here) {
            let label = if i.def.label.is_empty() { "a tool of the watch".to_string() } else { i.def.label.clone() };
            self.add(&format!("An end to {label}"), format!("Switches off: {label}."), vec![Clause::Instrument(InstrumentDef { on: false, ..i.def.clone() })], &[(Pref::Autonomy, 0.6)], 0.0, 0.0);
        }
        self.add("Clerks for the treasury", format!("The treasury employs 2 clerks at {} coins a day to audit taxes and keep registers.", fmt(wage)), vec![Clause::Clerks { count: 2, wage }], &[(Pref::Fairness, 0.3)], 2.0 * wage, 0.0);
        if !matches!(w.polity.jur(self.jur).court, CourtDef::Jury { .. }) {
            self.add("Trial by jury", "Guilt is decided by five townspeople drawn by lot.".to_string(), vec![Clause::Court(CourtDef::Jury { size: 5, pool: "is_adult".into() })], &[(Pref::Fairness, 0.5), (Pref::Autonomy, 0.3)], 0.0, 0.0);
        }
    }

    /// Changes to the numbers in statutes already in force: the statute is reissued with one number moved, and the old one struck.
    fn amendments(&mut self) {
        let w = self.w;
        let here = self.jur;
        let round = |x: f32| (x * 1000.0).round() / 1000.0;
        for s in w.statutes.iter().filter(|s| s.is_active() && s.jur == here && !s.is_constitutional() && s.clauses.len() <= 6) {
            // One change to a statute at a time: while a bill to amend or strike it is before the town, no other is drafted.
            if in_question(w, s.id) { continue; }
            for (i, c) in s.clauses.iter().enumerate() {
                let mut variants: Vec<(Clause, String, f32)> = Vec::new();
                for k in [0.5f32, 1.5] {
                    let word = if k < 1.0 { "lower" } else { "higher" };
                    match c {
                        Clause::Levy(l) => if let Some(r) = lit(&l.rate) {
                            let nr = if l.base == LevyBase::Head { round(r * k) } else { round(r * k).min(0.9) };
                            let cost = self.comply * (self.revenue(l.base, r, &l.who) - self.revenue(l.base, nr, &l.who));
                            variants.push((Clause::Levy(Levy { rate: fmt(nr), ..l.clone() }), format!("a {word} rate ({} in place of {})", fmt(nr), fmt(r)), cost));
                        },
                        Clause::Transfer(t) => if let Some(a) = lit(&t.amount) {
                            let cost = (round(a * k) - a) * self.count(&t.who) / period_days(t.period);
                            variants.push((Clause::Transfer(Transfer { amount: fmt(round(a * k)), ..t.clone() }), format!("a {word} payment ({} in place of {})", fmt(round(a * k)), fmt(a)), cost));
                        },
                        Clause::Subsidy(u) => if let Some(f) = lit(&u.fraction) { let nf = round(f * k).min(1.0); if nf != f { variants.push((Clause::Subsidy(Subsidy { fraction: fmt(nf), ..u.clone() }), format!("a {word} share paid ({} in place of {})", fmt(nf), fmt(f)), 0.0)); } },
                        Clause::Price(p) => {
                            if let Some(m) = lit(&p.max) { let nm = round(m * if k < 1.0 { 0.85 } else { 1.15 }); variants.push((Clause::Price(PriceRule { max: fmt(nm), ..p.clone() }), format!("a {word} ceiling ({} in place of {})", fmt(nm), fmt(m)), 0.0)); }
                            if let Some(m) = lit(&p.min) { let nm = round(m * if k < 1.0 { 0.85 } else { 1.15 }); variants.push((Clause::Price(PriceRule { min: fmt(nm), ..p.clone() }), format!("a {word} floor ({} in place of {})", fmt(nm), fmt(m)), 0.0)); }
                        }
                        Clause::Conduct(d) => {
                            if let Some(f) = lit(&d.sanction.fine) { if f > 0.0 { variants.push((Clause::Conduct(Conduct { sanction: Sanction { fine: fmt(round(f * k)), ..d.sanction.clone() }, ..d.clone() }), format!("a {word} fine ({} in place of {})", fmt(round(f * k)), fmt(f)), 0.0)); } }
                            if d.sanction.jail_days > 0.0 { let nj = round(d.sanction.jail_days * k); variants.push((Clause::Conduct(Conduct { sanction: Sanction { jail_days: nj, ..d.sanction.clone() }, ..d.clone() }), format!("{} days of jail in place of {}", fmt(nj), fmt(d.sanction.jail_days)), 0.0)); }
                        }
                        Clause::Research { field, per_day } => variants.push((Clause::Research { field: *field, per_day: round(per_day * k) }, format!("{} coins a day in place of {}", fmt(round(per_day * k)), fmt(*per_day)), per_day * (k - 1.0))),
                        Clause::PublicWorks(pw) => {
                            let nj = if k < 1.0 { pw.jobs.saturating_sub(1) } else { pw.jobs + 1 };
                            if nj > 0 { variants.push((Clause::PublicWorks(PublicWorks { jobs: nj, ..pw.clone() }), format!("{nj} jobs in place of {}", pw.jobs), (nj as f32 - pw.jobs as f32) * pw.wage)); }
                        }
                        Clause::Clerks { count, wage } => {
                            let nc = if k < 1.0 { count.saturating_sub(1) } else { count + 1 };
                            if nc > 0 { variants.push((Clause::Clerks { count: nc, wage: *wage }, format!("{nc} clerks in place of {count}"), (nc as f32 - *count as f32) * wage)); }
                        }
                        _ => {}
                    }
                }
                // Whether they look to carry it further or to draw it back goes by how they have found living under it.
                let view = decide::opinion(w, self.p, s.id);
                for (clause, what, cost) in variants {
                    let further = match (&clause, &s.clauses[i]) {
                        (Clause::Price(n), Clause::Price(o)) => match (lit(&n.max), lit(&o.max), lit(&n.min), lit(&o.min)) { (Some(a), Some(b), _, _) if a != b => a < b, (_, _, Some(a), Some(b)) => a > b, _ => true },
                        _ => what.contains("higher") || cost > 0.0,
                    };
                    let lean = 0.3 * view * if further { 1.0 } else { -1.0 };
                    let mut clauses = s.clauses.clone();
                    clauses[i] = clause;
                    // The repeal goes last, so that whatever the new clauses set up is in place before the old statute goes.
                    clauses.push(Clause::Repeal { statutes: vec![s.id] });
                    let base = s.title.trim_end_matches(" (amended)");
                    self.add(&format!("{base} (amended)"), format!("\"{}\" reissued with {what}.", s.title), clauses, &[], cost, lean);
                    if let Some(c) = self.out.last_mut() { c.amends = Some(s.id); }
                }
            }
        }
    }

    fn repeals(&mut self) {
        let w = self.w;
        let here = self.jur;
        let day = w.day();
        for s in w.statutes.iter().filter(|s| s.is_active() && s.jur == here) {
            if in_question(w, s.id) { continue; }
            let binds = s.clauses.iter().any(|c| matches!(c, Clause::Conduct(_) | Clause::Instrument(_) | Clause::Price(_)));
            let recent = s.enacted_day.map(|d| day - d <= 14).unwrap_or(false);
            let aims: &'static [(Pref, f32)] = match (binds, recent) { (true, true) => &[(Pref::Autonomy, 0.5), (Pref::Continuity, 0.5)], (true, false) => &[(Pref::Autonomy, 0.5)], (false, true) => &[(Pref::Continuity, 0.5)], (false, false) => &[] };
            // How they have found living under it counts for more than any reckoning, and a crowd in the plaza against it is hard to overlook.
            let lived = -0.3 * decide::opinion(w, self.p, s.id) + unrest::protest_against(w, s.id);
            // What striking it would do to the treasury: what it brings in, less what it commits the treasury to.
            let brings: f32 = s.clauses.iter().map(|c| match c { Clause::Levy(l) => lit(&l.rate).map(|r| self.comply * self.revenue(l.base, r, &l.who)).unwrap_or(0.0), _ => 0.0 }).sum();
            let costs: f32 = s.clauses.iter().map(|c| self.outlay(c, true)).sum();
            self.out.push(Cand { pr: Proposal { statute: s.clone(), kind: BillKind::Repeal, target: Some(s.id) }, aims, cost: brings - costs, extra: lived, score: 0.0, amends: None });
        }
    }

    fn constitution(&mut self, care: &[(PersonId, f32)]) {
        let w = self.w;
        let here = self.jur;
        let me = Actor::Person(self.p);
        let scale = decide::daily_scale(w, self.p);
        let prefs = w.person(self.p).prefs;
        let jur = w.polity.jur(self.jur).clone();
        let open = Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() };
        let reform: &'static [(Pref, f32)] = &[(Pref::Autonomy, 0.4), (Pref::Fairness, 0.5), (Pref::Esteem, 0.2)];
        // What a change of franchise means to those they care about: voices gained less voices lost.
        let voices = |old: &str, new: &str| -> f32 { care.iter().map(|(q, wt)| wt * ((holds(w, new, *q) as i32 - holds(w, old, *q) as i32) as f32)).sum::<f32>() * 0.1 };
        let franchises: [(&str, &str); 4] = [("is_adult", "every adult"), ("is_adult && owns_home", "adults who own their home"), ("is_adult && wealth_percentile >= 50", "adults of the richer half"), ("age >= 25", "those of twenty-five and over")];
        for o in w.polity.offices.iter().filter(|o| !o.abolished && o.jur == here) {
            let Some(info) = seat_info(w, SeatRef::Office(o.id)) else { continue };
            let mine = o.holder == Some(me);
            let name = &o.def.name;
            match &o.def.selection {
                Selection::Election { method, franchise, weight, candidacy } => {
                    for (f, noun) in franchises {
                        if f == franchise { continue; }
                        let sel = Selection::Election { method: *method, franchise: f.to_string(), weight: weight.clone(), candidacy: candidacy.clone() };
                        self.add(&format!("Who may vote for {name}"), format!("The {name} is to be elected by {noun}."), vec![Clause::Office(OfficeDef { selection: sel, holder: "keep".into(), ..o.def.clone() })], reform, 0.0, voices(franchise, f));
                    }
                    if weight.trim() == "1" {
                        let sel = Selection::Election { method: *method, franchise: franchise.clone(), weight: "max(1, wealth / 50)".into(), candidacy: candidacy.clone() };
                        let richer = w.hh_of(self.p).wealth_pct - 50.0;
                        self.add(&format!("Votes by wealth for {name}"), format!("In electing the {name}, each ballot counts in proportion to the voter's wealth."), vec![Clause::Office(OfficeDef { selection: sel, holder: "keep".into(), ..o.def.clone() })], &[], 0.0, 0.002 * richer);
                    }
                }
                _ => {
                    // They would be putting their own place at hazard, or opening one to themselves.
                    let stake = if mine { -0.3 } else { 0.1 * worth_base(w, self.p, &info).max(0.0) };
                    let term = if o.def.term_days == 0 { DAYS_PER_YEAR } else { o.def.term_days };
                    self.add(&format!("Election of the {name}"), format!("The {name} is to be elected by every adult for terms of {term} days; the present holder serves out a first term."),
                        vec![Clause::Office(OfficeDef { selection: open.clone(), term_days: term, holder: "keep".into(), ..o.def.clone() })], reform, 0.0, stake);
                }
            }
            if mine {
                for (k, word) in [(2.0f32, "raised"), (-2.0, "cut")] {
                    let pay = (o.def.salary + k).max(0.0);
                    if pay == o.def.salary { continue; }
                    self.add(&format!("The pay of the {name}"), format!("The pay of the {name} is {word} to {} coins a day.", fmt(pay)), vec![Clause::Office(OfficeDef { salary: pay, holder: "keep".into(), ..o.def.clone() })], &[], pay - o.def.salary, (pay - o.def.salary) / scale * (0.5 + prefs[Pref::Wealth]));
                }
            } else {
                // Abolition, with the lawmaking procedures mended so that they do not wait on an office that is gone.
                let mend = |p: &ProcedureDef| ProcedureDef {
                    constitutional: p.constitutional,
                    proposers: p.proposers.iter().filter(|x| !matches!(x, Proposer::Office { name: n } if n.eq_ignore_ascii_case(name))).cloned().collect(),
                    steps: p.steps.iter().filter(|x| !matches!(x, Step::Assent { office } if office.eq_ignore_ascii_case(name))).cloned().collect(),
                    veto: p.veto.clone().filter(|v| !v.office.eq_ignore_ascii_case(name)),
                };
                let (ordinary, amend) = (mend(&jur.procedure), mend(&jur.amend));
                if !ordinary.proposers.is_empty() && !ordinary.steps.is_empty() && !amend.proposers.is_empty() && !amend.steps.is_empty() {
                    self.add(&format!("Abolition of the {name}"), format!("The office of {name} is abolished; laws are made without it."), vec![Clause::Abolish { name: name.clone() }, Clause::Procedure(ordinary), Clause::Procedure(amend)], reform, -o.def.salary, 0.0);
                }
            }
        }
        for b in w.polity.bodies.iter().filter(|b| !b.abolished && b.jur == here) {
            let name = &b.def.name;
            if let Selection::Election { method, franchise, weight, candidacy } = &b.def.selection {
                for (f, noun) in franchises {
                    if f == franchise { continue; }
                    let sel = Selection::Election { method: *method, franchise: f.to_string(), weight: weight.clone(), candidacy: candidacy.clone() };
                    self.add(&format!("Who may vote for the {name}"), format!("The {name} is to be elected by {noun}."), vec![Clause::Body(BodyDef { selection: sel, ..b.def.clone() })], reform, 0.0, voices(franchise, f));
                }
                for m in [VoteMethod::Proportional, VoteMethod::Ranked, VoteMethod::Approval] {
                    if m == *method { continue; }
                    let sel = Selection::Election { method: m, franchise: franchise.clone(), weight: weight.clone(), candidacy: candidacy.clone() };
                    let how = match m { VoteMethod::Proportional => "by lists, seats in proportion to votes", VoteMethod::Ranked => "by ranked ballots", _ => "by approval" };
                    self.add(&format!("A new way of electing the {name}"), format!("The {name} is to be elected {how}."), vec![Clause::Body(BodyDef { selection: sel, ..b.def.clone() })], &[(Pref::Fairness, 0.3)], 0.0, 0.0);
                }
            } else {
                self.add(&format!("Election of the {name}"), format!("The {name} is to be elected by every adult."), vec![Clause::Body(BodyDef { selection: open.clone(), term_days: if b.def.term_days == 0 { DAYS_PER_YEAR } else { b.def.term_days }, ..b.def.clone() })], reform, 0.0, if b.members.contains(&me) { -0.2 } else { 0.03 });
            }
        }
        if !jur.procedure.proposers.is_empty() {
            if !w.polity.bodies.iter().any(|b| !b.abolished && b.jur == self.jur) {
                let adults = self.count("is_adult") as u32;
                let seats = (adults / 3).clamp(3, 5);
                let council = BodyDef { name: "Council".into(), seats, selection: open.clone(), term_days: DAYS_PER_YEAR, salary: 0.0, eligibility: "is_adult".into(), by_ward: false };
                let seat = 0.1 * (0.35 * prefs[Pref::Esteem] - 0.1 - 0.35 * prefs[Pref::Leisure]).max(0.0);
                let mut proposers = jur.procedure.proposers.clone();
                proposers.push(Proposer::Body { name: "Council".into() });
                let mut steps = vec![Step::Body { name: "Council".into(), threshold: 0.5 }];
                steps.extend(jur.procedure.steps.iter().cloned());
                self.add("A Council beside the present government", format!("A Council of {seats} is elected by every adult; its members may propose laws, and no law passes without its vote."),
                    vec![Clause::Body(council.clone()), Clause::Procedure(ProcedureDef { constitutional: false, proposers, steps, veto: jur.procedure.veto.clone() })], reform, 0.0, seat);
                self.add("Lawmaking by Council alone", format!("A Council of {seats} is elected by every adult; it alone proposes and passes laws."),
                    vec![Clause::Body(council), Clause::Procedure(ProcedureDef { constitutional: false, proposers: vec![Proposer::Body { name: "Council".into() }], steps: vec![Step::Body { name: "Council".into(), threshold: 0.5 }], veto: None })], reform, 0.0, seat);
            }
            if !jur.procedure.steps.iter().any(|s| matches!(s, Step::Referendum { .. })) {
                let mut steps = jur.procedure.steps.clone();
                steps.push(Step::Referendum { franchise: "is_adult".into(), weight: "1".into(), threshold: 0.5, turnout: 0.25 });
                let mut proposers = jur.procedure.proposers.clone();
                if !proposers.iter().any(|p| matches!(p, Proposer::Initiative { .. })) { proposers.push(Proposer::Initiative { franchise: "is_adult".into(), signatures: 0.1 }); }
                self.add("Laws to be confirmed by the people", "Every law must also be carried by a vote of all adults, and any adult with the signatures of a tenth of them may propose one.".to_string(),
                    vec![Clause::Procedure(ProcedureDef { constitutional: false, proposers, steps, veto: jur.procedure.veto.clone() })], reform, 0.0, 0.05 * prefs[Pref::Autonomy] - 0.05 * prefs[Pref::Leisure]);
            }
        }
    }
}

/// Is a bill to amend or strike this statute already before the town?
fn in_question(w: &World, sid: StatuteId) -> bool {
    w.polity.bills.iter().filter(|b| !matches!(b.state, BillState::Passed | BillState::Failed { .. })).any(|b| match b.kind {
        BillKind::Repeal => b.target == Some(sid),
        BillKind::Enact => b.statute.clauses.iter().any(|c| matches!(c, Clause::Repeal { statutes } if statutes.contains(&sid))),
    })
}

/// What the treasury of `jur` takes in on an ordinary day, going by the last week.
fn income(w: &World, jur: JurId) -> f32 {
    if jur != w.polity.town { return 0.0; }
    let n = w.history.len().min(DAYS_PER_WEEK as usize);
    if n == 0 { return w.stats.revenue; }
    w.history[w.history.len() - n..].iter().map(|d| d.revenue).sum::<f32>() / n as f32
}

/// Everything this person might propose in `jur`, screened and ranked, best first.
fn search(w: &World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool, care: &[(PersonId, f32)], impact: Impact) -> Vec<Cand> {
    if jur.ix() >= w.polity.jurisdictions.len() { return Vec::new(); }
    let jname = if jur == w.polity.town { String::new() } else { w.polity.jur(jur).name.clone() };
    let mut g = Gen { w, p, jur, jname, out: Vec::new(), matched: Vec::new(), comply: compliance(w, jur) };
    if ordinary {
        g.spends();
        g.funds();
        g.rules();
        g.enforcement();
        g.amendments();
    }
    g.repeals();
    if constitutional { g.constitution(care); }
    let committed = g.committed();
    let mut cands = g.out;
    cands.retain(|c| !c.pr.statute.is_constitutional() || constitutional);
    if !ordinary { cands.retain(|c| c.pr.statute.is_constitutional()); }
    // One statute on a matter at a time: what is already treated by a statute in force, or by a bill before the town, is changed by amending that.
    let pending = w.polity.bills.iter().filter(|b| b.kind == BillKind::Enact && b.jur == jur && !matches!(b.state, BillState::Passed | BillState::Failed { .. })).map(|b| &b.statute);
    let treated: Vec<String> = w.statutes.iter().filter(|s| s.is_active() && s.jur == jur).chain(pending).flat_map(|s| s.clauses.iter().filter_map(subject)).collect();
    cands.retain(|c| c.pr.kind != BillKind::Enact || c.amends.is_some() || !c.pr.statute.clauses.iter().filter_map(subject).any(|s| treated.contains(&s)));
    // What was tried not long ago and struck is remembered as the town thought of it at the end.
    let day = w.day();
    let tried: Vec<(String, f32)> = w.statutes.iter().filter(|s| !s.is_active() && s.jur == jur && s.repealed_day.map(|d| day - d < TRIED).unwrap_or(false))
        .flat_map(|s| s.clauses.iter().filter_map(subject).map(move |x| (x, s.stats.approval))).collect();
    if !tried.is_empty() {
        for c in cands.iter_mut().filter(|c| c.pr.kind == BillKind::Enact && c.amends.is_none()) {
            let was: f32 = c.pr.statute.clauses.iter().filter_map(subject).filter_map(|s| tried.iter().rev().find(|(t, _)| *t == s).map(|(_, a)| *a)).fold(0.0, f32::min);
            c.extra += was;
        }
    }
    let load = burden(w, p, care);
    for c in cands.iter_mut() {
        let sign = if c.pr.kind == BillKind::Repeal { -1.0 } else { 1.0 };
        let prior: f32 = c.aims.iter().map(|(k, x)| load[*k as usize] * x).sum::<f32>() * PRIOR;
        c.score = sign * first_order_raw(w, care, &c.pr.statute, impact) + prior + c.extra;
    }
    // The treasury is not bottomless. What it can bear beyond what the statutes in force already commit it to is
    // what it takes in over that, and its reserve spread over a year. Spending it cannot bear must come with a levy
    // that covers it - and covers whatever the treasury already owes and is not paying, or the new promise is worth
    // no more than the old ones. A levy on its own, or a saving, is worth looking at when the treasury is failing
    // those who depend on it.
    let headroom = { let j = w.polity.jur(jur); income(w, jur) - committed + j.treasury.max(0.0) / DAYS_PER_YEAR as f32 };
    let short = headroom < 0.0 || w.polity.jur(jur).shortfall_today > 0.0;
    let affordable = |cost: f32| cost <= headroom;
    let rank = |a: &&Cand, b: &&Cand| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal);
    let mut levies: Vec<&Cand> = cands.iter().filter(|c| c.cost < 0.0 && c.amends.is_none() && matches!(c.pr.statute.clauses.first(), Some(Clause::Levy(_))) && c.pr.statute.clauses.len() == 1).collect();
    levies.sort_by(rank);
    let mut unfunded: Vec<&Cand> = cands.iter().filter(|c| c.cost > 0.0 && c.pr.kind == BillKind::Enact && c.amends.is_none() && !affordable(c.cost)).collect();
    unfunded.sort_by(rank);
    let mut paired = Vec::new();
    for s in unfunded.iter().take(3) {
        for l in levies.iter().filter(|l| -l.cost >= s.cost - headroom).take(3) {
            let mut st = s.pr.statute.clone();
            st.clauses.extend(l.pr.statute.clauses.iter().cloned());
            st.title = format!("{}, paid for by {}", s.pr.statute.title, l.pr.statute.title.to_lowercase());
            st.summary = format!("{} {}", s.pr.statute.summary, l.pr.statute.summary);
            paired.push(Cand { pr: Proposal { statute: st, kind: BillKind::Enact, target: None }, aims: s.aims, cost: s.cost + l.cost, extra: s.extra + l.extra, score: s.score + l.score, amends: None });
        }
    }
    let need = if short { 0.05 + 0.2 * w.person(p).prefs[Pref::Community] } else { 0.0 };
    for c in cands.iter_mut() {
        if c.cost > 0.0 && c.pr.kind == BillKind::Enact && !affordable(c.cost) { c.score = f32::NEG_INFINITY; }
        if c.cost < 0.0 { c.score += need; }
    }
    cands.extend(paired);
    cands.retain(|c| c.score.is_finite());
    cands.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));
    cands
}

/// The bill a person would most like to introduce in `jur` had they the
/// right, and roughly what it is worth to them (their platform, if they stand).
pub fn platform(w: &World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool) -> Option<(Proposal, f32)> {
    let care = care_set(w, p);
    let best = search(w, p, jur, ordinary, constitutional, &care, &law::direct_impact).into_iter().next()?;
    if best.score <= 0.0 { return None; }
    let score = best.score;
    Some((finish(w, p, best.pr), score))
}

/// Everything a person would look at were they to draft a bill in `jur`
/// today, most promising first (by first-order effect on those they care
/// about; nothing here has been judged worth introducing).
pub fn survey(w: &World, p: PersonId, jur: JurId) -> Vec<Proposal> {
    let care = care_set(w, p);
    search(w, p, jur, true, true, &care, &law::direct_impact).into_iter().map(|c| c.pr).collect()
}

/// Give a draft its final title and words.
fn finish(w: &World, p: PersonId, mut pr: Proposal) -> Proposal {
    if pr.kind == BillKind::Repeal { return pr; }
    let s = &mut pr.statute;
    // (A statute this draft strikes does not stand in the way of its title.)
    let struck: Vec<StatuteId> = s.clauses.iter().filter_map(|c| match c { Clause::Repeal { statutes } => Some(statutes.clone()), _ => None }).flatten().collect();
    let taken = |t: &str| w.statutes.iter().any(|x| x.is_active() && !struck.contains(&x.id) && x.title.eq_ignore_ascii_case(t)) || w.polity.bills.iter().any(|b| b.kind == BillKind::Enact && !matches!(b.state, BillState::Passed | BillState::Failed { .. }) && b.statute.title.eq_ignore_ascii_case(t));
    if taken(&s.title) {
        let base = s.title.clone();
        for n in 2..50 { s.title = format!("{base} ({n})"); if !taken(&s.title) { break; } }
    }
    let lines = law::describe(w, s);
    if !lines.is_empty() { s.summary = lines.join(" "); }
    s.text = format!("{} proposes: {}", w.person(p).full_name(), s.summary);
    pr
}

/// What, if anything, this person would introduce in `jur` today. They
/// search, take the best few past the screen, and put forward the one they
/// judge best - if any of them is better for what they care about than
/// leaving things alone.
#[cfg(test)]
pub(super) fn draft_for(w: &mut World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool, sight: Sight) -> Option<Proposal> {
    let care = care_set(w, p);
    let offered = finalists(w, p, jur, ordinary, constitutional, &care, sight);
    choose(w, p, &care, offered, sight)
}

/// The search: a cheap first-order reckoning over the space of statutes, down to the few drafts worth weighing properly.
fn finalists(w: &mut World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool, care: &[(PersonId, f32)], sight: Sight) -> Vec<Proposal> {
    let mut offered = Vec::new();
    let day = w.day();
    // Weighing a draft properly is work: only one whose plain promise is itself worth the bother gets that far.
    let least = bother(w, p) / FIRST_ORDER;
    for c in search(w, p, jur, ordinary, constitutional, care, sight.impact).into_iter().take(SHORTLIST) {
        if offered.len() >= FINALISTS || c.score <= least { break; }
        // What they weighed not long ago and found wanting they do not weigh again.
        let key = key_of(&c.pr);
        if w.gov.weighed.iter().any(|(q, k, d)| *q == p && *k == key && day - *d < REMEMBERED) { continue; }
        let pr = finish(w, p, c.pr);
        if pr.kind == BillKind::Enact && !law::validate(w, &pr.statute).is_empty() { continue; }
        offered.push(pr);
    }
    offered
}

/// Townspeople who may propose and whose day for it this is, with where they may.
fn legislators(w: &World) -> Vec<(PersonId, JurId)> {
    let day = w.day();
    let weekday = w.weekday();
    let mut out: Vec<(PersonId, JurId)> = Vec::new();
    let mut add = |a: Actor, jur: JurId| {
        if let Actor::Person(p) = a {
            if w.polity.player.possessing != Some(p) && w.person(p).present && w.person(p).jailed_until.is_none() && !out.iter().any(|(q, _)| *q == p) { out.push((p, jur)); }
        }
    };
    for j in &w.polity.jurisdictions {
        for proc in [&j.procedure, &j.amend] {
            for pr in &proc.proposers {
                match pr {
                    Proposer::Body { name } => if let Some(b) = w.polity.body_by_name(j.id, name) { if sits_on(b, day) { for m in &w.polity.body(b).members { add(*m, j.id); } } },
                    Proposer::Office { name } => if let Some(o) = w.polity.office_by_name(j.id, name) { if sits_on(BodyId(o.0), day) { if let Some(h) = w.polity.office(o).holder { add(h, j.id); } } },
                    // Anyone may carry an initiative; once a week the two who have most to complain of try.
                    Proposer::Initiative { franchise, .. } => if weekday == 2 {
                        let mut v: Vec<(PersonId, f32)> = w.persons.iter().filter(|x| x.present && holds(w, franchise, x.id) && w.polity.offices_of(Actor::Person(x.id)).is_empty()).map(|x| (x.id, unrest::grievance(w, x.id))).filter(|(_, g)| *g > 0.0).collect();
                        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
                        for (p, _) in v.into_iter().take(2) { add(Actor::Person(p), j.id); }
                    },
                }
            }
        }
    }
    for o in w.polity.offices.iter().filter(|o| !o.abolished && o.def.powers.contains(&Power::Decree) && sits_on(BodyId(o.id.0), day)) {
        if let Some(h) = o.holder { add(h, o.jur); }
    }
    out
}

/// Someone at their drafting: where they have got to. Weighing a draft means
/// forecasting it, and the town runs one forecast a slot (`forecast::try_forecast`),
/// so the work is done a step at a time through the morning: first the search
/// for drafts worth a closer look, then each finalist weighed in turn, then
/// the best of them - if any is better than doing nothing - introduced.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Drafting {
    pub person: PersonId,
    pub jur: JurId,
    pub ordinary: bool,
    pub constitutional: bool,
    /// The finalists, once the search has been made.
    pub offered: Option<Vec<Proposal>>,
    /// How many of them have been weighed, and the best so far with what it was judged worth.
    pub weighed: usize,
    pub best: Option<(usize, f32)>,
}

/// On their sitting days, townspeople with the right to propose sit down to look for a bill worth introducing.
pub(super) fn morning(w: &mut World) {
    if !w.settings.npc_legislation || w.is_fork() { return; }
    let day = w.day();
    w.gov.drafted.retain(|(p, d)| day - *d < DRAFT_EVERY * 4 && w.persons.get(p.ix()).map(|x| x.present).unwrap_or(false));
    w.gov.weighed.retain(|(_, _, d)| day - *d < REMEMBERED);
    // Whatever was not finished yesterday is put aside.
    w.gov.drafting.clear();
    let mut sat = 0;
    for (p, jur) in legislators(w) {
        if sat >= DRAFTS_A_DAY { break; }
        // A bill that falls costs its sponsor some standing with their fellows: they wait the longer before bringing another.
        let fallen = w.polity.bills.iter().filter(|b| b.sponsor == Actor::Person(p) && matches!(b.state, BillState::Failed { .. }) && day - b.introduced_day < REMEMBERED).count() as i32;
        let wait = DRAFT_EVERY * (1 + fallen.min(3));
        if w.gov.drafted.iter().any(|(q, d)| *q == p && day - *d < wait) { continue; }
        w.gov.drafted.retain(|(q, _)| *q != p);
        if w.polity.bills.iter().any(|b| b.sponsor == Actor::Person(p) && !matches!(b.state, BillState::Passed | BillState::Failed { .. })) { continue; }
        let (ordinary, constitutional) = (can_propose(w, Actor::Person(p), jur, false), can_propose(w, Actor::Person(p), jur, true));
        if !ordinary && !constitutional { continue; }
        sat += 1;
        w.gov.drafted.push((p, day));
        w.gov.drafting.push(Drafting { person: p, jur, ordinary, constitutional, offered: None, weighed: 0, best: None });
    }
}

/// Every slot: whoever is first at their drafting takes it one step further.
pub(super) fn on_slot(w: &mut World) {
    if w.gov.drafting.is_empty() || w.is_fork() { return; }
    let d = w.gov.drafting[0].clone();
    let p = d.person;
    let fit = w.persons.get(p.ix()).is_some_and(|x| x.present && x.jailed_until.is_none());
    if !fit || !w.settings.npc_legislation { w.gov.drafting.remove(0); return; }
    let Some(offered) = &d.offered else {
        let care = care_set(w, p);
        let offered = finalists(w, p, d.jur, d.ordinary, d.constitutional, &care, Sight::full());
        if offered.is_empty() { w.gov.drafting.remove(0); } else { w.gov.drafting[0].offered = Some(offered); }
        return;
    };
    if d.weighed < offered.len() {
        // One finalist weighed, when a forecast can be had (or none can be had any more today).
        let spent = w.forecast.last_slot == Some(w.slot);
        if spent && !forecast::free_now(w) { return; }
        let care = care_set(w, p);
        let v = judge(w, p, &care, &offered[d.weighed], Sight::full());
        // Worth carrying only if it is worth more to them than the trouble of carrying it; and the first that is, they carry.
        if v > bother(w, p) {
            let st = &mut w.gov.drafting[0];
            st.best = Some((d.weighed, v));
            st.weighed = offered.len();
        } else {
            let key = key_of(&offered[d.weighed]);
            w.gov.weighed.push((p, key, w.day()));
            w.gov.drafting[0].weighed += 1;
        }
        return;
    }
    w.gov.drafting.remove(0);
    let Some((k, _)) = d.best else { return };
    // (Things may have moved while they sat: the right to propose is checked again by `introduce`.)
    let pr = offered[k].clone();
    let title = pr.statute.title.clone();
    let repeal = pr.kind == BillKind::Repeal;
    if super::introduce(w, pr.statute, Actor::Person(p), pr.kind, pr.target).is_ok() {
        w.note(p, "law", if repeal { format!("I proposed that \"{title}\" be repealed.") } else { format!("I laid \"{title}\" before the town.") });
    }
}
