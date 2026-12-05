//! Townspeople write their own laws.
//!
//! A drafter has no programme handed to them. They search the space of statutes this world allows - levies on each
//! base this world taxes, spending of each kind, agencies to run its recipes, keep its works, put up the works its
//! hazards call for, stock and hand out its goods, lend, study its fields; rules on prices, conduct, licences and
//! births; zones, districts and plans; changes to the numbers in statutes in force; repeals; and changes to the
//! frame of government - with parameters read off the town as it stands (its goods as traded, its wages, its
//! groups as the records pick them out). Nothing is enumerated by name in code: goods, recipes, works, hazards,
//! fields, discoveries, districts and agencies are this world's.
//!
//! Drafts are screened cheaply (what each relieves of what weighs on the drafter's people, what they hold to on
//! principle), the most promising are reckoned first-order on the few people who weigh most with them, and the
//! best - the finalist (`FINALISTS`) - is put to forecast, commissioned as a job one morning and read the next (a
//! morning whose forecasts are spent, nobody sits down to draft). The drafter introduces it only if they judge it
//! worth the bother of carrying: nobody introduces a bill that by their own reading leaves them and theirs no
//! better off. One found wanting is not weighed again for a while, so the next draft gets its turn.
use super::super::{Proposal, SeatRef};
use super::voters::{blind_flow, care_set, felt, flows_of, hash2, heaviest, principle, reading, spend_on};
use super::*;
use crate::codex::{BuildingClass, GoodClass, GoodId};
use crate::forecast::{self, Change};
use crate::polity::{Actor, BillKind, BillState};
use crate::statute::*;
use crate::{decide, law, scope};
use std::cmp::Ordering;

/// Drafters who sit down on any one morning.
pub const DRAFTS_A_DAY: usize = 2;
/// Days a drafter waits between drafts (and that much longer again for each bill of theirs lately fallen).
const DRAFT_EVERY: i32 = 14;
/// Drafts put to forecast by one drafter: the one the screen likes best. (Two cost a further fork of the town
/// each; the second changed the drafter's choice less often than the forecast's own luck does.)
const FINALISTS: usize = 1;
/// How far down their list of promising drafts a drafter will look for finalists.
const SHORTLIST: usize = 6;
/// Days a draft weighed and found wanting is not weighed again by the same person, and a fallen bill is held against its sponsor.
const REMEMBERED: i32 = 28;
/// Days a statute that was struck is remembered when its matter comes up again.
const TRIED: i32 = 168;
/// How far what weighs on a drafter's people steers which drafts they look at, in wellbeing per unit of burden.
const PRIOR: f32 = 0.05;
/// How far a draft that would pay those a drafter cares for most stands out in the screen, in wellbeing per unit of
/// care (the drafter themself counting 1).
const NEAR: f32 = 0.01;
/// Levies the screen passed over that a drafter reckons, at most, when looking for one to pay for a spending.
const SPARE_LEVIES: usize = 4;
/// Drafts reckoned first-order (the rest are screened on what they aim at and on principle only).
const SCREEN: usize = 40;
/// Of those, drafts taken at a venture whatever the screen says (a person does not only look where they look first).
const VENTURE: usize = 10;
/// The people a draft's yield and reach are reckoned on.
const SAMPLE: usize = 64;
/// The people a draft is reckoned first-order on, of those the drafter cares for.
const SCREEN_CARE: usize = 5;
/// The most of what a treasury takes in a week that a drafter would see go to its lenders.
const CARRY: f32 = 0.35;

/// What a bill must be worth to someone, in wellbeing, before they will go to the trouble of carrying it.
pub fn bother(w: &World, p: PersonId) -> f32 { 0.006 + 0.012 * w.person(p).prefs[Pref::Leisure] }

/// What a draft is, for remembering that it has been weighed.
pub(crate) fn key_of(pr: &Proposal) -> u64 {
    let text = match pr.kind {
        BillKind::Repeal => format!("repeal|{}", pr.target.unwrap_or(pr.statute.id).0),
        BillKind::Enact => format!("enact|{}|{}", pr.statute.jurisdiction, serde_json::to_string(&pr.statute.clauses).unwrap_or_default()),
        BillKind::Remove => format!("remove|{}|{}", pr.statute.jurisdiction, pr.statute.notes),
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() { h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3); }
    h
}

/// The change a proposal would make, for forecasting.
pub fn change_of(pr: &Proposal) -> Change {
    match pr.kind {
        BillKind::Enact => Change::Enact(pr.statute.clone()),
        BillKind::Repeal => Change::Repeal(pr.target.unwrap_or(pr.statute.id)),
        BillKind::Remove => Change::Many(Vec::new()),
    }
}

/// What a clause is about: one statute on a matter at a time (a different treatment is an amendment).
fn subject(c: &Clause) -> Option<String> {
    Some(match c {
        Clause::Transfer(t) => format!("transfer|{}", t.who.trim()),
        Clause::Levy(l) => format!("levy|{}|{}|{}", l.base.name(), l.who.trim(), l.good.trim().to_lowercase()),
        Clause::Subsidy(u) => format!("subsidy|{}|{}", u.target.trim().to_lowercase(), u.who.trim()),
        Clause::Price(p) => format!("price|{}|{}", p.target.trim().to_lowercase(), if p.max.trim().is_empty() { "floor" } else { "ceiling" }),
        Clause::Conduct(k) => format!("conduct|{}|{}|{}", k.action.name(), if k.mode == Mode::Forbid { "forbid" } else { "require" }, k.when.trim()),
        Clause::Research { field, .. } => format!("research|{}", field.trim().to_lowercase()),
        Clause::Agency(a) => format!("agency|{}", a.name.trim().to_lowercase()),
        Clause::Plan(p) => format!("plan|{}", p.good.trim().to_lowercase()),
        Clause::Zone(z) => format!("zone|{}", z.where_.trim()),
        Clause::Districts(d) => format!("districts|{}", d.under.trim().to_lowercase()),
        Clause::Status(s) => format!("status|{}", s.name.trim().to_lowercase()),
        Clause::Event(e) => format!("event|{}", e.label.trim().to_lowercase()),
        Clause::PublicWorks(pw) => format!("works|{:?}", pw.project),
        Clause::Borrow(b) => format!("borrow|{}", if b.compulsory { "forced" } else { "voluntary" }),
        _ => return None,
    })
}

fn fmt(x: f32) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
fn lit(e: &str) -> Option<f32> { e.trim().parse::<f32>().ok() }
fn round2(x: f32) -> f32 { (x * 100.0).round() / 100.0 }
fn round4(x: f32) -> f32 { (x * 10000.0).round() / 10000.0 }
fn slug(s: &str) -> String { s.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect() }
fn period_days(p: Period) -> f32 { match p { Period::Day => 1.0, Period::Week => DAYS_PER_WEEK as f32, Period::Year => DAYS_PER_YEAR as f32, Period::Once => f32::INFINITY } }

/// What weighs on the things a person cares about, by part of wellbeing.
fn burden(w: &World, p: PersonId, care: &[(PersonId, f32)]) -> [f32; N_PARTS] {
    let prefs = w.person(p).prefs;
    let mut b = [0.0; N_PARTS];
    for (q, wt) in care {
        let parts = w.person(*q).wellbeing.parts;
        for k in 0..N_PARTS { b[k] += wt * (0.5 - parts[k]).max(0.0) * prefs.0[k]; }
    }
    b
}

/// The share of what levies ask that the drafter takes to be paid in `jur`: what the treasury's books show the
/// levies in force bring in of what they ask (`law::levy_yield_factor`: evasion, what people cannot pay, and
/// records that run ahead of what is earned).
fn compliance(w: &World, jur: JurId) -> f32 { law::levy_yield_factor(w, jur) }

/// What the treasury of `jur` can bear in new spending a day (`law::headroom`).
fn headroom(w: &World, jur: JurId) -> f32 { crate::law::headroom(w, jur) }

/// Is a bill to amend or strike this statute already before the town?
fn in_question(w: &World, sid: StatuteId) -> bool {
    w.polity.bills.iter().filter(|b| !matches!(b.state, BillState::Passed | BillState::Failed { .. })).any(|b| match b.kind {
        BillKind::Repeal => b.target == Some(sid),
        BillKind::Enact => b.statute.clauses.iter().any(|c| matches!(c, Clause::Repeal { statutes } if statutes.contains(&sid))),
        BillKind::Remove => false,
    })
}

// ------------------------------------------------------------ the town as the drafter sees it

/// A fixed sample of the jurisdiction's people (and the town's firms) on which yields and reach are reckoned.
struct Sample {
    people: Vec<PersonId>,
    /// Residents per sampled person.
    scale: f32,
    firms: Vec<crate::types::FirmId>,
    /// The jurisdiction's share of the town's firms.
    firm_scale: f32,
}

fn sample(w: &World, jur: JurId, salt: u64) -> Sample {
    let whole = jur == w.polity.town;
    let residents: Vec<PersonId> = w.persons.iter().filter(|x| x.present && (whole || w.home_jur_of(x.household).is_some_and(|j| w.polity.within(j, jur)))).map(|x| x.id).collect();
    let n = residents.len();
    let k = n.min(SAMPLE);
    let off = if n == 0 { 0 } else { (salt % n as u64) as usize };
    let people: Vec<PersonId> = (0..k).map(|i| residents[(i * n / k + off) % n]).collect();
    let scale = if k == 0 { 0.0 } else { n as f32 / k as f32 };
    let firms: Vec<_> = w.firms.iter().filter(|f| f.open && f.kind.jur().is_none()).map(|f| f.id).collect();
    let pop = w.persons.iter().filter(|x| x.present).count().max(1);
    Sample { people, scale, firms, firm_scale: if whole { 1.0 } else { n as f32 / pop as f32 } }
}

/// A candidate draft.
struct Cand {
    pr: Proposal,
    /// Which parts of wellbeing it might relieve (a reason to look at it, not a verdict on it).
    aims: &'static [(Pref, f32)],
    /// What it would cost the treasury in coins a day (negative: what it would bring in).
    cost: f32,
    /// A stake in it that first-order money effects do not show, in wellbeing.
    extra: f32,
    score: f32,
    /// The statute it would replace, if it is an amendment.
    amends: Option<StatuteId>,
    /// Of `score`, what it would do to the drafter's people (first-order), once reckoned.
    material: f32,
}

const COMFORT: &[(Pref, f32)] = &[(Pref::Comfort, 0.6), (Pref::Wealth, 0.3)];
const WEALTH: &[(Pref, f32)] = &[(Pref::Wealth, 0.6)];
const FAIR: &[(Pref, f32)] = &[(Pref::Fairness, 0.5), (Pref::Comfort, 0.2)];
const ORDER: &[(Pref, f32)] = &[(Pref::Security, 0.6)];
const LIBERTY: &[(Pref, f32)] = &[(Pref::Autonomy, 0.6)];
const KIN: &[(Pref, f32)] = &[(Pref::Family, 0.6)];
const TOWN: &[(Pref, f32)] = &[(Pref::Community, 0.4), (Pref::Comfort, 0.3)];
const AHEAD: &[(Pref, f32)] = &[(Pref::Patience, 0.4), (Pref::Wealth, 0.2)];
const CUSTOM: &[(Pref, f32)] = &[(Pref::Continuity, 0.5)];
const REFORM: &[(Pref, f32)] = &[(Pref::Autonomy, 0.4), (Pref::Fairness, 0.5), (Pref::Esteem, 0.2)];
const NONE: &[(Pref, f32)] = &[];

