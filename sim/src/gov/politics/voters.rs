//! How a person reads a change to the law, and how they rate candidates, lists and bills.
//!
//! One reading serves every purpose: a drafter's search, a voter's lean, a candidate's platform as a voter sees
//! it, a rebel's gain. It is what the change does to the people the reader cares about (themselves in full, kin as
//! far as they care for family, friends and townsfolk as far as they care for community), by a forecast where
//! one is to be had and by its first-order effect where not, plus what the reader holds to on principle
//! (liberty, order, fairness, custom) in the measure of their preferences. Nobody favours a change that hurts
//! them unless what they care for beyond themselves outweighs it.
use super::super::Proposal;
use super::*;
use crate::forecast::Forecast;
use crate::polity::{Actor, BillKind};
use crate::statute::*;
use crate::{decide, forecast, law, scope};
use std::cmp::Ordering;

/// How a first-order flow (coins a day, over the person's daily scale) is felt as a change in wellbeing: the same
/// curve the forecast's first-order reading uses, so that the two agree where both are had.
pub fn felt(days_of_income: f32) -> f32 { (days_of_income * 0.5).tanh() * 0.3 }

/// How far principle (liberty, order, fairness, custom) weighs beside interest, in wellbeing.
const PRINCIPLE: f32 = 0.025;
/// How far a change in the voter's own lot while the candidate sat moves the voter's rating of them.
const RECORD: f32 = 8.0;

/// Whose wellbeing enters a person's reckoning, and how heavily: themselves in full; household and close kin as
/// far as they care for family; their closest friends and a few townsfolk standing for the town at large as far as
/// they care for community. At most fifteen people.
pub fn care_set(w: &World, p: PersonId) -> Vec<(PersonId, f32)> {
    let Some(me) = w.persons.get(p.ix()) else { return Vec::new() };
    let mut out = vec![(p, 1.0)];
    let mut kin: Vec<PersonId> = w.households.get(me.household.ix()).map(|h| h.members.clone()).unwrap_or_default();
    kin.extend(me.spouse);
    kin.extend(me.mother);
    kin.extend(me.father);
    kin.extend(me.children.iter().copied());
    kin.retain(|k| *k != p && w.persons.get(k.ix()).is_some_and(|x| x.present));
    kin.sort();
    kin.dedup();
    kin.truncate(6);
    let fam = me.prefs[Pref::Family];
    let nk = kin.len().max(1) as f32;
    for k in &kin { out.push((*k, fam * decide::regard(w, p, *k) / nk.sqrt())); }
    let com = me.prefs[Pref::Community];
    let mut friends: Vec<(PersonId, f32)> = me.friends.iter().filter(|f| f.id != p && !kin.contains(&f.id) && w.persons.get(f.id.ix()).is_some_and(|x| x.present)).map(|f| (f.id, f.affinity)).collect();
    friends.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    friends.truncate(4);
    let nf = friends.len().max(1) as f32;
    for (f, _) in &friends { out.push((*f, 0.5 * com * decide::regard(w, p, *f) / nf.sqrt())); }
    // A few townsfolk stand for the town at large: the same few for the same person, found without walking everyone.
    let n = w.persons.len();
    if n > 0 && com > 0.0 {
        let mut picked = 0;
        for i in 0..4u64 {
            let mut ix = (hash2(p.0 as u64, i) % n as u64) as usize;
            for _ in 0..8 {
                let q = &w.persons[ix];
                if q.present && !out.iter().any(|(x, _)| *x == q.id) { out.push((q.id, 0.5 * com / 2.0)); picked += 1; break; }
                ix = (ix + 1) % n;
            }
        }
        // (Each of the four stands for a quarter of the town: their weights were set as halves, so halve again.)
        let len = out.len();
        for e in out[len - picked..].iter_mut() { e.1 *= 0.5; }
    }
    out
}

pub(crate) fn hash2(a: u64, b: u64) -> u64 {
    let mut h = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_add(0x632B_E59B_D9B4_E019);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    h
}

/// The few in a care set who weigh most: a cheaper stand-in for the whole when screening many drafts.
pub fn heaviest(care: &[(PersonId, f32)], k: usize) -> Vec<(PersonId, f32)> {
    let mut v = care.to_vec();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    v.truncate(k);
    v
}

