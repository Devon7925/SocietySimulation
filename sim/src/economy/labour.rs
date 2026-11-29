//! The labour market from the worker's side: how hard they work, what wage
//! they will work for, which place they would take, and leaving.
use super::*;
use crate::enforce::{self, Trail};
use crate::law::{self, Duty};
use crate::statute::{Act, Action, Clause, EventKind};
use crate::{decide, scope};

/// The effective labour (effort x skill) this person supplies per slot at their job.
///
/// What a worker puts in depends on their own diligence, on whether the fruit
/// of the work is theirs (owners fully, co-op members in part), on being
/// watched by a manager who cares, on how they are faring, on how their pay
/// compares with the going wage, and on health, hunger and tiredness.
/// `life` calls this when someone starts a spell of work and stores it in `WorkState::effort`.
pub fn effort_of(w: &World, pid: PersonId) -> f32 {
    let Some(p) = w.persons.get(pid.ix()) else { return 0.0 };
    let Some(job) = p.job.as_ref() else { return 0.0 };
    let Some(f) = w.firms.get(job.firm.ix()) else { return 0.0 };
    let pr = &p.prefs;
    let age = p.age_on(w.day());
    let learned = matches!(f.kind, FirmKind::Clinic | FirmKind::School | FirmKind::Academy);
    let skill = 0.55 + 0.45 * p.skill + if learned { 0.3 } else { 0.1 } * p.education;
    let age_f = if age < ADULT_AGE { 0.45 } else if age > ELDER_AGE { (1.0 - (age - ELDER_AGE) * 0.02).max(0.5) } else { 1.0 };
    let health_f = 0.5 + 0.5 * (p.needs.health / 100.0).clamp(0.0, 1.0);
    let coop = matches!(f.owner, Owner::Coop(_));
    let stake = if job.owner { 1.0 } else if coop { 1.0 / f.workers.len().max(1) as f32 + 0.15 } else { 0.0 };
    // A manager watches as closely as their own interest in the result makes them.
    let mut watch = 0.0;
    if !job.owner {
        if let Some(m) = f.manager.filter(|m| *m != pid).and_then(|m| w.persons.get(m.ix())) {
            if m.present && m.jailed_until.is_none() {
                watch = match f.owner {
                    Owner::Household(_) => 0.5 + 0.5 * m.prefs[Pref::Wealth],
                    Owner::State(_) => 0.7 * m.prefs[Pref::Diligence] * (0.5 + 0.5 * m.prefs[Pref::Conformity]),
                    _ => 0.45,
                };
            }
        }
    }
    let median = w.stats.median_wage.max(1.0);
    let fair = ((job.wage - median) / median).clamp(-0.5, 0.5);
    // (The prototype's 0.4 base went with diligence centred on 0.6; preferences here centre on 0.5.)
    let mut e = 0.445 + 0.45 * pr[Pref::Diligence] + 0.35 * stake * (0.4 + 0.6 * pr[Pref::Wealth]) + 0.22 * watch * (1.0 - pr[Pref::Diligence]) + 0.2 * p.wellbeing.own.clamp(-1.0, 1.0);
    if !job.owner && !coop { e += 0.2 * fair; }
    if coop { e += 0.1 * pr[Pref::Community]; }
    if p.needs.energy < 25.0 { e -= 0.1; }
    if p.needs.hunger > 75.0 { e -= 0.12; }
    // Someone kept at work for less than they would freely take puts in less.
    if !job.owner && !coop && age >= ADULT_AGE && job.wage < free_reservation(w, pid) * 0.7 { e -= 0.1; }
    e.clamp(0.2, 1.35) * skill * age_f * health_f
}