struct Gen<'a> {
    w: &'a World,
    p: PersonId,
    jur: JurId,
    jname: String,
    out: Vec<Cand>,
    s: Sample,
    people_in: Vec<(String, Vec<bool>)>,
    firms_in: Vec<(String, Vec<bool>)>,
    comply: f32,
    /// What a day's living costs an adult, and an hour's and a day's ordinary wage.
    col: f32,
    hour: f32,
    day_wage: f32,
    /// The goods most traded, by value, most first (at most eight), with what they fetch.
    traded: Vec<(GoodId, f32)>,
    /// Each sampled person's base for a levy, by base, as reckoned (`base_of`): the same for every payer group
    /// and rate tried.
    bases: Vec<(LevyBase, Vec<f32>)>,
}

impl<'a> Gen<'a> {
    fn new(w: &'a World, p: PersonId, jur: JurId) -> Gen<'a> {
        let jname = if jur == w.polity.town { String::new() } else { w.polity.jur_name(jur).to_string() };
        let mut traded: Vec<(GoodId, f32)> = w.codex.goods.iter().map(|g| (g.id, crate::economy::market_price(w, g.id)))
            .filter(|(g, pr)| *pr > 0.0 && w.stats.sold.get(g.ix()).copied().unwrap_or(0.0) > 0.0).collect();
        traded.sort_by(|a, b| {
            let va = a.1 * w.stats.sold[a.0.ix()];
            let vb = b.1 * w.stats.sold[b.0.ix()];
            vb.partial_cmp(&va).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0))
        });
        traded.truncate(8);
        // A world that has traded nothing yet still has goods: those people buy, by what they cost.
        if traded.is_empty() {
            traded = w.codex.goods.iter().filter(|g| matches!(g.class, GoodClass::Consumable | GoodClass::Durable)).map(|g| (g.id, crate::economy::market_price(w, g.id))).filter(|(_, pr)| *pr > 0.0).take(6).collect();
        }
        let salt = hash2(p.0 as u64, w.day() as u64);
        Gen {
            w, p, jur, jname, out: Vec::new(), s: sample(w, jur, salt), people_in: Vec::new(), firms_in: Vec::new(), comply: compliance(w, jur),
            col: w.stats.cost_of_living.max(0.5), hour: w.stats.median_wage.max(w.codex.base_wage).max(0.1), day_wage: w.day_wage().max(1.0), traded, bases: Vec::new(),
        }
    }
    fn good_name(&self, g: GoodId) -> String { self.w.codex.good(g).name.clone() }

    fn add(&mut self, title: &str, clauses: Vec<Clause>, aims: &'static [(Pref, f32)], cost: f32, extra: f32) {
        let mut s = Statute::draft(title, clauses);
        s.jurisdiction = self.jname.clone();
        self.out.push(Cand { pr: Proposal { kind: BillKind::Enact, statute: s, target: None }, aims, cost, extra, score: 0.0, amends: None, material: 0.0 });
    }

    /// Which of the sample a condition on the records picks out.
    fn members(&mut self, expr: &str) -> Vec<bool> {
        if let Some((_, v)) = self.people_in.iter().find(|(e, _)| e == expr) { return v.clone(); }
        let v: Vec<bool> = self.s.people.iter().map(|q| scope::person_bool(self.w, expr, *q, false)).collect();
        self.people_in.push((expr.to_string(), v.clone()));
        v
    }
    fn firm_members(&mut self, expr: &str) -> Vec<bool> {
        if let Some((_, v)) = self.firms_in.iter().find(|(e, _)| e == expr) { return v.clone(); }
        let v: Vec<bool> = self.s.firms.iter().map(|f| scope::firm_bool(self.w, expr, *f, false)).collect();
        self.firms_in.push((expr.to_string(), v.clone()));
        v
    }
    /// How many in the jurisdiction a condition picks out (reckoned on the sample).
    fn count(&mut self, expr: &str) -> f32 { self.members(expr).iter().filter(|x| **x).count() as f32 * self.s.scale }

    /// A person's base for a levy, coins a day (or, for wealth and land, coins).
    fn base_of(&self, base: LevyBase, q: PersonId) -> f32 {
        let w = self.w;
        let per = w.person(q);
        let h = w.household(per.household);
        let share = if w.is_adult(q) { 1.0 / w.adults_of(h.id).len().max(1) as f32 } else { 0.0 };
        let owns = |what: &str| -> f32 { h.holdings.parcels.iter().take(8).map(|pc| scope::parcel_num(w, what, *pc, 0.0)).sum::<f32>() * share };
        // What income levies reach: the wages, profits, rents and interest the treasury's records show (not
        // stipends or gifts).
        let [wage, profit, rent, interest] = law::taxable_income(w, q);
        match base {
            LevyBase::Income => wage + profit + rent + interest,
            LevyBase::Wage => wage,
            LevyBase::Profit => profit,
            LevyBase::RentIncome => rent,
            LevyBase::Interest => interest,
            LevyBase::Wealth => share * h.wealth.max(0.0),
            LevyBase::LandValue => owns("land_value"),
            LevyBase::BuildingValue => owns("building_value"),
            LevyBase::Inheritance => share * h.wealth.max(0.0),
            _ => 0.0,
        }
    }

    /// What a person has in hand to pay a week's levy on property from: their share of the household's money.
    fn in_hand(&self, q: PersonId) -> f32 {
        let w = self.w;
        if !w.is_adult(q) { return 0.0; }
        let h = w.household(w.person(q).household);
        h.money.max(0.0) / w.adults_of(h.id).len().max(1) as f32
    }

    /// A rough day's yield of a levy, from the records as they stand.
    fn revenue(&mut self, l: &Levy) -> f32 {
        let w = self.w;
        // (A rate written as a plain number is read once, not for every payer.)
        let lit_rate = lit(&l.rate);
        let rate_of = |amount: f32, who: Option<PersonId>| -> f32 {
            match (lit_rate, who) {
                (Some(r), _) => r,
                (None, Some(q)) => scope::person_num_with(w, &l.rate, q, &[("amount", amount)], 0.0),
                (None, None) => scope::town_num(w, &l.rate, None, 0.0),
            }
        };
        let good = if l.good.trim().is_empty() { None } else { w.codex.good_named(&l.good) };
        let y = match l.base {
            LevyBase::Income | LevyBase::Wage | LevyBase::Profit | LevyBase::RentIncome | LevyBase::Interest | LevyBase::Wealth | LevyBase::LandValue | LevyBase::BuildingValue | LevyBase::Inheritance | LevyBase::Head => {
                let m = self.members(&l.who);
                let per_week = matches!(l.base, LevyBase::Wealth | LevyBase::LandValue | LevyBase::BuildingValue | LevyBase::Head);
                if l.base != LevyBase::Head && !self.bases.iter().any(|(b, _)| *b == l.base) {
                    let v = self.s.people.iter().map(|q| self.base_of(l.base, *q)).collect();
                    self.bases.push((l.base, v));
                }
                let base = self.bases.iter().find(|(b, _)| *b == l.base).map(|(_, v)| v.as_slice()).unwrap_or(&[]);
                let mut sum = 0.0;
                for (i, &q) in self.s.people.iter().enumerate() {
                    if !m[i] { continue; }
                    if l.base == LevyBase::Head { if w.is_adult(q) { sum += rate_of(0.0, Some(q)); } continue; }
                    let a = base[i];
                    // What is levied on what people own is paid out of what they have in hand.
                    let due = rate_of(a, Some(q)) * a;
                    sum += if per_week { due.min(self.in_hand(q)) } else { due };
                }
                let k = if per_week { 1.0 / DAYS_PER_WEEK as f32 } else if l.base == LevyBase::Inheritance { 1.0 / (40.0 * DAYS_PER_YEAR as f32) } else { 1.0 };
                sum * self.s.scale * k
            }
            LevyBase::Sale | LevyBase::Import | LevyBase::Export | LevyBase::Payroll | LevyBase::Nuisance | LevyBase::FirmProfit => {
                let m = self.firm_members(&l.who);
                let mut sum = 0.0;
                for (i, &f) in self.s.firms.iter().enumerate() {
                    if !m[i] { continue; }
                    let firm = &w.firms[f.ix()];
                    let sales: f32 = firm.sold_yesterday.iter().filter(|(g, _)| good.is_none_or(|x| x == *g)).map(|(g, n)| n * crate::economy::market_price(w, *g)).sum();
                    sum += match l.base {
                        LevyBase::Sale => rate_of(sales, None) * sales,
                        LevyBase::Import | LevyBase::Export => rate_of(sales, None) * 0.1 * sales,
                        LevyBase::Payroll => { let pay = scope::firm_num(w, "payroll", f, 0.0); rate_of(pay, None) * pay }
                        LevyBase::FirmProfit => { let p = firm.avg_profit.max(0.0); rate_of(p, None) * p }
                        _ => rate_of(0.0, None) * firm.lines.iter().map(|ln| w.codex.nuisance_of(ln.recipe)).sum::<f32>() / DAYS_PER_WEEK as f32,
                    };
                }
                sum * self.s.firm_scale
            }
            LevyBase::Toll => rate_of(0.0, None) * 0.3 * self.count("is_adult"),
            LevyBase::Vacancy => rate_of(0.0, None) * w.stats.vacant_dwellings as f32 * self.s.firm_scale / DAYS_PER_WEEK as f32,
        };
        self.comply * y.max(0.0)
    }

    /// Groups the records pick out, as receivers of a benefit or bearers of a burden, each with a noun.
    fn groups(&self) -> Vec<(String, String)> {
        let w = self.w;
        let me = w.person(self.p);
        let mut g: Vec<(String, String)> = [
            ("true", "everyone"), ("is_elder", "the old"), ("is_child", "children"), ("is_adult && !employed", "those without work"), ("children > 0", "parents"),
            ("wealth_percentile < 30", "the poorest households"), ("wealth_percentile > 70", "the richest households"), ("!owns_home", "those who own no home"),
            ("homeless", "the homeless"), ("immigrant", "newcomers"), ("is_owner", "owners of businesses"), ("is_landlord", "landlords"),
            ("is_adult && education < 0.3", "the unschooled"), ("convictions > 0", "the convicted"),
        ].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        // The drafter's own craft, and the districts of the jurisdiction.
        for j in me.jobs.iter().take(1) {
            let role = w.codex.role_of(j.skill).to_string();
            let craft = w.codex.skill(j.skill).name.clone();
            g.push((format!("works_as(\"{craft}\")"), format!("every {role}")));
        }
        for d in w.polity.children(self.jur) {
            let n = w.polity.jur_name(d).to_string();
            g.push((format!("district == \"{n}\""), format!("the people of {n}")));
        }
        if let Some(pid) = me.civic.party.and_then(|x| w.polity.party(x)) { g.push((format!("party == \"{}\"", pid.name), format!("members of the {}", pid.name))); }
        g
    }

    // ---------------------------------------------------------------- money

    fn levies(&mut self) {
        let w = self.w;
        let col = self.col;
        let rich = fmt((w.stats.median_income * 1.5).max(1.0));
        let person_payers: Vec<(String, String)> = self.groups().into_iter().filter(|(e, _)| !e.starts_with("is_child") && e != "homeless").collect();
        let mut firm_payers: Vec<(String, String)> = vec![("true".into(), "every business".into()), ("staff >= 4".into(), "the larger businesses".into())];
        for (g, _) in self.traded.clone().iter().take(4) { let n = self.good_name(*g); firm_payers.push((format!("makes(\"{n}\")"), format!("the makers of {n}"))); }
        for base in ALL_LEVY_BASES {
            let (rates, firm, per_good): ([f32; 2], bool, bool) = match base {
                LevyBase::Income | LevyBase::Wage | LevyBase::Profit | LevyBase::RentIncome | LevyBase::Interest => ([0.05, 0.15], false, false),
                LevyBase::Wealth | LevyBase::LandValue | LevyBase::BuildingValue => ([0.002, 0.01], false, false),
                LevyBase::Head => ([0.5 * col, 2.0 * col], false, false),
                LevyBase::Inheritance => ([0.2, 0.5], false, false),
                LevyBase::Sale => ([0.05, 0.1], true, true),
                LevyBase::Import | LevyBase::Export => ([0.1, 0.25], true, true),
                LevyBase::Payroll => ([0.05, 0.1], true, false),
                LevyBase::FirmProfit => ([0.1, 0.3], true, false),
                LevyBase::Nuisance => ([0.5 * col, 2.0 * col], true, false),
                LevyBase::Toll => ([0.05 * col, 0.2 * col], false, false),
                LevyBase::Vacancy => ([1.0 * col, 3.0 * col], false, false),
            };
            let what = base.name().replace('_', " ");
            let mut payers = if base == LevyBase::Toll || base == LevyBase::Vacancy { vec![("true".to_string(), "everyone".to_string())] } else if firm { firm_payers.clone() } else { person_payers.clone() };
            let mut goods: Vec<String> = vec![String::new()];
            if per_good { goods.extend(self.traded.iter().take(5).map(|(g, _)| self.good_name(*g))); payers.truncate(1); }
            let places: Vec<String> = if base == LevyBase::Toll { vec![w.codex.building(w.codex.landmarks.market).name.clone(), "gate".into()] } else { vec![String::new()] };
            for (who, noun) in &payers {
                if !firm && self.count(who) == 0.0 { continue; }
                for good in &goods {
                    for place in &places {
                        for rate in rates {
                            let rate = round2(rate.max(0.001) * 1000.0) / 1000.0;
                            let l = Levy { label: format!("levy on {what}"), base, rate: fmt(rate), who: who.clone(), good: good.clone(), what: "true".into(), place: place.clone(), evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 };
                            let y = self.revenue(&l);
                            let of = if good.is_empty() { what.clone() } else { format!("{what} of {good}") };
                            let at = if place.is_empty() { String::new() } else { format!(" at the {place}") };
                            self.add(&format!("A levy on {of}{at}, paid by {noun}"), vec![Clause::Levy(l)], NONE, -y, 0.0);
                        }
                    }
                }
            }
        }
        // A graduated levy: little from most, much from those who have much. (An income levy is taken from each
        // payment as it is made, so its bracket is written on the payer's usual income a day, not on the payment.)
        for (base, on, cut, lo, hi) in [(LevyBase::Income, "income", rich.clone(), 0.02, 0.25), (LevyBase::Wealth, "amount", fmt((w.stats.median_wealth * 2.0).max(1.0)), 0.0, 0.01)] {
            let l = Levy { label: format!("graduated levy on {}", base.name()), base, rate: format!("{on} > {cut} ? {} : {}", fmt(hi), fmt(lo)), who: "true".into(), good: String::new(), what: "true".into(), place: String::new(), evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 };
            let y = self.revenue(&l);
            self.add(&format!("A graduated levy on {}", base.name().replace('_', " ")), vec![Clause::Levy(l)], FAIR, -y, 0.0);
        }
    }

    fn spends(&mut self) {
        let w = self.w;
        let col = self.col;
        for (who, noun) in self.groups() {
            let n = self.count(&who);
            if n == 0.0 || who.starts_with("convictions") { continue; }
            for share in [0.2, 0.5, 1.0] {
                let amount = round2(col * share);
                self.add(&format!("A stipend for {noun}"), vec![Clause::Transfer(Transfer { label: format!("stipend for {noun}"), amount: fmt(amount), period: Period::Day, who: who.clone(), shortfall: Shortfall::Prorate })], FAIR, n * amount, 0.0);
            }
        }
        // Aid toward what people buy: the goods this town trades, rent, wages.
        let poor = "wealth_percentile < 40";
        let mut targets: Vec<(String, f32)> = Vec::new();
        for (g, _) in self.traded.clone() {
            let spent: f32 = self.s.people.iter().map(|q| spend_on(w, *q, g)).sum::<f32>() * self.s.scale;
            targets.push((self.good_name(g), spent.max(w.stats.sold[g.ix()] * crate::economy::market_price(w, g))));
        }
        targets.push(("rent".into(), 0.5 * w.stats.median_rent * self.count("!owns_home && is_adult")));
        for (target, spend) in targets {
            for (who, share) in [("true".to_string(), 1.0), (poor.to_string(), 0.4)] {
                for fraction in [0.25, 0.5] {
                    let noun = if who == "true" { "everyone" } else { "the poorer households" };
                    self.add(&format!("Public aid toward {target} for {noun}"), vec![Clause::Subsidy(Subsidy { label: format!("{target} aid"), target: target.clone(), skill: String::new(), fraction: fmt(fraction), who: who.clone() })], COMFORT, spend * share * fraction, 0.0);
                }
            }
        }
        self.agencies();
        // Study: each field of this world, and each discovery within reach.
        let running: Vec<String> = w.statutes.iter().filter(|s| s.is_active()).flat_map(|s| s.clauses.iter()).filter_map(|c| match c { Clause::Research { field, .. } => Some(field.to_lowercase()), Clause::Agency(a) => a.tasks.iter().find_map(|t| match t { Task::Research { subject } => Some(subject.to_lowercase()), _ => None }), _ => None }).collect();
        for f in &w.codex.fields {
            if running.contains(&f.name.to_lowercase()) { continue; }
            for per_day in [0.5 * col, 1.5 * col] {
                let per_day = round2(per_day);
                self.add(&format!("Study of {}", f.name), vec![Clause::Research { field: f.name.clone(), per_day }], AHEAD, per_day, 0.0);
            }
        }
        let mut within: Vec<&crate::codex::TechDef> = w.codex.techs.iter().filter(|t| !w.codex.known.get(t.id.ix()).copied().unwrap_or(false) && t.requires.iter().all(|r| w.codex.known.get(r.ix()).copied().unwrap_or(false)) && !running.contains(&t.name.to_lowercase())).collect();
        within.sort_by(|a, b| a.cost.partial_cmp(&b.cost).unwrap_or(Ordering::Equal));
        for t in within.into_iter().take(4) {
            let per_day = round2(col);
            let def = AgencyDef { name: format!("Seekers of {}", t.name), tasks: vec![Task::Research { subject: t.name.clone() }], budget: per_day, staff: 0, wage: 0.0, head: String::new(), eligibility: "is_adult".into() };
            self.add(&format!("A search for {}", t.name), vec![Clause::Agency(def)], AHEAD, per_day, 0.0);
        }
    }

    /// Borrowing, as a response to a treasury failing to pay its way: notes for a few weeks of the gap, or as much as
    /// the treasury could carry (what falls due each week no more than a third of what it takes in), offered at what
    /// the drafter reckons lenders would want of it (and a little more), repaid over ten weeks; and a forced loan at
    /// less. Borrowing bridges a gap; it does not close one.
    fn borrowing(&mut self) {
        let (w, jur) = (self.w, self.jur);
        let j = w.polity.jur(jur);
        let short = if j.books.is_empty() { j.shortfall_today } else { j.books.iter().map(|d| d[2]).sum::<f32>() / j.books.len() as f32 };
        let gap = short.max(-headroom(w, jur));
        if !(gap > 0.0) { return; }
        let term_weeks = 10.0;
        let risk = law::public_default_risk(w, jur, Some(self.p));
        let ask = decide::lending_rate(w, self.p, risk, 0.25, term_weeks * DAYS_PER_WEEK as f32);
        if !ask.is_finite() { return; }
        let offer = round4((ask * 1.5).max(0.0005).min(0.05));
        let carry = CARRY * law::takings(w, jur).max(0.0) * DAYS_PER_WEEK as f32 / (1.0 / term_weeks + offer * DAYS_PER_WEEK as f32) - law::public_debt(w, jur);
        let mut limits: Vec<f32> = [gap * DAYS_PER_WEEK as f32 * 3.0, carry].iter().map(|x| x.min(carry).round()).filter(|x| *x >= 1.0).collect();
        limits.dedup();
        for limit in limits {
            // What it raises a day while it lasts, less its interest: room for the treasury's promises.
            let cost = -(limit / (term_weeks * DAYS_PER_WEEK as f32)) * (1.0 - risk) + limit * offer * 0.5;
            for compulsory in [false, true] {
                let rate = if compulsory { round4((offer * 0.5).max(0.0001)) } else { offer };
                let b = Borrowing { label: "public loan".into(), limit, rate, term_weeks, lenders: vec![Lender::Residents, Lender::Firms, Lender::Banks], compulsory, on_shortfall: true, amount: 0.0, period: Period::Once, service: DebtService::First, on_default: DebtDefault::Arrears };
                let title = if compulsory { format!("A forced loan of up to {}", fmt(limit)) } else { format!("Public loans of up to {}", fmt(limit)) };
                self.add(&title, vec![Clause::Borrow(b)], FAIR, cost, 0.0);
            }
        }
    }

    /// Agencies: to run this world's recipes, keep and put up its works, stock and hand out its goods, lend, keep
    /// the peace, the registers and the officials.
    fn agencies(&mut self) {
        let w = self.w;
        let col = self.col;
        let dw = self.day_wage;
        let exists = |name: &str| w.polity.agencies.iter().any(|a| !a.dissolved && a.def.name.eq_ignore_ascii_case(name));
        let here = self.jur;
        let has_task = |f: &dyn Fn(&Task) -> bool| w.polity.agencies.iter().any(|a| !a.dissolved && a.jur == here && a.def.tasks.iter().any(f));
        let agency = |name: String, tasks: Vec<Task>, staff: u32, budget: f32| AgencyDef { name, tasks, budget, staff, wage: 0.0, head: String::new(), eligibility: "is_adult".into() };
        // Make what is most bought, and sell it on the town's terms.
        for (g, price) in self.traded.clone().into_iter().take(5) {
            let Some(r) = w.codex.recipes.iter().find(|r| w.codex.recipe_known(r.id) && r.outputs.iter().any(|(o, _)| *o == g)) else { continue };
            let gname = self.good_name(g);
            for (pricing, how) in [(Pricing::Cost, "at cost"), (Pricing::Free, "free"), (Pricing::Set { price: fmt(round2(0.7 * price)) }, "cheap")] {
                let name = format!("Public {}", r.name);
                if exists(&name) { continue; }
                for staff in [2u32, 4] {
                    let def = agency(name.clone(), vec![Task::Operate { recipes: vec![r.name.clone()], pricing: pricing.clone() }], staff, 0.0);
                    self.add(&format!("{gname} {how} from a public {}", r.name), vec![Clause::Agency(def)], COMFORT, staff as f32 * dw, 0.0);
                }
            }
        }
        // Keep the works up.
        let works = w.polity.jur(self.jur).holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing && w.codex.building(b.kind).class == BuildingClass::Infra).count();
        if works > 0 && !has_task(&|t| matches!(t, Task::Upkeep { .. })) {
            for staff in [1u32, 3] { self.add("Keepers of the public works", vec![Clause::Agency(agency("Keepers of the Works".into(), vec![Task::Upkeep { works: Vec::new() }], staff, 0.0))], TOWN, staff as f32 * dw, 0.0); }
        }
        // Put up works against this world's hazards, and amenities.
        for t in w.codex.buildings.iter().filter(|t| t.class == BuildingClass::Infra && w.codex.building_known(t.id)) {
            let shields = t.serves.iter().any(|e| matches!(e, crate::codex::Effect::Shield { .. }));
            let aims: &'static [(Pref, f32)] = if shields { ORDER } else { TOWN };
            let name = format!("Builders of the {}", t.name);
            if exists(&name) { continue; }
            let cost = 3.0 * dw + w.codex.build_cost(t.id) / 60.0;
            self.add(&format!("A public {}", t.name), vec![Clause::Agency(agency(name, vec![Task::Build { building: t.name.clone(), count: 1, where_: "is_vacant".into() }], 3, 0.0))], aims, cost, 0.0);
        }
        // Houses.
        let house = w.codex.building(w.codex.landmarks.house).name.clone();
        if !exists("Builders of Houses") {
            for count in [2u32, 6] {
                self.add("Houses built by the town", vec![Clause::Agency(agency("Builders of Houses".into(), vec![Task::Build { building: house.clone(), count, where_: "is_vacant".into() }], 3, 0.0))], COMFORT, 3.0 * dw + count as f32 * w.codex.build_cost(w.codex.landmarks.house) / 90.0, 0.0);
            }
        }
        // A store that buys up a good and hands it out to those with least.
        for (g, price) in self.traded.clone().into_iter().filter(|(g, _)| w.codex.good(*g).class == GoodClass::Consumable).take(3) {
            let gname = self.good_name(g);
            let name = format!("Store of {gname}");
            if exists(&name) { continue; }
            for who in ["wealth_percentile < 30", "is_child", "true"] {
                let n = self.count(who);
                if n == 0.0 { continue; }
                let def = agency(name.clone(), vec![Task::Stock { good: gname.clone(), target: (n * 2.0).ceil().max(4.0), max_price: String::new() }, Task::Distribute { good: gname.clone(), quantity: "1".into(), who: who.into() }], 1, round2(n * price + dw));
                self.add(&format!("{gname} handed out by the town"), vec![Clause::Agency(def)], FAIR, n * price + dw, 0.0);
            }
        }
        // A lender.
        if !has_task(&|t| matches!(t, Task::Lend { .. })) {
            let limit = fmt(round2(20.0 * col));
            for who in ["true", "wealth_percentile < 50"] {
                self.add("A public lender", vec![Clause::Agency(AgencyDef { budget: round2(5.0 * col), ..agency("Public Lender".into(), vec![Task::Lend { rate: 0.0005, who: who.into(), limit: limit.clone() }], 1, 0.0) })], WEALTH, 5.0 * col + dw, 0.0);
            }
        }
        // The watch, the clerks, the inspectors.
        if !has_task(&|t| matches!(t, Task::Enforce { .. })) {
            for staff in [2u32, 4] {
                let def = AgencyDef { name: "Watch".into(), tasks: vec![Task::Enforce { fine_share: 0.0, bounty: 0.0, quota_per_week: 0.0, quota_penalty: 0.0, posts: "true".into(), shift: Shift::Split, mandate: Vec::new(), armed: true }], budget: 0.0, staff, wage: 0.0, head: String::new(), eligibility: "is_adult".into() };
                self.add("A watch", vec![Clause::Agency(def)], ORDER, staff as f32 * dw, 0.0);
            }
        }
        if !has_task(&|t| matches!(t, Task::Clerk)) { self.add("Clerks of the treasury", vec![Clause::Agency(agency("Clerks".into(), vec![Task::Clerk], 2, 0.0))], FAIR, 2.0 * dw, 0.0); }
        if !has_task(&|t| matches!(t, Task::Inspect)) { self.add("Inspectors of the officials", vec![Clause::Agency(agency("Inspectors".into(), vec![Task::Inspect], 1, 0.0))], FAIR, dw, 0.0); }
    }

    // ---------------------------------------------------------------- rules

    fn rules(&mut self) {
        let w = self.w;
        let col = self.col;
        let fine = fmt(round2(2.0 * col));
        let sanction = Sanction { fine: fine.clone(), ..Default::default() };
        // Ceilings on what the town's goods and rents may fetch, floors under wages.
        let mut bounded: Vec<(String, f32)> = self.traded.clone().into_iter().take(5).map(|(g, p)| (self.good_name(g), p)).collect();
        if w.stats.median_rent > 0.0 { bounded.push(("rent".into(), w.stats.median_rent)); }
        for (target, price) in bounded {
            for k in [0.8, 0.95] {
                let max = fmt(round2(price * k));
                self.add(&format!("A ceiling on the price of {target}"), vec![Clause::Price(PriceRule { label: format!("{target} ceiling"), target: target.clone(), skill: String::new(), min: String::new(), max, who: "true".into(), sanction: sanction.clone() })], COMFORT, 0.0, 0.0);
            }
        }
        for k in [0.9, 1.2] {
            let min = fmt(round2(self.hour * k));
            self.add("A least wage", vec![Clause::Price(PriceRule { label: "least wage".into(), target: "wage".into(), skill: String::new(), min, max: String::new(), who: "true".into(), sanction: sanction.clone() })], FAIR, 0.0, 0.0);
        }
        // Things forbidden: what this world's vices are, and acts any town may forbid.
        let mut bans: Vec<(String, Action, String, &'static [(Pref, f32)])> = vec![
            ("A curfew".into(), Action::BeOutside, "hour >= 22 || hour < 5".into(), ORDER),
            ("A ban on gatherings of protest".into(), Action::Protest, "true".into(), ORDER),
            ("Closing the gates to newcomers".into(), Action::Immigrate, "true".into(), CUSTOM),
            ("A ban on leaving the town".into(), Action::Emigrate, "true".into(), TOWN),
            ("A ban on bribes".into(), Action::Bribe, "true".into(), FAIR),
            ("A ban on foraging".into(), Action::Forage, "true".into(), WEALTH),
            ("A limit on the working day".into(), Action::Work, "hours_today >= 9".into(), &[(Pref::Leisure, 0.5), (Pref::Comfort, 0.2)]),
            ("A ban on the hiring of children".into(), Action::Employ, "worker.age < 14".into(), KIN),
        ];
        for g in w.codex.goods.iter().filter(|g| g.vice > 0.0).take(4) { bans.push((format!("A ban on {}", g.name), Action::Consume, format!("good == \"{}\"", g.name), &[(Pref::Temperance, 0.5), (Pref::Security, 0.3)])); }
        for p in w.codex.practices.iter().filter(|p| p.vice > 0.0).take(4) { bans.push((format!("A ban on {}", p.name), Action::Practise, format!("practice == \"{}\"", p.name), &[(Pref::Temperance, 0.5), (Pref::Conformity, 0.3)])); }
        for (title, action, when, aims) in bans {
            self.add(&title, vec![Clause::Conduct(Conduct { label: title.clone(), mode: Mode::Forbid, action, who: "true".into(), when, place: String::new(), hours_per_week: 0.0, sanction: sanction.clone() })], aims, 0.0, 0.0);
        }
        let duties: [(&str, Action, &str, f32, &'static [(Pref, f32)]); 5] = [
            ("Schooling for all children", Action::AttendSchool, "is_child && age >= 6", 0.0, KIN),
            ("A duty to work", Action::HoldJob, "is_adult && !is_elder", 0.0, &[(Pref::Diligence, 0.4), (Pref::Fairness, 0.2)]),
            ("Labour service", Action::PublicLabor, "is_adult && !is_elder", 4.0, TOWN),
            ("A duty to vote", Action::Vote, "is_adult", 0.0, FAIR),
            ("A duty to inform", Action::Inform, "is_adult", 0.0, ORDER),
        ];
        for (title, action, who, hours, aims) in duties {
            self.add(title, vec![Clause::Conduct(Conduct { label: title.to_string(), mode: Mode::Require, action, who: who.into(), when: "true".into(), place: String::new(), hours_per_week: hours, sanction: sanction.clone() })], aims, 0.0, 0.0);
        }
        // Licences: none may sell a good without one, bought from the town. Those who sell it now keep fewer rivals.
        let my_house = w.person(self.p).household;
        for (g, _) in self.traded.clone().into_iter().take(4) {
            let gname = self.good_name(g);
            let status = format!("{}_licence", slug(&gname));
            let mine = w.firms.iter().any(|f| f.open && f.share_of(Owner::Household(my_house)) > 0.0 && f.sold_yesterday.iter().any(|(x, _)| *x == g));
            let stake = if mine { 0.03 * w.person(self.p).prefs[Pref::Wealth] } else { 0.0 };
            for fee in [5.0 * col, 20.0 * col] {
                let rule = StatusRule { name: status.clone(), description: format!("licensed to sell {gname}"), gain: vec![StatusGain::Purchase { fee: fmt(round2(fee)), who: "true".into() }], lose: Vec::new() };
                let ban = Conduct { label: format!("unlicensed sale of {gname}"), mode: Mode::Forbid, action: Action::Sell, who: "true".into(), when: format!("good == \"{gname}\" && !has(\"{status}\")"), place: String::new(), hours_per_week: 0.0, sanction: Sanction { fine: fmt(round2(fee)), ..Default::default() } };
                self.add(&format!("A licence to sell {gname}"), vec![Clause::Status(rule), Clause::Conduct(ban)], CUSTOM, -0.2 * fee / 30.0, stake);
            }
        }
        // Births: a bounty for children of some, a fine on the children of others.
        let births = (self.count("is_child") / (14.0 * DAYS_PER_YEAR as f32)).max(0.001);
        for (cond, noun) in [("true", "every child born"), ("subject.wealth_percentile >= 50", "children born to the richer half"), ("subject.wealth_percentile < 50", "children born to the poorer half"), ("subject.married", "children born in wedlock")] {
            for k in [5.0, 20.0] {
                let amount = round2(k * col);
                let e = EventRule { label: format!("birth bounty: {noun}"), trigger: Trigger::Event { event: EventKind::Birth }, condition: cond.into(), effects: vec![Effect::Pay { from: Purse::Treasury, to: Purse::Subject, amount: fmt(amount) }] };
                self.add(&format!("A bounty for {noun}"), vec![Clause::Event(e)], KIN, births * amount * if cond == "true" { 1.0 } else { 0.5 }, 0.0);
            }
        }
        for (who, noun) in [("wealth_percentile < 30", "the poorest"), ("convictions > 0", "the convicted"), ("is_adult && education < 0.3", "the unschooled"), ("immigrant", "newcomers"), ("!married", "the unmarried")] {
            if self.count(who) == 0.0 { continue; }
            for k in [5.0, 20.0] {
                let fine = fmt(round2(k * col));
                self.add(&format!("A fine on children born to {noun}"), vec![Clause::Conduct(Conduct { label: format!("births to {noun}"), mode: Mode::Forbid, action: Action::HaveChild, who: who.into(), when: "true".into(), place: String::new(), hours_per_week: 0.0, sanction: Sanction { fine, ..Default::default() } })], CUSTOM, 0.0, 0.0);
            }
        }
    }

    // ---------------------------------------------------------------- land and plans

    fn land(&mut self) {
        let w = self.w;
        let districts = w.polity.children(self.jur);
        let mut wheres: Vec<(String, String)> = vec![("true".into(), "everywhere".into())];
        for d in &districts { let n = w.polity.jur_name(*d).to_string(); wheres.push((format!("district == \"{n}\""), format!("in {n}"))); }
        for (wh, noun) in wheres {
            let zones: [(String, ZoneDef, &'static [(Pref, f32)]); 4] = [
                (format!("No works {noun}"), ZoneDef { name: format!("quiet {noun}"), where_: wh.clone(), forbid: vec![BuildingClass::Works.name().into()], ..Default::default() }, COMFORT),
                (format!("A limit on nuisance {noun}"), ZoneDef { name: format!("clean {noun}"), where_: wh.clone(), nuisance_max: Some(0.5), ..Default::default() }, COMFORT),
                (format!("Low building {noun}"), ZoneDef { name: format!("low {noun}"), where_: wh.clone(), max_storeys: Some(2), ..Default::default() }, CUSTOM),
                (format!("Homes only {noun}"), ZoneDef { name: format!("homes {noun}"), where_: wh.clone(), allow: vec![BuildingClass::Dwelling.name().into()], ..Default::default() }, CUSTOM),
            ];
            for (title, z, aims) in zones { self.add(&title, vec![Clause::Zone(z)], aims, 0.0, 0.0); }
        }
        // The lines of the districts: equal, or drawn to favour a group the drafter is of.
        let under = self.jname.clone();
        let n = districts.len() as u32;
        for count in [n.max(2), n + 1].into_iter().filter(|c| *c >= 2) {
            self.add(&format!("{count} equal districts"), vec![Clause::Districts(DistrictsDef { under: under.clone(), scheme: Scheme::Equal { count, by: Measure::People } })], FAIR, 0.0, 0.0);
        }
        let me = self.p;
        let mut favour: Vec<String> = ["owns_home", "!owns_home", "is_owner", "wealth_percentile >= 50", "wealth_percentile < 50", "immigrant", "!immigrant"].iter().map(|s| s.to_string()).collect();
        if let Some(pt) = w.person(me).civic.party.and_then(|x| w.polity.party(x)) { favour.push(format!("party == \"{}\"", pt.name)); }
        for f in favour.into_iter().filter(|f| scope::person_bool(w, f, me, false)) {
            let count = n.max(3);
            // A say in more seats is worth something to anyone who cares to be heard.
            let stake = 0.01 + 0.02 * w.person(me).prefs[Pref::Esteem];
            self.add(&format!("Districts drawn anew ({count})"), vec![Clause::Districts(DistrictsDef { under: under.clone(), scheme: Scheme::Drawn { count, favour: f } })], NONE, 0.0, stake);
        }
    }

    fn plans(&mut self) {
        let w = self.w;
        let fine = fmt(round2(3.0 * self.col));
        for (g, price) in self.traded.clone().into_iter().take(4) {
            let gname = self.good_name(g);
            let makers = w.firms.iter().filter(|f| f.open && f.sold_yesterday.iter().any(|(x, _)| *x == g)).count().max(1) as f32;
            let weekly = w.stats.sold[g.ix()] * DAYS_PER_WEEK as f32 / makers;
            for (k, pk) in [(1.0, 0.8), (1.3, 1.0)] {
                let p = PlanDef { label: format!("plan for {gname}"), for_: format!("makes(\"{gname}\")"), good: gname.clone(), quota: fmt(round2((weekly * k).max(1.0))), price: if pk < 1.0 { fmt(round2(price * pk)) } else { String::new() }, sanction: Sanction { fine: fine.clone(), ..Default::default() } };
                self.add(&format!("A plan for {gname}"), vec![Clause::Plan(p)], COMFORT, 0.0, 0.0);
            }
        }
    }

    // ---------------------------------------------------------------- what stands

    /// What one clause commits the treasury to, coins a day.
    fn outlay(&mut self, c: &Clause) -> f32 {
        match c {
            Clause::Transfer(t) => lit(&t.amount).map(|a| a * self.count(&t.who) / period_days(t.period)).unwrap_or(0.0),
            Clause::Research { per_day, .. } => *per_day,
            Clause::Agency(a) => if a.budget > 0.0 { a.budget } else { a.staff as f32 * self.day_wage },
            Clause::PublicWorks(pw) => pw.jobs as f32 * pw.wage.max(self.hour) * 8.0,
            Clause::Clerks { count, wage } => *count as f32 * wage.max(self.hour) * 8.0,
            _ => 0.0,
        }
    }

    /// Changes to the numbers in statutes in force: the statute reissued with one number moved, and the old struck.
    fn amendments(&mut self) {
        let w = self.w;
        let here = self.jur;
        for s in w.statutes.iter().filter(|s| s.is_active() && s.jur == here && !s.is_constitutional() && s.clauses.len() <= 6) {
            if in_question(w, s.id) { continue; }
            let view = super::voters::view_of(w, self.p, s.id).unwrap_or(0.0);
            for (i, c) in s.clauses.iter().enumerate() {
                let mut variants: Vec<(Clause, f32, bool)> = Vec::new();
                for k in [0.5f32, 1.5] {
                    let up = k > 1.0;
                    match c {
                        Clause::Levy(l) => if let Some(r) = lit(&l.rate) {
                            let nr = round2(r * k * 1000.0) / 1000.0;
                            let nl = Levy { rate: fmt(nr), ..l.clone() };
                            let cost = self.revenue(l) - self.revenue(&nl);
                            variants.push((Clause::Levy(nl), cost, up));
                        },
                        Clause::Transfer(t) => if let Some(a) = lit(&t.amount) {
                            let cost = (round2(a * k) - a) * self.count(&t.who) / period_days(t.period);
                            variants.push((Clause::Transfer(Transfer { amount: fmt(round2(a * k)), ..t.clone() }), cost, up));
                        },
                        Clause::Subsidy(u) => if let Some(f) = lit(&u.fraction) { let nf = round2(f * k).min(1.0); if nf != f { variants.push((Clause::Subsidy(Subsidy { fraction: fmt(nf), ..u.clone() }), 0.0, up)); } },
                        Clause::Price(p) => {
                            let m = if up { 1.15 } else { 0.85 };
                            if let Some(x) = lit(&p.max) { variants.push((Clause::Price(PriceRule { max: fmt(round2(x * m)), ..p.clone() }), 0.0, !up)); }
                            if let Some(x) = lit(&p.min) { variants.push((Clause::Price(PriceRule { min: fmt(round2(x * m)), ..p.clone() }), 0.0, up)); }
                        }
                        Clause::Conduct(d) => if let Some(f) = lit(&d.sanction.fine) { if f > 0.0 { variants.push((Clause::Conduct(Conduct { sanction: Sanction { fine: fmt(round2(f * k)), ..d.sanction.clone() }, ..d.clone() }), 0.0, up)); } },
                        Clause::Research { field, per_day } => variants.push((Clause::Research { field: field.clone(), per_day: round2(per_day * k) }, per_day * (k - 1.0), up)),
                        Clause::Agency(a) => {
                            let ns = if up { a.staff + 1 } else { a.staff.saturating_sub(1) };
                            if ns != a.staff && ns > 0 { variants.push((Clause::Agency(AgencyDef { staff: ns, ..a.clone() }), (ns as f32 - a.staff as f32) * self.day_wage, up)); }
                            if a.budget > 0.0 { variants.push((Clause::Agency(AgencyDef { budget: round2(a.budget * k), ..a.clone() }), a.budget * (k - 1.0), up)); }
                        }
                        _ => {}
                    }
                }
                // What the law says of a shortfall, turned: arrears for a cut, or the other way.
                if let Clause::Transfer(t) = c {
                    let other = if t.shortfall == Shortfall::Arrears { Shortfall::Prorate } else { Shortfall::Arrears };
                    variants.push((Clause::Transfer(Transfer { shortfall: other, ..t.clone() }), 0.0, other == Shortfall::Arrears));
                }
                let pays = s.clauses.iter().any(|c| matches!(c, Clause::Transfer(_)));
                for (clause, cost, further) in variants {
                    // Whether they look to carry it further or to draw it back goes by how they have found it.
                    let lean = 0.02 * view * if further { 1.0 } else { -1.0 };
                    let mut clauses = s.clauses.clone();
                    clauses[i] = clause;
                    clauses.push(Clause::Repeal { statutes: vec![s.id] });
                    let base = s.title.trim_end_matches(" (amended)");
                    self.add(&format!("{base} (amended)"), clauses, NONE, cost, lean);
                    if let Some(c) = self.out.last_mut() {
                        c.amends = Some(s.id);
                        if pays { c.pr.statute.stats.unpaid = law::expected_unpaid(w, &c.pr.statute); }
                    }
                }
            }
        }
    }

    fn repeals(&mut self) {
        let w = self.w;
        let here = self.jur;
        for s in w.statutes.iter().filter(|s| s.is_active() && s.jur == here) {
            if in_question(w, s.id) { continue; }
            let binds = s.clauses.iter().any(|c| matches!(c, Clause::Conduct(_) | Clause::Instrument(_) | Clause::Price(_) | Clause::Zone(_) | Clause::Plan(_)));
            let aims: &'static [(Pref, f32)] = if binds { LIBERTY } else { NONE };
            let brings: f32 = s.clauses.iter().map(|c| match c { Clause::Levy(l) => self.revenue(l), _ => 0.0 }).sum();
            let costs: f32 = s.clauses.iter().map(|c| self.outlay(c)).sum();
            let crowd = super::unrest::protest_against(w, s.id);
            self.out.push(Cand { pr: Proposal { kind: BillKind::Repeal, statute: s.clone(), target: Some(s.id) }, aims, cost: brings - costs, extra: 0.05 * crowd, score: 0.0, amends: None, material: 0.0 });
        }
    }

    // ---------------------------------------------------------------- the frame of government

    fn constitution(&mut self, care: &[(PersonId, f32)]) {
        let w = self.w;
        let here = self.jur;
        let me = Actor::Person(self.p);
        let prefs = w.person(self.p).prefs;
        let jur = w.polity.jur(here).clone();
        let open = Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() };
        // What a change of franchise means to those they care about: voices gained less voices lost.
        let voices = |old: &str, new: &str| -> f32 { care.iter().map(|(q, wt)| wt * ((scope::person_bool(w, new, *q, false) as i32 - scope::person_bool(w, old, *q, false) as i32) as f32)).sum::<f32>() * 0.03 };
        let franchises: [(&str, &str); 4] = [("is_adult", "every adult"), ("is_adult && owns_home", "adults who own their home"), ("is_adult && wealth_percentile >= 50", "adults of the richer half"), ("age >= 25", "those of twenty-five and over")];
        for o in w.polity.offices.iter().filter(|o| !o.abolished && o.jur == here) {
            let mine = o.holder == Some(me);
            let name = o.def.name.clone();
            match &o.def.selection {
                Selection::Election { method, franchise, weight, candidacy } => {
                    for (f, noun) in franchises {
                        if f == franchise { continue; }
                        let sel = Selection::Election { method: *method, franchise: f.to_string(), weight: weight.clone(), candidacy: candidacy.clone() };
                        self.add(&format!("The {name} to be elected by {noun}"), vec![Clause::Office(OfficeDef { selection: sel, holder: "keep".into(), ..o.def.clone() })], REFORM, 0.0, voices(franchise, f));
                    }
                }
                _ => {
                    let info = super::office::seat_info(w, SeatRef::Office(o.id));
                    let stake = if mine { -0.1 } else { 0.03 * info.map(|i| super::office::worth_base(w, self.p, &i).max(0.0)).unwrap_or(0.0) };
                    let term = if o.def.term_days == 0 { DAYS_PER_YEAR } else { o.def.term_days };
                    self.add(&format!("Election of the {name}"), vec![Clause::Office(OfficeDef { selection: open.clone(), term_days: term, holder: "keep".into(), ..o.def.clone() })], REFORM, 0.0, stake);
                }
            }
            if mine {
                for k in [1.0f32, -1.0] {
                    let pay = round2((o.def.salary + k * 0.5 * self.col).max(0.0));
                    if pay == o.def.salary { continue; }
                    let gain = 0.3 * (pay - o.def.salary) / decide::daily_scale(w, self.p);
                    self.add(&format!("The pay of the {name}"), vec![Clause::Office(OfficeDef { salary: pay, holder: "keep".into(), ..o.def.clone() })], NONE, pay - o.def.salary, gain);
                }
            }
        }
        for b in w.polity.bodies.iter().filter(|b| !b.abolished && b.jur == here) {
            let name = b.def.name.clone();
            if let Selection::Election { method, franchise, weight, candidacy } = &b.def.selection {
                for (f, noun) in franchises {
                    if f == franchise { continue; }
                    let sel = Selection::Election { method: *method, franchise: f.to_string(), weight: weight.clone(), candidacy: candidacy.clone() };
                    self.add(&format!("The {name} to be elected by {noun}"), vec![Clause::Body(BodyDef { selection: sel, ..b.def.clone() })], REFORM, 0.0, voices(franchise, f));
                }
                for m in [VoteMethod::PROPORTIONAL, VoteMethod::Ranked, VoteMethod::Approval] {
                    if m == *method { continue; }
                    let sel = Selection::Election { method: m, franchise: franchise.clone(), weight: weight.clone(), candidacy: candidacy.clone() };
                    self.add(&format!("A new way of electing the {name}"), vec![Clause::Body(BodyDef { selection: sel, ..b.def.clone() })], FAIR, 0.0, 0.0);
                }
            } else {
                self.add(&format!("Election of the {name}"), vec![Clause::Body(BodyDef { selection: open.clone(), term_days: if b.def.term_days == 0 { DAYS_PER_YEAR } else { b.def.term_days }, ..b.def.clone() })], REFORM, 0.0, 0.0);
            }
        }
        // A council where there is none: beside the present government, or in its place.
        if !jur.procedure.proposers.is_empty() && !w.polity.bodies.iter().any(|b| !b.abolished && b.jur == here) {
            let adults = self.count("is_adult") as u32;
            let seats = (adults / 40).clamp(3, 9) | 1;
            let council: Option<BodyDef> = serde_json::from_value(serde_json::json!({
                "name": "Council", "seats": seats, "selection": { "by": "election", "method": "plurality", "franchise": "is_adult", "weight": "1", "candidacy": "is_adult" },
                "term_days": DAYS_PER_YEAR / 4, "eligibility": "is_adult",
            })).ok();
            if let Some(council) = council {
                // A seat at the table is worth what a seat is to them, at their chances.
                let seat = 0.02 * (0.35 * prefs[Pref::Esteem] - 0.1 - 0.35 * prefs[Pref::Leisure]).max(0.0) + 0.01 * prefs[Pref::Autonomy];
                let mut proposers = jur.procedure.proposers.clone();
                proposers.push(Proposer::Body { name: "Council".into() });
                let mut steps = vec![Step::Body { name: "Council".into(), threshold: 0.5 }];
                steps.extend(jur.procedure.steps.iter().cloned());
                self.add("A Council beside the present government", vec![Clause::Body(council.clone()), Clause::Procedure(ProcedureDef { proposers, steps, ..jur.procedure.clone() })], REFORM, 0.0, seat);
                self.add("Lawmaking by an elected Council", vec![Clause::Body(council), Clause::Procedure(ProcedureDef { proposers: vec![Proposer::Body { name: "Council".into() }], steps: vec![Step::Body { name: "Council".into(), threshold: 0.5 }], veto: None, ..jur.procedure.clone() })], REFORM, 0.0, seat);
            }
        }
        if !jur.procedure.proposers.is_empty() && !jur.procedure.steps.iter().any(|s| matches!(s, Step::Referendum { .. })) {
            let mut steps = jur.procedure.steps.clone();
            steps.push(Step::Referendum { franchise: "is_adult".into(), weight: "1".into(), threshold: 0.5, turnout: 0.25 });
            let mut proposers = jur.procedure.proposers.clone();
            if !proposers.iter().any(|p| matches!(p, Proposer::Initiative { .. })) { proposers.push(Proposer::Initiative { franchise: "is_adult".into(), signatures: 0.1 }); }
            self.add("Laws to be confirmed by the people", vec![Clause::Procedure(ProcedureDef { proposers, steps, ..jur.procedure.clone() })], REFORM, 0.0, 0.01 * prefs[Pref::Autonomy] - 0.01 * prefs[Pref::Leisure]);
        }
    }
}