/// What a person spends a day on a good, going by what they remember buying.
pub fn spend_on(w: &World, p: PersonId, g: crate::codex::GoodId) -> f32 {
    let Some(per) = w.persons.get(p.ix()) else { return 0.0 };
    let oldest = per.wishes.iter().map(|x| x.day).min().unwrap_or(w.day());
    let span = (w.day() - oldest + 1).max(1) as f32;
    per.wishes.iter().filter(|x| x.action == Action::Buy && x.good == Some(g)).map(|x| x.price * x.quantity).sum::<f32>() / span
}

/// Statutes a draft would strike (its `Repeal` clauses), and the draft without them.
fn struck_of(s: &Statute) -> Vec<StatuteId> { s.clauses.iter().filter_map(|c| match c { Clause::Repeal { statutes } => Some(statutes.clone()), _ => None }).flatten().collect() }

/// The first-order flow of a statute to one person, coins a day (a statute that strikes others taken net of them).
pub fn flow(w: &World, q: PersonId, s: &Statute) -> f32 {
    let struck = struck_of(s);
    if struck.is_empty() { return law::direct_impact(w, q, s); }
    let mut t = s.clone();
    t.clauses.retain(|c| !matches!(c, Clause::Repeal { .. }));
    let mut v = law::direct_impact(w, q, &t);
    for old in struck.iter().filter_map(|id| w.statute(*id)).filter(|o| o.is_active()) { v -= law::direct_impact(w, q, old); }
    v
}

// integration:
/// `flow` for everyone at once, by person index (`law::direct_impacts`).
pub fn flows(w: &World, s: &Statute) -> Vec<f32> {
    let struck = struck_of(s);
    if struck.is_empty() { return law::direct_impacts(w, s); }
    let mut t = s.clone();
    t.clauses.retain(|c| !matches!(c, Clause::Repeal { .. }));
    let mut v = law::direct_impacts(w, &t);
    for old in struck.iter().filter_map(|id| w.statute(*id)).filter(|o| o.is_active()) {
        for (x, y) in v.iter_mut().zip(law::direct_impacts(w, old)) { *x -= y; }
    }
    v
}

/// `flow` for a few at once, in their order: what is reckoned over the whole town for one (who else wants to
/// steal, who else is out of work) is reckoned once for them all (`law::direct_impacts_of`).
pub fn flows_of(w: &World, s: &Statute, who: &[PersonId]) -> Vec<f32> {
    let struck = struck_of(s);
    if struck.is_empty() { return law::direct_impacts_of(w, s, who); }
    let mut t = s.clone();
    t.clauses.retain(|c| !matches!(c, Clause::Repeal { .. }));
    let mut v = law::direct_impacts_of(w, &t, who);
    for old in struck.iter().filter_map(|id| w.statute(*id)).filter(|o| o.is_active()) {
        for (x, y) in v.iter_mut().zip(law::direct_impacts_of(w, old, who)) { *x -= y; }
    }
    v
}

/// The first-order effect of a statute on those someone cares about, in wellbeing.
pub fn first_order(w: &World, care: &[(PersonId, f32)], s: &Statute) -> f32 {
    care.iter().map(|(q, wt)| wt * felt(flow(w, *q, s) / decide::daily_scale(w, *q))).sum()
}

/// The jurisdiction a draft is for.
fn jur_of(w: &World, s: &Statute) -> JurId { if s.jurisdiction.trim().is_empty() { w.polity.town } else { w.polity.jur_by_name(&s.jurisdiction).unwrap_or(w.polity.town) } }

/// Does a jurisdiction's law reach where this household lives?
fn reaches_home(w: &World, h: HouseholdId, jur: JurId) -> bool {
    match w.home_jur_of(h) { Some(j) => w.polity.within(j, jur), None => jur == w.polity.town }
}