/// The effective labour someone would bring to a business of their own, as
/// they would reckon it beforehand: `effort_of` for an owner in a trade that
/// needs no letters, on their present health and spirits.
pub(crate) fn effort_as_owner(w: &World, pid: PersonId) -> f32 {
    let Some(p) = w.persons.get(pid.ix()) else { return 0.0 };
    let pr = &p.prefs;
    let skill = 0.55 + 0.45 * p.skill + 0.1 * p.education;
    let health_f = 0.5 + 0.5 * (p.needs.health / 100.0).clamp(0.0, 1.0);
    let e = 0.445 + 0.45 * pr[Pref::Diligence] + 0.35 * (0.4 + 0.6 * pr[Pref::Wealth]) + 0.2 * p.wellbeing.own.clamp(-1.0, 1.0);
    e.clamp(0.2, 1.35) * skill * health_f
}

/// Staff of `firm` who are on the premises working right now (a farm's field counts as the farm).
pub fn staff_present(w: &World, firm: FirmId) -> u32 {
    let Some(f) = w.firms.get(firm.ix()) else { return 0 };
    f.workers.iter().filter(|p| { let p = w.person(**p); p.present && p.activity == Activity::Work && p.loc == f.place && p.travel.is_none() }).count() as u32
}

/// The wage below which this person would rather not work, were nothing compelling them.
fn free_reservation(w: &World, pid: PersonId) -> f32 {
    let p = w.person(pid);
    let h = w.household(p.household);
    let adults = w.adults_of(h.id).len().max(1) as f32;
    let col = if w.stats.cost_of_living > 0.0 { w.stats.cost_of_living } else { 5.0 };
    // Savings and income that arrives without labour both make work less pressing; diligence makes it lighter.
    let cushion = h.money.max(0.0) / adults / (col * 20.0);
    let mut r = col * (0.3 + 0.9 * (1.0 - p.prefs[Pref::Diligence])) * (1.0 + 0.5 * cushion.min(4.0)) * (1.0 + 0.9 * p.income.unearned_avg.max(0.0) / col);
    if p.age_on(w.day()) >= ELDER_AGE { r *= 1.5; }
    r
}

/// What a day of defying a duty is expected to cost this person, in coins:
/// the sanction weighed by the chance of it, plus the weight of conscience.
fn pressure_of(w: &World, pid: PersonId, d: Duty) -> f32 {
    let p = w.person(pid);
    let (sanction, fine) = match w.statute(d.statute).and_then(|s| s.clauses.get(d.clause)) {
        Some(Clause::Conduct(c)) => (c.sanction.clone(), scope::person_num(w, &c.sanction.fine, pid, 0.0).max(0.0)),
        _ => (Default::default(), 0.0),
    };
    let fear = enforce::detection_chance(w, pid, d.statute, p.loc, Trail::Seen).clamp(0.0, 1.0) * decide::sanction_cost(w, pid, &sanction, fine) * (1.7 - 1.3 * p.prefs[Pref::Risk]);
    fear + decide::duty(w, pid, d.statute) * decide::daily_scale(w, pid) * 0.9
}

/// The lowest take-home wage for which this person will work. It rises with
/// household savings and unearned income and falls with diligence. A duty to
/// hold a job lowers it by what idleness would be expected to cost them.
pub fn reservation_wage(w: &World, p: PersonId) -> f32 {
    if p.ix() >= w.persons.len() { return 0.0; }
    let r = free_reservation(w, p);
    match law::duty(w, p, Action::HoldJob) {
        Some(d) => (r - pressure_of(w, p, d)).max(r * 0.25),
        None => r,
    }
}

/// Could this person do the work `firm` has to offer?
pub fn qualifies(w: &World, firm: FirmId, p: PersonId) -> bool {
    let (Some(f), Some(a)) = (w.firms.get(firm.ix()), w.persons.get(p.ix())) else { return false };
    if !a.present || a.jailed_until.is_some() { return false; }
    let age = a.age_on(w.day());
    let able = match f.kind {
        FirmKind::Clinic => a.education > 0.55,
        FirmKind::School => a.education > 0.45,
        FirmKind::Academy => age >= ADULT_AGE && a.education > 0.5,
        FirmKind::Watch => (18.0..58.0).contains(&age) && a.needs.health > 50.0,
        FirmKind::Office => a.education > 0.35 && age >= 18.0,
        FirmKind::Works => age >= ADULT_AGE,
        FirmKind::Farm | FirmKind::Workshop => true,
        _ => age >= ADULT_AGE,
    };
    // A unit's own rule about who may serve is `enforce`'s to answer.
    able && (f.econ.eligibility.trim().is_empty() || scope::person_bool(w, &f.econ.eligibility, p, true)) && enforce::eligible_for(w, firm, p)
}