// ------------------------------------------------------------ the search

/// The matters (`subject`) that statutes in force in `jur`, and bills before it to enact one, already deal with.
fn treated(w: &World, jur: JurId) -> Vec<String> {
    let pending = w.polity.bills.iter().filter(|b| b.kind == BillKind::Enact && b.jur == jur && !matches!(b.state, BillState::Passed | BillState::Failed { .. })).map(|b| &b.statute);
    w.statutes.iter().filter(|s| s.is_active() && s.jur == jur).chain(pending).flat_map(|s| s.clauses.iter().filter_map(subject)).collect()
}

/// Everything this person might propose in `jur`, screened and ranked, best first; scores are in wellbeing.
fn search(w: &World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool, care: &[(PersonId, f32)]) -> Vec<Cand> {
    if jur.ix() >= w.polity.jurisdictions.len() || p.ix() >= w.persons.len() { return Vec::new(); }
    let mut g = Gen::new(w, p, jur);
    if ordinary {
        g.levies();
        g.spends();
        g.borrowing();
        g.rules();
        g.land();
        g.plans();
        g.amendments();
    }
    g.repeals();
    if constitutional { g.constitution(care); }
    let mut cands = std::mem::take(&mut g.out);
    cands.retain(|c| if c.pr.statute.is_constitutional() { constitutional } else { ordinary || c.pr.kind == BillKind::Repeal });
    // One statute on a matter at a time.
    let treated = treated(w, jur);
    cands.retain(|c| c.pr.kind != BillKind::Enact || c.amends.is_some() || !c.pr.statute.clauses.iter().filter_map(subject).any(|s| treated.contains(&s)));
    // What was tried not long ago and struck is remembered as the drafter took the town to think of it at the end
    // (`decide::perceived_approval`: their own view and what they heard around them).
    let day = w.day();
    let tried: Vec<(String, f32)> = w.statutes.iter().filter(|s| !s.is_active() && s.jur == jur && s.repealed_day.is_some_and(|d| day - d < TRIED))
        .flat_map(|s| { let seen = decide::perceived_approval(w, p, s.id); s.clauses.iter().filter_map(subject).map(move |x| (x, seen)) }).collect();
    if !tried.is_empty() {
        for c in cands.iter_mut().filter(|c| c.pr.kind == BillKind::Enact && c.amends.is_none()) {
            let was: f32 = c.pr.statute.clauses.iter().filter_map(subject).filter_map(|s| tried.iter().rev().find(|(t, _)| *t == s).map(|(_, a)| *a)).fold(0.0, f32::min);
            c.extra += 0.05 * was;
        }
    }
    // The treasury is not bottomless: what it can bear beyond what is committed. Spending it cannot bear must come
    // with a levy that covers it; a levy on its own is worth looking at when the treasury is failing.
    let room = headroom(w, jur);
    let short = room < 0.0 || w.polity.jur(jur).shortfall_today > 0.0;
    let need = if short { 0.01 + 0.03 * w.person(p).prefs[Pref::Community] } else { 0.0 };
    // The screen: what each draft aims to relieve of what weighs on their people, and principle.
    let load = burden(w, p, care);
    // And what would pay those they care for most catches their eye before what pays strangers (many drafts aim at the
    // same thing, and the screen would otherwise rank them by the order they were thought of). Each condition is read
    // once for those few.
    let few = heaviest(care, SCREEN_CARE);
    let few_ids: Vec<PersonId> = few.iter().map(|(q, _)| *q).collect();
    let mut touched: Vec<(String, f32)> = Vec::new();
    let mut nears: Vec<f32> = Vec::with_capacity(cands.len());
    for c in cands.iter_mut() {
        let prior: f32 = c.aims.iter().map(|(k, x)| load[*k as usize % N_PARTS] * x).sum::<f32>() * PRIOR;
        let repeal = c.pr.kind == BillKind::Repeal;
        let s = if repeal { c.pr.target.and_then(|t| w.statute(t)).unwrap_or(&c.pr.statute) } else { &c.pr.statute };
        let mut near = 0.0;
        if !repeal {
            for cl in &s.clauses {
                let who = match cl { Clause::Transfer(t) => &t.who, Clause::Subsidy(x) => &x.who, _ => continue };
                let hit = match touched.iter().find(|(e, _)| e == who) {
                    Some((_, h)) => *h,
                    None => { let h = few.iter().filter(|(q, _)| scope::person_bool(w, who, *q, false)).map(|(_, wt)| *wt).sum::<f32>(); touched.push((who.clone(), h)); h }
                };
                near += hit;
            }
        }
        c.score = prior + principle(w, p, s, repeal) + c.extra + if c.cost < 0.0 { need } else { 0.0 };
        // Only while screening: it says where they look, not what a draft is worth (that is reckoned below).
        c.score += NEAR * near;
        nears.push(NEAR * near);
    }
    // The most promising by the screen, and a few at a venture (different for each drafter and day), are reckoned.
    let mut order: Vec<usize> = (0..cands.len()).collect();
    order.sort_by(|a, b| cands[*b].score.partial_cmp(&cands[*a].score).unwrap_or(Ordering::Equal));
    let mut slots: Vec<Option<Cand>> = cands.into_iter().map(Some).collect();
    let mut cands: Vec<Cand> = Vec::with_capacity(order.len());
    for i in order { if let Some(mut c) = slots[i].take() { c.score -= nears[i]; cands.push(c); } }
    let salt = hash2(p.0 as u64 ^ 0x5EED, day as u64);
    let n = cands.len();
    let mut take: Vec<bool> = (0..n).map(|i| i < SCREEN).collect();
    for k in 0..VENTURE.min(n.saturating_sub(SCREEN)) {
        let i = SCREEN + (hash2(salt, k as u64) % (n - SCREEN) as u64) as usize;
        take[i] = true;
    }
    // Repeals are always looked at: what is lived under is what a person knows best.
    for (i, c) in cands.iter().enumerate() { if c.pr.kind == BillKind::Repeal { take[i] = true; } }
    let material_of = |c: &Cand| -> f32 {
        let repeal = c.pr.kind == BillKind::Repeal;
        let sign = if repeal { -1.0 } else { 1.0 };
        let s = if repeal { c.pr.target.and_then(|t| w.statute(t)).unwrap_or(&c.pr.statute) } else { &c.pr.statute };
        let flows = flows_of(w, s, &few_ids);
        sign * few.iter().zip(flows).map(|((q, wt), f)| wt * felt((f + blind_flow(w, *q, s)) / decide::daily_scale(w, *q))).sum::<f32>()
    };
    let is_levy = |c: &Cand| c.cost < 0.0 && c.amends.is_none() && c.pr.kind == BillKind::Enact && c.pr.statute.clauses.len() == 1 && matches!(c.pr.statute.clauses[0], Clause::Levy(_));
    let mut kept: Vec<Cand> = Vec::new();
    // Levies the screen passed over are kept aside: one may yet be wanted to pay for something.
    let mut spare: Vec<Cand> = Vec::new();
    for (i, mut c) in cands.into_iter().enumerate() {
        if !take[i] { if is_levy(&c) { spare.push(c); } continue; }
        c.material = material_of(&c);
        c.score += c.material;
        kept.push(c);
    }
    // Pair spending the treasury cannot bear with a levy that covers it: of those reckoned, or else of those passed
    // over that would raise enough (the least that would do first, a few of them reckoned now).
    spare.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(Ordering::Equal));
    let mut spare_score: Vec<Option<(f32, f32)>> = vec![None; spare.len()];
    let rank = |a: &&Cand, b: &&Cand| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal);
    let mut levies: Vec<&Cand> = kept.iter().filter(|c| is_levy(c)).collect();
    levies.sort_by(rank);
    let mut unfunded: Vec<&Cand> = kept.iter().filter(|c| c.cost > 0.0 && c.pr.kind == BillKind::Enact && c.amends.is_none() && c.cost > room).collect();
    unfunded.sort_by(rank);
    let mut paired = Vec::new();
    for s in unfunded.iter().take(3) {
        let need = s.cost - room.max(0.0);
        let mut cover: Vec<((f32, f32), &Cand)> = levies.iter().filter(|l| -l.cost >= need).take(3).map(|l| ((l.score, l.material), *l)).collect();
        if cover.len() < 3 {
            for j in (0..spare.len()).filter(|j| -spare[*j].cost >= need).take(SPARE_LEVIES) {
                let v = *spare_score[j].get_or_insert_with(|| { let m = material_of(&spare[j]); (spare[j].score + m, m) });
                cover.push((v, &spare[j]));
            }
            cover.sort_by(|a, b| b.0 .0.partial_cmp(&a.0 .0).unwrap_or(Ordering::Equal));
            cover.truncate(3);
        }
        for ((lscore, lmaterial), l) in cover {
            let mut st = s.pr.statute.clone();
            st.clauses.extend(l.pr.statute.clauses.iter().cloned());
            st.title = paired_title(&s.pr.statute.title, &l.pr.statute);
            // A stipend paid by the day out of a levy collected by the week, where the treasury cannot carry a week of
            // it: written to be paid as the levy comes in (what falls short owed as arrears), not cut short each week.
            let by_week = l.pr.statute.clauses.iter().any(|c| matches!(c, Clause::Levy(v) if law::collected_weekly(v.base)));
            if by_week && w.polity.jur(jur).treasury < s.cost * DAYS_PER_WEEK as f32 {
                for c in st.clauses.iter_mut() { if let Clause::Transfer(t) = c { if t.period != Period::Once { t.shortfall = Shortfall::Arrears; } } }
            }
            // The two together are read as one: the stipend counted at what the treasury's books say the levy and
            // what room there is will in fact pay (`law::expected_unpaid`), not at what it promises.
            st.stats.unpaid = law::expected_unpaid(w, &st);
            let mut c = Cand { pr: Proposal { kind: BillKind::Enact, statute: st, target: None }, aims: s.aims, cost: s.cost + l.cost, extra: s.extra + l.extra, score: (s.score - s.material) + (lscore - lmaterial), amends: None, material: 0.0 };
            c.material = material_of(&c);
            c.score += c.material;
            paired.push(c);
        }
    }
    for c in kept.iter_mut() {
        if c.cost > 0.0 && c.pr.kind == BillKind::Enact && c.cost > room { c.score = f32::NEG_INFINITY; }
    }
    kept.extend(paired);
    kept.retain(|c| c.score.is_finite());
    kept.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));
    kept
}