/// What first-order reckoning cannot see, read off the person's own circumstances, in coins a day: what an
/// agency's works, stores and services, a plan, a zone or a redrawing of districts would do for them. Bounded by
/// the clause (works looked at are capped).
pub fn blind_flow(w: &World, q: PersonId, s: &Statute) -> f32 {
    let Some(per) = w.persons.get(q.ix()) else { return 0.0 };
    let h = per.household;
    let jur = jur_of(w, s);
    if !reaches_home(w, h, jur) { return 0.0; }
    let adults = w.adults_of(h).len().max(1) as f32;
    let mut v = 0.0;
    for c in &s.clauses {
        match c {
            Clause::Agency(def) => for t in &def.tasks { v += task_flow(w, q, h, jur, t, adults); },
            Clause::PublicWorks(pw) if pw.project == Project::Amenities => v += upkeep_flow(w, h, jur, &[]) / adults,
            Clause::Plan(pl) => if let Some(g) = w.codex.good_named(&pl.good) {
                let market = crate::economy::market_price(w, g);
                let price = scope::town_num(w, &pl.price, None, market);
                if price > 0.0 && price < market { v += spend_on(w, q, g) * (1.0 - price / market); }
                // The owner of a maker bound by it sells below the market.
                for f in w.firms.iter().filter(|f| f.open && f.share_of(Owner::Household(h)) > 0.0) {
                    if scope::firm_bool(w, &pl.for_, f.id, false) && f.sold_yesterday.iter().any(|(x, _)| *x == g) {
                        let sold: f32 = f.sold_yesterday.iter().filter(|(x, _)| *x == g).map(|(_, n)| *n).sum();
                        v -= f.share_of(Owner::Household(h)) * sold * (market - price.min(market)) / adults;
                    }
                }
            },
            Clause::Zone(z) => {
                // A rule on what may stand near one's home is worth something to those who live there; a rule on
                // land one owns costs its owner what it forbids them to do with it.
                if let Some(home) = w.home_unit_of(h).map(|u| w.buildings[w.units[u.ix()].building.ix()].parcel) {
                    if scope::parcel_bool(w, &z.where_, home, false) && (!z.forbid.is_empty() || z.nuisance_max.is_some()) { v += 0.05 * w.stats.cost_of_living.max(0.1); }
                }
                let owned = w.households[h.ix()].holdings.parcels.iter().take(12).filter(|pc| scope::parcel_bool(w, &z.where_, **pc, false)).count() as f32;
                v -= owned * 0.02 * w.stats.cost_of_living.max(0.1) * if z.max_storeys.is_some() || z.max_units.is_some() || !z.forbid.is_empty() { 1.0 } else { 0.3 };
            }
            Clause::Research { field, per_day } => v += research_flow(w, q, field, *per_day),
            _ => {}
        }
    }
    v
}

/// What upkeep of the jurisdiction's works (or the named types) is worth to a household a day: the works'
/// worth to them, of which upkeep saves a part. At most twelve works looked at.
fn upkeep_flow(w: &World, h: HouseholdId, jur: JurId, types: &[String]) -> f32 {
    let Some(j) = w.polity.jurisdictions.get(jur.ix()) else { return 0.0 };
    j.holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing && w.codex.building(b.kind).class == crate::codex::BuildingClass::Infra)
        .filter(|b| types.is_empty() || types.iter().any(|t| w.codex.building(b.kind).name.eq_ignore_ascii_case(t)))
        .take(12).map(|b| 0.5 * crate::public::worth_to(w, h, b.id)).sum()
}

/// What a work of this type put up somewhere in the jurisdiction would be worth to a household a day: as one
/// already standing is worth to them, if there is one; else what it would spare them of the hazards it shields.
fn new_work_flow(w: &World, h: HouseholdId, kind: crate::codex::BuildingTypeId) -> f32 {
    if let Some(b) = w.buildings.iter().find(|b| b.standing && b.kind == kind) { return crate::public::worth_to(w, h, b.id); }
    let t = w.codex.building(kind);
    let wealth = w.households.get(h.ix()).map(|x| x.wealth.max(0.0)).unwrap_or(0.0);
    let mut v = 0.0;
    for e in &t.serves {
        match *e {
            crate::codex::Effect::Shield { hazard, factor } => if let Some(def) = w.codex.hazards.get(hazard.ix()) {
                let chance = def.chance.iter().sum::<f32>() / def.chance.len().max(1) as f32;
                v += chance * def.severity * (1.0 - factor).max(0.0) * (0.02 * wealth + 2.0 * w.stats.cost_of_living.max(0.1));
            },
            crate::codex::Effect::Amenity { factor } => v += (factor - 1.0).max(0.0) * 0.5 * w.stats.cost_of_living.max(0.1),
            _ => {}
        }
    }
    // A work serving the whole town reaches everyone; one with a short reach serves only some.
    if t.reach > 0 { v *= 0.5; }
    v
}