/// A firm with a place to fill that someone could walk into today.
fn hiring(f: &Firm) -> bool { f.vacancies > 0 && f.open && (!f.suspended || f.manager.is_none()) }

fn offer_to(w: &World, f: &Firm, p: PersonId) -> f32 { f.wage_offer * if w.age(p) < ADULT_AGE { 0.5 } else { 1.0 } }

/// The best open position for this person paying at least `min_net` after tax: (firm, wage, net).
pub fn best_vacancy(w: &World, p: PersonId, min_net: f32) -> Option<(FirmId, f32, f32)> {
    if p.ix() >= w.persons.len() { return None; }
    let current = w.person(p).job.as_ref().map(|j| j.firm);
    let mut best: Option<(f32, FirmId, f32, f32)> = None;
    for f in &w.firms {
        if !hiring(f) || current == Some(f.id) || !qualifies(w, f.id, p) { continue; }
        let wage = offer_to(w, f, p);
        let net = wage * (1.0 - law::expected_wage_tax(w, p, wage).clamp(0.0, 0.98));
        if net < min_net { continue; }
        // People do not all rank near-equal places alike: a fixed personal leaning of up to a tenth.
        let lean = ((p.0.wrapping_mul(31).wrapping_add(f.id.0.wrapping_mul(17))) % 20) as f32 - 10.0;
        let score = net * (1.0 + lean / 100.0);
        if best.map(|b| score > b.0).unwrap_or(true) { best = Some((score, f.id, wage, net)); }
    }
    best.map(|(_, f, wage, net)| (f, wage, net))
}

/// The person asks for the job in person. True if hired. Honours wage limits
/// (a firm will pay a legal minimum only if the hand is worth it) and asks
/// the manager's `law::attempt(Employ)`.
pub fn apply_for(w: &mut World, p: PersonId, firm: FirmId) -> bool {
    if firm.ix() >= w.firms.len() || p.ix() >= w.persons.len() { return false; }
    if !hiring(&w.firms[firm.ix()]) || !qualifies(w, firm, p) { return false; }
    if w.person(p).job.as_ref().map(|j| j.firm == firm).unwrap_or(false) { return false; }
    let (mgr, org, state, mrp, place, name) = {
        let f = &w.firms[firm.ix()];
        (f.manager, f.kind.is_org(), matches!(f.owner, Owner::State(_)), f.econ.mrp, f.place, f.name.clone())
    };
    let mut wage = offer_to(w, &w.firms[firm.ix()], p);
    if let Some(b) = law::price_bounds(w, Priced::Wage, p, wage) {
        if wage < b.min {
            if org || mrp >= b.min * 1.02 { wage = b.min; } else {
                w.note(p, "work", format!("{name} would not take me on at the legal wage."));
                return false;
            }
        }
        if wage > b.max { wage = b.max.max(0.0); }
    }
    if let Some(mgr) = mgr.filter(|m| *m != p) {
        let mut act = Act::new(Action::Employ, place, (mrp - wage + 2.0).max(1.0));
        act.wage = wage;
        act.other = Some(p);
        act.firm = Some(firm);
        let lawful = if state { law::permitted(w, mgr, &act) } else { law::attempt(w, mgr, &act).proceeds() };
        if !lawful {
            w.note(p, "work", format!("{name} turned me away: the law forbids them to hire me."));
            return false;
        }
    }
    hire(w, firm, p, wage);
    let f = &mut w.firms[firm.ix()];
    f.vacancies = f.vacancies.saturating_sub(1);
    f.econ.unfilled = 0;
    let role = f.kind.role().name();
    w.note(p, "work", format!("Hired at {name} as a {role} for {wage:.1} coins a day."));
    law::emit(w, EventKind::Hire, p);
    true
}