/// The longest title a statute may bear (`law::validate`).
const TITLE_MAX: usize = 80;

/// The title of a spending paired with the levy that pays for it: in full if the law allows a title that long, else
/// naming only the kind of levy, else the spending's own title (the clauses say the rest).
fn paired_title(spend: &str, levy: &Statute) -> String {
    let full = format!("{spend}, paid for by {}", levy.title.to_lowercase());
    if full.len() <= TITLE_MAX { return full; }
    let label = levy.clauses.iter().find_map(|c| match c { Clause::Levy(l) => Some(l.label.clone()), _ => None }).unwrap_or_default();
    let short = format!("{spend}, paid for by a {label}");
    if !label.is_empty() && short.len() <= TITLE_MAX { short } else { spend.to_string() }
}

/// Give a draft its final title and words.
fn finish(w: &World, p: PersonId, mut pr: Proposal) -> Proposal {
    if pr.kind != BillKind::Enact { return pr; }
    let s = &mut pr.statute;
    let struck: Vec<StatuteId> = s.clauses.iter().filter_map(|c| match c { Clause::Repeal { statutes } => Some(statutes.clone()), _ => None }).flatten().collect();
    let taken = |t: &str| w.statutes.iter().any(|x| x.is_active() && !struck.contains(&x.id) && x.title.eq_ignore_ascii_case(t))
        || w.polity.bills.iter().any(|b| b.kind == BillKind::Enact && !matches!(b.state, BillState::Passed | BillState::Failed { .. }) && b.statute.title.eq_ignore_ascii_case(t));
    if taken(&s.title) {
        let base = s.title.clone();
        for n in 2..50 { s.title = format!("{base} ({n})"); if !taken(&s.title) { break; } }
    }
    let lines = law::describe(w, s);
    if !lines.is_empty() { s.summary = lines.join(" "); }
    s.text = format!("{} proposes: {}", w.person(p).full_name(), s.summary);
    pr
}