/// What research on a subject is worth to someone a day: to a scholar of the field, work; to anyone, as far as
/// they look ahead, a share in what may come of it.
fn research_flow(w: &World, q: PersonId, subject: &str, per_day: f32) -> f32 {
    let per = w.person(q);
    let field = w.codex.field_named(subject).or_else(|| w.codex.tech_named(subject).map(|t| w.codex.tech(t).field));
    let mut v = 0.0;
    if let Some(f) = field {
        let scholars = w.codex.field(f).scholars;
        if w.skill_of(q, scholars) > 0.3 && scholars != w.codex.common { v += 0.1 * per_day; }
    }
    v + 0.03 * per.prefs[Pref::Patience] * w.stats.cost_of_living.max(0.1)
}

fn task_flow(w: &World, q: PersonId, h: HouseholdId, jur: JurId, t: &Task, adults: f32) -> f32 {
    let col = w.stats.cost_of_living.max(0.1);
    match t {
        Task::Upkeep { works } => upkeep_flow(w, h, jur, works) / adults,
        // What monetary policy will do to a household is not read off the statute.
        Task::Policy { .. } => 0.0,
        Task::Build { building, count, .. } => {
            let kind = if building.trim().is_empty() { Some(w.codex.landmarks.house) } else { w.codex.building_named(building) };
            let Some(kind) = kind else { return 0.0 };
            match w.codex.building(kind).class {
                crate::codex::BuildingClass::Infra => *count as f32 * new_work_flow(w, h, kind) / adults,
                crate::codex::BuildingClass::Dwelling => {
                    // More houses: a roof for those without one of their own, and lower rents; less for landlords.
                    let housed = matches!(w.households[h.ix()].housing, Housing::Unit { .. }) && w.home_unit_of(h).is_some_and(|u| w.unit_owner(u) == Owner::Household(h));
                    let landlord = crate::housing::is_landlord(w, Owner::Household(h));
                    (if housed { 0.0 } else { 0.08 * col }) - if landlord { 0.05 * col } else { 0.0 }
                }
                _ => 0.0,
            }
        }
        Task::Operate { recipes, pricing } => {
            let off = match pricing { Pricing::Free => 1.0, Pricing::Cost => 0.35, Pricing::Set { .. } => 0.25, Pricing::Market => 0.05 };
            let mut v = 0.0;
            for r in recipes.iter().filter_map(|r| w.codex.recipe_named(r)) {
                for (g, _) in &w.codex.recipe(r).outputs {
                    v += off * spend_on(w, q, *g);
                    // A rival maker's owners lose custom.
                    let own: f32 = w.firms.iter().filter(|f| f.open && f.share_of(Owner::Household(h)) > 0.0).map(|f| f.share_of(Owner::Household(h)) * f.sold_yesterday.iter().filter(|(x, _)| x == g).map(|(_, n)| *n).sum::<f32>()).sum();
                    v -= off * own * crate::economy::market_price(w, *g) / adults;
                }
            }
            v
        }
        Task::Stock { .. } => 0.0,
        Task::Distribute { good, quantity, who } => match w.codex.good_named(good) {
            Some(g) if scope::person_bool(w, who, q, false) => scope::person_num(w, quantity, q, 0.0).max(0.0) * crate::economy::market_price(w, g),
            _ => 0.0,
        },
        Task::Lend { who, .. } => if scope::person_bool(w, who, q, false) && w.hh_of(q).loans.is_empty() { 0.02 * col } else { 0.0 },
        Task::Research { subject } => research_flow(w, q, subject, 1.0),
        Task::Bank { .. } | Task::Enforce { .. } | Task::Clerk | Task::Inspect => 0.0,
    }
}