/// Put a person on a firm's staff at `wage` coins a day (leaving any job they had).
pub fn hire(w: &mut World, firm: FirmId, p: PersonId, wage: f32) {
    if firm.ix() >= w.firms.len() || p.ix() >= w.persons.len() { return; }
    if w.person(p).job.is_some() { leave_job(w, p, ""); }
    let (role, day) = (w.firms[firm.ix()].kind.role(), w.day());
    let person = &mut w.persons[p.ix()];
    person.job = Some(Job { firm, wage, role, since_day: day, owner: false });
    person.work.unpaid_days = 0;
    person.work.slots_today = 0;
    let f = &mut w.firms[firm.ix()];
    if !f.workers.contains(&p) { f.workers.push(p); }
}

/// Remove a person from their job (quit, dismissal, death). They are paid
/// for the slots already worked today. `why` goes in their diary if non-empty.
pub fn leave_job(w: &mut World, p: PersonId, why: &str) {
    if p.ix() >= w.persons.len() { return; }
    let Some(job) = w.persons[p.ix()].job.take() else { return };
    let slots = std::mem::take(&mut w.persons[p.ix()].work.slots_today);
    w.persons[p.ix()].work.unpaid_days = 0;
    if job.firm.ix() < w.firms.len() {
        let f = &mut w.firms[job.firm.ix()];
        f.workers.retain(|x| *x != p);
        if f.manager == Some(p) { f.manager = None; }
        let coop = matches!(f.owner, Owner::Coop(_));
        if slots > 0 && !job.owner && !coop {
            firms::pay_wage(w, job.firm, p, job.wage * (slots as f32 / FULL_PAY_SLOTS).min(1.0));
        }
    }
    if !why.is_empty() { w.note(p, "work", why); }
}

pub(crate) fn lay_off_note(firm: &str, why: &str) -> String {
    if why.is_empty() { format!("Let go from {firm}.") } else { format!("Let go from {firm} - {why}.") }
}

/// Each morning the employed ask themselves whether the job is still worth
/// it: leave if the wage has fallen well below what they would work for,
/// move if a markedly better place is open, retire if they can afford to.
pub(crate) fn review_jobs(w: &mut World) {
    let today = w.day();
    for i in 0..w.persons.len() {
        let pid = PersonId(i as u32);
        let (fid, wage, since) = {
            let p = &w.persons[i];
            if !p.present { continue; }
            match p.job.as_ref() { Some(j) if !j.owner => (j.firm, j.wage, j.since_day), _ => continue }
        };
        if fid.ix() >= w.firms.len() { w.persons[i].job = None; continue; }
        let age = w.persons[i].age_on(today);
        if age < ADULT_AGE { continue; }
        let name = w.firms[fid.ix()].name.clone();
        let net = wage * (1.0 - law::expected_wage_tax(w, pid, wage).clamp(0.0, 0.98));
        let unearned = w.persons[i].income.unearned_avg;
        if net < reservation_wage(w, pid) * 0.7 && today - since > 2 {
            let why = if unearned > net { format!("Gave up my place at {name}. We get by without the wage.") } else { format!("Left {name}: {net:.1} coins a day is not worth the labour.") };
            leave_job(w, pid, &why);
            continue;
        }
        if w.rng.chance(0.12) {
            if let Some((better, _, _)) = best_vacancy(w, pid, net * 1.18) {
                if apply_for(w, pid, better) { continue; }
            }
        }
        if age >= 62.0 && w.rng.chance(0.2) {
            let h = w.hh_of(pid);
            let adults = w.adults_of(h.id).len().max(1) as f32;
            let col = if w.stats.cost_of_living > 0.0 { w.stats.cost_of_living } else { 5.0 };
            if unearned > col * 0.9 || h.money / adults > 260.0 { leave_job(w, pid, &format!("Retired from {name}.")); }
        }
    }
}