/// The bill a person would most like to introduce in `jur` had they the right, and roughly what it is worth to them
/// in wellbeing by their first reckoning (their platform, if they stand). None if nothing is worth it to them.
pub fn platform(w: &World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool) -> Option<(Proposal, f32)> {
    let care = care_set(w, p);
    let best = search(w, p, jur, ordinary, constitutional, &care).into_iter().find(|c| c.pr.kind != BillKind::Enact || law::validate(w, &c.pr.statute).is_empty())?;
    if best.score <= 0.0 { return None; }
    let score = best.score;
    Some((finish(w, p, best.pr), score))
}

/// Everything a person would look at were they to draft in `jur` today, most promising first (nothing here has
/// been judged worth introducing).
pub fn survey(w: &World, p: PersonId, jur: JurId) -> Vec<Proposal> {
    let care = care_set(w, p);
    search(w, p, jur, true, true, &care).into_iter().map(|c| c.pr).collect()
}

/// Every draft the search would generate for this person in `jur` today, before any screening (ordinary and
/// constitutional alike). For tests and tools: what the clause space looks like from where they stand.
pub fn candidates(w: &World, p: PersonId, jur: JurId) -> Vec<Proposal> {
    if jur.ix() >= w.polity.jurisdictions.len() || p.ix() >= w.persons.len() { return Vec::new(); }
    let care = care_set(w, p);
    let mut g = Gen::new(w, p, jur);
    g.levies();
    g.spends();
    g.rules();
    g.land();
    g.plans();
    g.amendments();
    g.repeals();
    g.constitution(&care);
    g.out.into_iter().map(|c| c.pr).collect()
}