/// What the reader holds to on principle about a change, in wellbeing: liberty against rules that command and
/// watch; order for them; fairness against rules that set people apart and for what is given to those with
/// least; custom against change. Read from what the clauses are, not from whom they touch.
pub fn principle(w: &World, p: PersonId, s: &Statute, repeal: bool) -> f32 {
    let pr = w.person(p).prefs;
    let (mut liberty, mut order, mut fair, mut custom, mut kin, mut keep) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for c in &s.clauses {
        match c {
            Clause::Conduct(k) => {
                // Forbidding what wrongs others takes little liberty anyone holds dear, and keeps what one has.
                let wrongs = k.mode == Mode::Forbid && matches!(k.action, Action::Steal | Action::Bribe | Action::TakeBribe);
                liberty -= if wrongs { 0.2 } else { 1.0 };
                if wrongs && k.action == Action::Steal { keep += 0.6; } else if wrongs { fair += 0.3; }
                if matches!(k.action, Action::Steal | Action::Bribe | Action::TakeBribe | Action::BeOutside | Action::Protest) { order += 1.0; }
                if k.action == Action::HaveChild { kin -= 1.0; }
                if !is_everyone(&k.who) { fair -= 0.7; }
            }
            Clause::Instrument(i) => { if i.on { liberty -= 0.7; order += 0.7; } else { liberty += 0.7; order -= 0.5; } }
            Clause::Unit(_) => order += 1.0,
            Clause::Agency(a) => {
                if a.has_task(|t| matches!(t, Task::Enforce { .. })) { order += 1.0; liberty -= 0.3; }
                if a.has_task(|t| matches!(t, Task::Inspect | Task::Clerk)) { fair += 0.4; }
            }
            Clause::Transfer(t) => if !is_everyone(&t.who) { fair += 0.5; },
            Clause::Levy(l) => if l.rate.contains('?') || l.rate.contains("amount") { fair += 0.5; },
            Clause::Status(_) => fair -= 0.4,
            Clause::Event(e) => if e.effects.iter().any(|x| matches!(x, Effect::Pay { .. })) && matches!(e.trigger, Trigger::Event { event: EventKind::Birth }) { kin += 0.6; if !is_everyone(&e.condition) { fair -= 0.5; } },
            Clause::Districts(d) => match &d.scheme { Scheme::Drawn { .. } => fair -= 1.0, Scheme::Equal { .. } => fair += 0.5, _ => {} },
            Clause::Property(_) => { custom -= 0.5; fair += 0.2; }
            Clause::Right(_) => liberty += 1.0,
            _ => {}
        }
    }
    custom -= 0.5 + 0.1 * s.clauses.len().min(5) as f32;
    let sign = if repeal { -1.0 } else { 1.0 };
    let mut v = sign * (pr[Pref::Autonomy] * liberty + pr[Pref::Security] * order + pr[Pref::Fairness] * fair + pr[Pref::Family] * kin + (0.5 + pr[Pref::Wealth]) * keep);
    // A change of custom grates whichever way it goes; striking a rule long lived under is a change too.
    if repeal {
        let age = s.enacted_day.map(|d| w.day() - d).unwrap_or(0);
        v += pr[Pref::Continuity] * if age > DAYS_PER_YEAR as i32 { -0.7 } else { 0.2 };
    } else {
        v += pr[Pref::Continuity] * custom;
    }
    PRINCIPLE * v
}

fn is_everyone(e: &str) -> bool { matches!(e.trim(), "" | "true" | "1") }

/// What someone has lived under a statute in force, by the views of those they care for (their opinions, `life`;
/// where none, the plain record of what it took or paid: `law::lived_impact`), in wellbeing.
pub fn lived(w: &World, care: &[(PersonId, f32)], sid: StatuteId) -> Option<f32> {
    let mut any = false;
    let mut v = 0.0;
    for (q, wt) in care {
        if let Some(o) = w.person(*q).opinion(sid) { v += wt * decide::felt_change(o); any = true; continue; }
        let l = law::lived_impact(w, *q, sid);
        if l != 0.0 { v += wt * felt(l / decide::daily_scale(w, *q)); any = true; }
    }
    any.then_some(v)
}