/// The search down to the few drafts worth weighing properly: promising past the bother, valid, not lately weighed.
fn finalists(w: &World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool, care: &[(PersonId, f32)]) -> Vec<Proposal> {
    let day = w.day();
    let least = bother(w, p);
    let mut offered = Vec::new();
    for c in search(w, p, jur, ordinary, constitutional, care).into_iter().take(SHORTLIST * 2) {
        if offered.len() >= FINALISTS || c.score <= least { break; }
        let key = key_of(&c.pr);
        if w.politics.weighed.iter().any(|(q, k, d)| *q == p && *k == key && day - *d < REMEMBERED) { continue; }
        let pr = finish(w, p, c.pr);
        if pr.kind == BillKind::Enact && !law::validate(w, &pr.statute).is_empty() { continue; }
        offered.push(pr);
    }
    offered
}

/// The finalists this person would put to forecast were they to sit down to draft in `jur` now. For tools.
pub fn shortlist(w: &World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool) -> Vec<Proposal> {
    let care = care_set(w, p);
    finalists(w, p, jur, ordinary, constitutional, &care)
}

/// What, if anything, this person would introduce in `jur` now: the search, the finalists, each weighed - by a
/// forecast had now (`forecast::now`) if `foresee`, else by first reckoning - and the best of them, if it is worth
/// the bother. Rights are not checked (`ordinary` and `constitutional` say what they could propose). For tests and
/// tools; the running town drafts through `morning`, with forecasts as jobs.
pub fn draft_for(w: &mut World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool, foresee: bool) -> Option<Proposal> {
    let care = care_set(w, p);
    let offered = finalists(w, p, jur, ordinary, constitutional, &care);
    let mut best: Option<(Proposal, f32)> = None;
    for pr in offered {
        let f = if foresee { Some(forecast::now(w, &change_of(&pr))) } else { None };
        let v = reading(w, p, &care, &pr, f.as_ref());
        if v > bother(w, p) && best.as_ref().is_none_or(|(_, b)| v > *b) { best = Some((pr, v)); }
    }
    best.map(|(pr, _)| pr)
}

// ------------------------------------------------------------ the drafting morning

/// Townspeople who may propose, with where.
fn legislators(w: &World) -> Vec<(PersonId, JurId)> {
    let day = w.day();
    let mut out: Vec<(PersonId, JurId)> = Vec::new();
    let fit = |p: PersonId| w.persons.get(p.ix()).is_some_and(|x| x.present && x.jailed_until.is_none()) && w.polity.player.possessing != Some(p);
    let add = |a: Actor, jur: JurId, out: &mut Vec<(PersonId, JurId)>| { if let Actor::Person(p) = a { if fit(p) && !out.iter().any(|(q, _)| *q == p) { out.push((p, jur)); } } };
    for j in w.polity.jurisdictions.iter().filter(|j| !j.dissolved) {
        for proc in [&j.procedure, &j.amend] {
            for pr in &proc.proposers {
                match pr {
                    Proposer::Body { name } => if let Some(b) = w.polity.body_by_name(j.id, name) { for m in w.polity.body(b).members() { add(m, j.id, &mut out); } },
                    Proposer::Office { name } => if let Some(o) = w.polity.office_by_name(j.id, name) { if let Some(h) = w.polity.office(o).holder { add(h, j.id, &mut out); } },
                    // Anyone may carry an initiative; once a week the two with most to complain of, of a few asked, try.
                    Proposer::Initiative { franchise, .. } => if day % DAYS_PER_WEEK as i32 == 2 {
                        let n = w.persons.len();
                        if n == 0 { continue; }
                        let mut v: Vec<(PersonId, f32)> = (0..48u64).map(|i| PersonId((hash2(day as u64, i ^ j.id.0 as u64) % n as u64) as u32))
                            .filter(|q| fit(*q) && w.is_adult(*q) && !w.polity.holds_any(Actor::Person(*q)) && scope::person_bool(w, franchise, *q, false))
                            .map(|q| (q, super::unrest::grievance(w, q))).filter(|(_, g)| *g > 0.0).collect();
                        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
                        v.dedup_by_key(|x| x.0);
                        for (q, _) in v.into_iter().take(2) { add(Actor::Person(q), j.id, &mut out); }
                    },
                }
            }
        }
    }
    for o in w.polity.offices.iter().filter(|o| !o.abolished && o.def.powers.contains(&Power::Decree)) {
        if let Some(h) = o.holder { add(h, o.jur, &mut out); }
    }
    // Where their right reaches below the jurisdiction they hold it in, some days they look to their own district.
    for e in out.iter_mut() {
        let Some(home) = w.home_jur_of(w.person(e.0).household) else { continue };
        if home != e.1 && w.polity.within(home, e.1) && hash2(e.0 .0 as u64, day as u64) % 3 == 0 && gov_can(w, e.0, home) { e.1 = home; }
    }
    out
}
fn gov_can(w: &World, p: PersonId, jur: JurId) -> bool { super::super::can_propose(w, Actor::Person(p), jur, false) }