/// A person's reading of a proposal, against doing nothing, in wellbeing: the forecast as they perceive it (if
/// one is given and says anything about them and theirs) or else its first-order effect and what it would plainly
/// do for them; what they have lived under a statute it would strike; what they hold to on principle. `care` is
/// whom they reckon with (`care_set`, or a part of it when screening).
pub fn reading(w: &mut World, p: PersonId, care: &[(PersonId, f32)], pr: &Proposal, f: Option<&Forecast>) -> f32 {
    let repeal = pr.kind == BillKind::Repeal;
    let target = if repeal { pr.target.and_then(|t| w.statute(t)).cloned() } else { None };
    let s = target.as_ref().unwrap_or(&pr.statute);
    let sign = if repeal { -1.0 } else { 1.0 };
    let seen = f.map(|f| care.iter().map(|(q, wt)| wt * f.of(*q)).sum::<f32>()).filter(|v| *v != 0.0);
    let material = match seen {
        Some(v) => decide::perceive(w, p, v),
        None => sign * (first_order(w, care, s) + care.iter().map(|(q, wt)| wt * felt(blind_flow(w, *q, s) / decide::daily_scale(w, *q))).sum::<f32>()),
    };
    let mut v = material + principle(w, p, s, repeal);
    if let (true, Some(t)) = (repeal, target.as_ref()) {
        // What has been lived counts beside the reckoning; a crowd in the square against it is a reason of its own
        // for anyone the crowd might turn on.
        if let Some(l) = lived(w, care, t.id) { v = 0.5 * v + 0.5 * -l; }
        v += 0.2 * (1.0 - w.person(p).prefs[Pref::Risk]) * unrest::protest_against(w, t.id);
    }
    v
}

// ------------------------------------------------------------ alignment

/// One person's view of a statute in force: their opinion, or failing one what it has plainly done to them.
pub fn view_of(w: &World, p: PersonId, sid: StatuteId) -> Option<f32> {
    let per = w.person(p);
    if let Some(o) = per.opinion(sid) { return Some(o); }
    let l = law::lived_impact(w, p, sid);
    (l != 0.0).then(|| (4.0 * l / decide::daily_scale(w, p)).tanh())
}

pub fn alignment(w: &World, a: PersonId, b: PersonId) -> f32 {
    if a == b { return 1.0; }
    if a.ix() >= w.persons.len() || b.ix() >= w.persons.len() { return 0.0; }
    let (mut sum, mut n) = (0.0, 0);
    // The most recent forty statutes in force are enough to know a mind by.
    for s in w.statutes.iter().rev().filter(|s| s.is_active()).take(40) {
        if let (Some(x), Some(y)) = (view_of(w, a, s.id), view_of(w, b, s.id)) { sum += x * y; n += 1; }
    }
    let views = if n == 0 { 0.0 } else { sum / n as f32 };
    // Where views are few, what each wants out of life says something of how they would see a law.
    let (pa, pb) = (&w.person(a).prefs, &w.person(b).prefs);
    let (mut dot, mut na, mut nb) = (0.0, 0.0, 0.0);
    for k in 0..N_PARTS { let (x, y) = (pa.0[k] - 0.5, pb.0[k] - 0.5); dot += x * y; na += x * x; nb += y * y; }
    let kindred = if na > 1e-6 && nb > 1e-6 { dot / (na * nb).sqrt() } else { 0.0 };
    let k = (n as f32 / 6.0).min(1.0);
    (k * views + (1.0 - k) * 0.5 * kindred).clamp(-1.0, 1.0)
}

// ------------------------------------------------------------ candidates and lists