/// Each morning: drafts commissioned yesterday are weighed and the best introduced; a few more sit down to draft;
/// weekly, removals are moved and challenges brought.
pub(super) fn morning(w: &mut World) {
    if w.is_fork() { return; }
    let day = w.day();
    let slot = w.slot;
    let (due, waiting): (Vec<Drafting>, Vec<Drafting>) = std::mem::take(&mut w.politics.drafting).into_iter().partition(|d| d.due <= slot);
    w.politics.drafting = waiting;
    for d in due { weigh(w, d); }
    crate::engine::probe("gov: draft weigh");
    w.politics.drafted.retain(|(p, d)| day - *d < DRAFT_EVERY * 4 && w.persons.get(p.ix()).is_some_and(|x| x.present));
    w.politics.weighed.retain(|(_, _, d)| day - *d < REMEMBERED);
    let mut cands = legislators(w);
    // Who sits down first goes round: nobody is always first in line.
    if !cands.is_empty() { let k = (hash2(day as u64, 0xD4AF) % cands.len() as u64) as usize; cands.rotate_left(k); }
    if !w.settings.npc_legislation { cands.clear(); }
    let mut sat = 0;
    for (p, jur) in cands {
        if sat >= DRAFTS_A_DAY { break; }
        let fallen = w.polity.bills.iter().filter(|b| b.sponsor == Actor::Person(p) && matches!(b.state, BillState::Failed { .. }) && day - b.introduced_day < REMEMBERED).count() as i32;
        // Some sit to it more often than others: those who care more for how things are run, less for their ease.
        let pr = w.person(p).prefs;
        let every = (DRAFT_EVERY as f32 * (0.6 + pr[Pref::Leisure] - 0.3 * pr[Pref::Community])).round().max(5.0) as i32 * (1 + fallen.min(3));
        if w.politics.drafted.iter().any(|(q, d)| *q == p && day - *d < every) { continue; }
        if w.politics.drafting.iter().any(|d| d.person == p) { continue; }
        if w.polity.bills.iter().any(|b| b.sponsor == Actor::Person(p) && !matches!(b.state, BillState::Passed | BillState::Failed { .. })) { continue; }
        // With the day's forecasts spent, drafting waits for another day (judged by first reckoning alone, a draft
        // looks better than its forecast would find it, and nearly every one would be brought).
        if !forecast::can_request(w) { break; }
        let ordinary = super::super::can_propose(w, Actor::Person(p), jur, false);
        let constitutional = super::super::can_propose(w, Actor::Person(p), jur, true);
        if !ordinary && !constitutional { continue; }
        sat += 1;
        w.politics.drafted.retain(|(q, _)| *q != p);
        w.politics.drafted.push((p, day));
        begin(w, p, jur, ordinary, constitutional);
    }
    if day % DAYS_PER_WEEK as i32 == 4 {
        removals(w);
        challenges(w);
    }
}

/// Sit down to draft: search, and put the finalists to forecast (read tomorrow morning).
fn begin(w: &mut World, p: PersonId, jur: JurId, ordinary: bool, constitutional: bool) {
    w.politics.tally.drafts_begun += 1;
    let care = care_set(w, p);
    let offered = finalists(w, p, jur, ordinary, constitutional, &care);
    if offered.is_empty() { w.politics.tally.nothing_worth_it += 1; return; }
    let due = (w.day() as u32 + 1) * SLOTS_PER_DAY;
    let mut with = Vec::new();
    for pr in offered {
        let job = forecast::try_request(w, change_of(&pr), due);
        if job.is_some() { w.politics.tally.forecasts_asked += 1; }
        with.push((pr, job));
    }
    w.politics.drafting.push(Drafting { person: p, jur, offered: with, due });
}

/// Read the forecasts for someone's finalists and introduce the best, if it is worth the bother to them.
fn weigh(w: &mut World, d: Drafting) {
    let p = d.person;
    if !w.persons.get(p.ix()).is_some_and(|x| x.present && x.jailed_until.is_none()) { return; }
    let care = care_set(w, p);
    let least = bother(w, p);
    let mut best: Option<(super::super::Proposal, f32)> = None;
    for (pr, job) in d.offered {
        let f = job.and_then(|j| forecast::take(w, j));
        let v = reading(w, p, &care, &pr, f.as_ref());
        if v > least && best.as_ref().is_none_or(|(_, b)| v > *b) { best = Some((pr, v)); } else {
            let key = key_of(&pr);
            let day = w.day();
            w.politics.weighed.push((p, key, day));
        }
    }
    let Some((pr, _)) = best else { w.politics.tally.nothing_worth_it += 1; return };
    // Someone else may have brought a bill on the same matter since they sat down to it (one statute on a matter
    // at a time): then theirs is not brought.
    if pr.kind == BillKind::Enact && !pr.statute.clauses.iter().any(|c| matches!(c, Clause::Repeal { .. })) {
        let jur = d.jur;
        let done = treated(w, jur);
        if pr.statute.clauses.iter().filter_map(subject).any(|s| done.contains(&s)) { w.politics.tally.nothing_worth_it += 1; return; }
    }
    let title = pr.statute.title.clone();
    let repeal = pr.kind == BillKind::Repeal;
    match super::super::introduce(w, pr.statute, Actor::Person(p), pr.kind, pr.target) {
        Ok(_) => {
            if repeal { w.politics.tally.repeals_introduced += 1; } else { w.politics.tally.introduced += 1; }
            w.note(p, "law", if repeal { format!("I proposed that \"{title}\" be repealed.") } else { format!("I laid \"{title}\" before the town.") });
        }
        Err(_) => w.politics.tally.refused += 1,
    }
}

/// Weekly: those who may move to remove a holder whom they rate badly, and who would sooner see anyone else there,
/// move it.
fn removals(w: &mut World) {
    let mut moves: Vec<(Actor, SeatRef, Option<Actor>)> = Vec::new();
    for o in w.polity.offices.iter().filter(|o| !o.abolished && !o.def.removal.is_empty() && o.holder.is_some()) {
        for pr in &o.def.removal_by {
            let movers: Vec<Actor> = match pr {
                Proposer::Office { name } => w.polity.office_by_name(o.jur, name).and_then(|x| w.polity.office(x).holder).into_iter().collect(),
                Proposer::Body { name } => w.polity.body_by_name(o.jur, name).map(|b| w.polity.body(b).members().take(12).collect()).unwrap_or_default(),
                Proposer::Initiative { .. } => Vec::new(),
            };
            for m in movers { if Some(m) != o.holder { moves.push((m, SeatRef::Office(o.id), None)); } }
        }
    }
    let mut moved = 0;
    for (mover, seat, member) in moves {
        if moved >= 2 { break; }
        let Actor::Person(p) = mover else { continue };
        if w.polity.player.possessing == Some(p) { continue; }
        let SeatRef::Office(o) = seat else { continue };
        let Some(Actor::Person(h)) = w.polity.office(o).holder else { continue };
        let pending = w.polity.bills.iter().any(|b| b.kind == BillKind::Remove && b.sponsor == mover && !matches!(b.state, BillState::Passed | BillState::Failed { .. }));
        if pending { continue; }
        let rate = super::voters::rate_candidate(w, p, h, true);
        // They move only when the holder has done them and theirs real harm, and moving is worth the trouble.
        if rate < -1.0 - 2.0 * w.person(p).prefs[Pref::Continuity] && super::super::move_removal(w, mover, seat, member).is_ok() {
            w.politics.tally.removals_moved += 1;
            moved += 1;
        }
    }
}

/// Weekly: where rights are written, a few of those most burdened by a statute bring it before the court.
fn challenges(w: &mut World) {
    let rights = w.statutes.iter().any(|s| s.is_active() && s.clauses.iter().any(|c| matches!(c, Clause::Right(_))));
    if !rights { return; }
    let n = w.persons.len();
    if n == 0 { return; }
    let day = w.day();
    let mut brought = 0;
    for i in 0..24u64 {
        if brought >= 2 { break; }
        let p = PersonId((hash2(day as u64 ^ 0xC0DE, i) % n as u64) as u32);
        if !w.persons[p.ix()].present || !w.is_adult(p) || w.polity.player.possessing == Some(p) { continue; }
        let Some((sid, weight)) = super::unrest::grudges(w, p).into_iter().next() else { continue };
        // A suit costs time and nerve: those who care for their own way, and are bold, bring one.
        let pr = w.person(p).prefs;
        if weight * (0.5 * pr[Pref::Autonomy] + 0.5 * pr[Pref::Risk]) < 0.3 { continue; }
        if super::super::bring_challenge(w, p, sid) { w.politics.tally.challenges += 1; brought += 1; }
    }
}