/// What a voter makes of a candidate's platform: the forecast commissioned for it if it is in, else its
/// first-order effect on the voter and their household.
fn platform_reading(w: &mut World, voter: PersonId, cand: PersonId) -> f32 {
    // (Read where they lie, not copied: every voter reads every candidate's, and a forecast holds a figure for
    // everyone in town.)
    // A party's candidates run on its platform.
    let author = super::parties::platform_author(w, cand);
    let Some(i) = w.politics.platforms.iter().rposition(|x| x.person == author) else { return 0.0 };
    let Some(pr) = w.politics.platforms[i].proposal.as_ref() else { return 0.0 };
    let care = heaviest(&care_set(w, voter), 4);
    let key = draft::key_of(pr);
    let repeal = pr.kind == BillKind::Repeal;
    let read = w.politics.platforms[i].job.and_then(|j| forecast::result(w, j)).map(|f| care.iter().map(|(q, wt)| wt * f.of(*q)).sum::<f32>());
    if let Some(v) = read {
        if v != 0.0 {
            // (`principle` reads the world as it stands; `perceive` only draws its noise.)
            let lean = principle(w, voter, &pr.statute, repeal);
            return decide::perceive(w, voter, v) + lean;
        }
    }
    let pr = w.politics.platforms[i].proposal.clone().expect("found above");
    let s = if repeal { pr.target.and_then(|t| w.statute(t)).cloned().unwrap_or(pr.statute.clone()) } else { pr.statute.clone() };
    let sign = if repeal { -1.0 } else { 1.0 };
    let mut v = 0.0;
    for (q, wt) in &care { v += wt * felt(cached_flow(w, key, *q, &s) / decide::daily_scale(w, *q)); }
    sign * v + principle(w, voter, &s, repeal)
}

/// How many statutes' first-order flows are kept for the day (`cached_flow`).
const IMPACTS_KEPT: usize = 32;

/// A person's first-order flow of a statute, reckoned once per statute and day and kept.
pub(crate) fn cached_flow(w: &mut World, key: u64, q: PersonId, s: &Statute) -> f32 {
    let day = w.day();
    let n = w.persons.len();
    let ix = match w.politics.impacts.iter().position(|c| c.key == key && c.day == day) {
        Some(i) => i,
        None => {
            // Yesterday's are never read again. Of today's, room for every candidate of a crowded field and the
            // bills before the town: were it fewer, a voter going down the field would push out the reckoning the
            // next voter wants, and the whole town would be reckoned again for each of them.
            w.politics.impacts.retain(|c| c.day == day);
            if w.politics.impacts.len() >= IMPACTS_KEPT { w.politics.impacts.remove(0); }
            let direct = flows(w, s);
            w.politics.impacts.push(ImpactCache { key, day, vals: vec![None; n], direct });
            w.politics.impacts.len() - 1
        }
    };
    if let Some(Some(x)) = w.politics.impacts[ix].vals.get(q.ix()).copied() { return x; }
    let first = match w.politics.impacts[ix].direct.get(q.ix()) { Some(x) => *x, None => flow(w, q, s) };
    let v = first + blind_flow(w, q, s);
    let c = &mut w.politics.impacts[ix];
    if c.vals.len() < n { c.vals.resize(n, None); }
    if let Some(x) = c.vals.get_mut(q.ix()) { *x = Some(v); }
    v
}

pub fn rate_candidate(w: &mut World, voter: PersonId, cand: PersonId, sitting: bool) -> f32 {
    if voter.ix() >= w.persons.len() || cand.ix() >= w.persons.len() { return 0.0; }
    let seen = platform_reading(w, voter, cand);
    let v = w.person(voter);
    // Whoever holds the seat is also judged on how the voter's own life has gone while they sat.
    let record = if sitting && v.mind.seen { (RECORD * (v.wellbeing.total - v.mind.base)).clamp(-1.5, 1.5) } else { 0.0 };
    // And on the laws they put their name to, by how the voter has found them.
    let made: Vec<StatuteId> = w.statutes.iter().rev().filter(|s| s.is_active() && s.sponsor == Some(Actor::Person(cand))).take(6).map(|s| s.id).collect();
    let deeds = if made.is_empty() { 0.0 } else { made.iter().filter_map(|s| view_of(w, voter, *s)).sum::<f32>() / made.len() as f32 };
    let party = match (w.person(voter).civic.party, w.person(cand).civic.party) {
        (Some(a), Some(b)) if a == b => 0.4,
        (Some(_), Some(_)) => -0.1,
        _ => 0.0,
    };
    (seen * 10.0).clamp(-1.5, 1.5) + record + 0.4 * deeds + 0.5 * alignment(w, voter, cand) + 0.8 * decide::regard(w, voter, cand) + party
}

pub fn rate_list(w: &mut World, voter: PersonId, party: PartyId) -> f32 {
    let Some(pt) = w.polity.party(party).filter(|x| !x.dissolved) else { return f32::NEG_INFINITY };
    let heads: Vec<PersonId> = pt.order.iter().chain(pt.members.iter()).copied().filter(|m| w.persons.get(m.ix()).is_some_and(|x| x.present)).take(3).collect();
    if heads.is_empty() { return f32::NEG_INFINITY; }
    // The head of the list counts most: it is who will sit first.
    let mut sum = 0.0;
    let mut wsum = 0.0;
    for (i, c) in heads.iter().enumerate() {
        let wt = 1.0 / (1.0 + i as f32);
        let sitting = w.polity.holds_any(Actor::Person(*c));
        sum += wt * rate_candidate(w, voter, *c, sitting);
        wsum += wt;
    }
    sum / wsum
}

// ------------------------------------------------------------ bills

/// What a removal motion would remove, as the institutions record it (`gov::removal_of`): the member it names,
/// or else whoever holds the office it is moved against.
fn removal_subject(w: &World, b: &crate::polity::Bill) -> Option<PersonId> {
    let (seat, member) = super::super::removal_of(w, b.id)?;
    let who = match (member, seat) {
        (Some(m), _) => Some(m),
        (None, super::super::SeatRef::Office(o)) => w.polity.offices.get(o.ix()).and_then(|x| x.holder),
        (None, super::super::SeatRef::Body(_)) => None,
    };
    match who { Some(Actor::Person(p)) if p.ix() < w.persons.len() => Some(p), _ => None }
}

pub fn bill_lean(w: &mut World, p: PersonId, bill: BillId) -> f32 {
    if p.ix() >= w.persons.len() { return 0.0; }
    let Some(b) = w.polity.bills.iter().find(|b| b.id == bill).cloned() else { return 0.0 };
    if b.kind == BillKind::Remove {
        // For removing someone they rate poorly, against removing someone they rate well.
        let Some(who) = removal_subject(w, &b) else { return 0.0 };
        if who == p { return -1.0; }
        let r = rate_candidate(w, p, who, true);
        return (-0.8 * r).tanh();
    }
    let care = care_set(w, p);
    let repeal = b.kind == BillKind::Repeal;
    let target = if repeal { b.target.and_then(|t| w.statute(t)).cloned() } else { None };
    let s = target.clone().unwrap_or_else(|| b.statute.clone());
    let sign = if repeal { -1.0 } else { 1.0 };
    // The forecast kept for an enacting bill, as this person reads it; else first-order, reckoned once per bill.
    let f = if repeal { None } else { forecast::stored(w, b.statute.id).cloned() };
    let seen = f.as_ref().map(|f| care.iter().map(|(q, wt)| wt * f.of(*q)).sum::<f32>()).filter(|v| *v != 0.0);
    let material = match seen {
        Some(v) => decide::perceive(w, p, v),
        None => {
            let key = bill.0 as u64 ^ 0xB111_0000_0000;
            let mut v = 0.0;
            for (q, wt) in &care { v += wt * felt(cached_flow(w, key, *q, &s) / decide::daily_scale(w, *q)); }
            sign * v
        }
    };
    let mut lean = material + principle(w, p, &s, repeal);
    // Their own settled view of the bill, if `life` has formed one, says what they make of it for themselves.
    if !repeal { if let Some(o) = w.person(p).opinion(b.statute.id) { lean = 0.6 * lean + 0.4 * decide::felt_change(o); } }
    if let (true, Some(t)) = (repeal, target.as_ref()) {
        if let Some(l) = lived(w, &care, t.id) { lean = 0.5 * lean + 0.5 * -l; }
        lean += 0.2 * (1.0 - w.person(p).prefs[Pref::Risk]) * unrest::protest_against(w, t.id);
    }
    // A party carries some of its members' trust: the bill of a fellow is looked on more kindly, a rival's less.
    if let (Actor::Person(sp), Some(mine)) = (b.sponsor, w.person(p).civic.party) {
        match w.persons.get(sp.ix()).and_then(|x| x.civic.party) { Some(theirs) if theirs == mine => lean += 0.01, Some(_) => lean -= 0.005, None => {} }
    }
    (lean * 12.0).tanh()
}
