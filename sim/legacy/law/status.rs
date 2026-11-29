//! Legal statuses: licences, ranks, classes, registrations. A status is a
//! bit on a person (`Person::statuses`, indexed by `World::status_names`);
//! a `Clause::Status` says how it is gained and lost.
//!
//! Gains only ever grant. A status is kept until a `lose` rule removes it,
//! with one exception: a lottery or ranking that repeats on a period replaces
//! its previous draw (earlier holders in the pool step down unless drawn again).
use super::ctx::*;
use super::*;
use crate::decide;
use crate::polity::Actor;
use std::cmp::Ordering;

/// Give or take a status by index, remembering the day it was gained. True if anything changed.
pub(crate) fn set_ix(w: &mut World, p: PersonId, ix: usize, on: bool) -> bool {
    if ix >= 64 || p.ix() >= w.persons.len() { return false; }
    let day = w.day();
    let person = &mut w.persons[p.ix()];
    if person.has_status(ix) == on { return false; }
    person.set_status(ix, on);
    person.fiscal.status_since.retain(|(i, _)| *i as usize != ix);
    if on { person.fiscal.status_since.push((ix as u8, day)); }
    true
}

/// Give or take a legal status by name (registering the name if it is new and
/// being given). True if anything changed. Other modules should prefer this to
/// `Person::set_status` so that statuses which lapse after a time count from the right day.
pub fn set_status(w: &mut World, p: PersonId, name: &str, on: bool) -> bool {
    let name = name.trim();
    if name.is_empty() { return false; }
    let ix = if on { w.status_ix_or_add(name) } else { w.status_ix(name) };
    match ix {
        Some(i) => set_ix(w, p, i, on),
        None => false,
    }
}

pub(crate) fn words(name: &str) -> String { name.replace('_', " ") }

/// Morning: every status rule in force grants and removes.
pub(crate) fn daily(w: &mut World) {
    for i in 0..w.law.index.statuses.len() {
        let r = w.law.index.statuses[i];
        let Some(rule) = r.status(w).cloned() else { continue };
        let Some(ix) = w.status_ix_or_add(&rule.name) else { continue };
        run_gains(w, &r, &rule, ix, false);
        run_losses(w, &r, &rule, ix);
    }
    let live: Vec<StatuteId> = w.statutes.iter().filter(|s| s.is_active()).map(|s| s.id).collect();
    w.law.pending.retain(|p| live.contains(&p.statute));
}

/// A status rule has just come into force: first grants, first draws.
pub(crate) fn on_enact(w: &mut World, r: &Ref) {
    let Some(rule) = r.status(w).cloned() else { return };
    let Some(ix) = w.status_ix_or_add(&rule.name) else { return };
    run_gains(w, r, &rule, ix, true);
}

/// A child is born: statuses that pass by birth pass now.
pub(crate) fn on_birth(w: &mut World, child: PersonId) {
    if child.ix() >= w.persons.len() { return; }
    for i in 0..w.law.index.statuses.len() {
        let r = w.law.index.statuses[i];
        let Some(rule) = r.status(w) else { continue };
        if !rule.gain.iter().any(|g| matches!(g, StatusGain::Birth)) { continue; }
        let Some(ix) = w.status_ix(&rule.name) else { continue };
        let c = w.person(child);
        let inherits = [c.mother, c.father].iter().flatten().any(|par| w.persons.get(par.ix()).map(|x| x.has_status(ix)).unwrap_or(false));
        if inherits { set_ix(w, child, ix, true); }
    }
}

fn run_gains(w: &mut World, r: &Ref, rule: &StatusRule, ix: usize, first: bool) {
    for g in &rule.gain {
        match g {
            StatusGain::Auto { when } => {
                let give: Vec<PersonId> = residents(w, r.jur).into_iter().filter(|p| !w.person(*p).has_status(ix) && person_truth(w, when, *p)).collect();
                for p in give { set_ix(w, p, ix, true); }
            }
            StatusGain::Purchase { fee, who } => purchases(w, r, rule, ix, fee, who),
            StatusGain::Appoint { by_office, count } => appoint(w, r, &rule.name, ix, by_office, *count),
            StatusGain::Lottery { pool, count, period } => {
                if first || period_due(w, *period) { lottery(w, r, ix, pool, *count, !first && *period != Period::Once); }
            }
            StatusGain::Rank { score, top, pool, period } => {
                if first || period_due(w, *period) { rank(w, r, ix, score, *top, pool, !first && *period != Period::Once); }
            }
            StatusGain::Birth => {}
        }
    }
}

fn run_losses(w: &mut World, r: &Ref, rule: &StatusRule, ix: usize) {
    if rule.lose.is_empty() { return; }
    let day = w.day();
    for p in residents(w, r.jur) {
        if !w.person(p).has_status(ix) { continue; }
        let mut lose = false;
        for l in &rule.lose {
            match l {
                StatusLoss::When { when } => {
                    if !when.trim().is_empty() && crate::scope::person_bool(w, when, p, false) { lose = true; }
                }
                StatusLoss::AfterDays { days } => {
                    let since = w.person(p).fiscal.status_since.iter().find(|(i, _)| *i as usize == ix).map(|(_, d)| *d);
                    match since {
                        Some(d) => { if day - d >= *days as i32 { lose = true; } }
                        // Given by some other hand (a court, say) without a date: count from today.
                        None => w.persons[p.ix()].fiscal.status_since.push((ix as u8, day)),
                    }
                }
            }
        }
        if lose { set_ix(w, p, ix, false); }
    }
}

/// People buy a status when what it would let them do, pay them or spare
/// them (`status_value`, coins a day) repays the fee within the time they
/// are willing to wait - a week for the impatient, a month for the patient,
/// and never longer than the status lasts.
fn purchases(w: &mut World, r: &Ref, rule: &StatusRule, ix: usize, fee: &str, who: &str) {
    if !impact::status_matters(w, &rule.name) { return; }
    let lapse = rule.lose.iter().filter_map(|l| match l { StatusLoss::AfterDays { days } => Some(*days as f32), _ => None }).fold(f32::INFINITY, f32::min);
    for p in residents(w, r.jur) {
        let price = {
            let w0: &World = w;
            let person = w0.person(p);
            if person.has_status(ix) || !w0.is_adult(p) || !person_truth(w0, who, p) { continue; }
            // No sense buying what would be taken away the same morning.
            if rule.lose.iter().any(|l| matches!(l, StatusLoss::When { when } if !when.trim().is_empty() && crate::scope::person_bool(w0, when, p, false))) { continue; }
            let price = person_num(w0, fee, p, &[], 0.0).max(0.0);
            if w0.hh_of(p).money < price { continue; }
            let worth = impact::status_value(w0, p, &rule.name);
            let horizon = (7.0 + 21.0 * person.prefs[Pref::Patience]).min(lapse);
            if worth <= 0.0 || worth * horizon <= price { continue; }
            price
        };
        w.hh_of_mut(p).money -= price;
        treasury_collect(w, r.jur, price, Some(r.statute));
        fiscal::record_impact(w, p, r.statute, -price);
        set_ix(w, p, ix, true);
        w.note(p, "law", format!("Paid {} coins to be registered as {}.", coins(price), words(&rule.name)));
    }
}

/// A status someone could buy in order to do one particular thing.
#[derive(Clone, Debug)]
pub struct Licence {
    pub statute: StatuteId,
    pub jur: JurId,
    pub status: String,
    pub fee: f32,
}

/// The cheapest status on sale to `p` that would make `act` lawful for them, if the act is forbidden to
/// them as they stand. For decisions where a person knows what they mean to do and reckons the fee into
/// it (setting up in a trade); the morning's `purchases` covers the things people have merely been wanting.
pub fn licence_for(w: &mut World, p: PersonId, act: &Act) -> Option<Licence> {
    if p.ix() >= w.persons.len() || conduct::permitted(w, p, act) { return None; }
    let mut best: Option<Licence> = None;
    for i in 0..w.law.index.statuses.len() {
        let r = w.law.index.statuses[i];
        let Some(rule) = r.status(w).cloned() else { continue };
        let Some(ix) = w.status_ix(&rule.name) else { continue };
        if ix >= 64 || w.person(p).has_status(ix) || !residents(w, r.jur).contains(&p) { continue; }
        for g in &rule.gain {
            let StatusGain::Purchase { fee, who } = g else { continue };
            if !person_truth(w, who, p) { continue; }
            let fee = person_num(w, fee, p, &[], 0.0).max(0.0);
            if best.as_ref().is_some_and(|b| b.fee <= fee) { continue; }
            // Would it do? Try the act as someone who holds it.
            w.persons[p.ix()].set_status(ix, true);
            let lawful = conduct::permitted(w, p, act);
            w.persons[p.ix()].set_status(ix, false);
            if lawful { best = Some(Licence { statute: r.statute, jur: r.jur, status: rule.name.clone(), fee }); }
        }
    }
    best
}

/// `p` pays the fee and holds the status. False (and nothing paid) if the household cannot find the coin.
pub fn buy_licence(w: &mut World, p: PersonId, l: &Licence) -> bool {
    let Some(ix) = w.status_ix(&l.status) else { return false };
    if w.hh_of(p).money < l.fee { return false; }
    w.hh_of_mut(p).money -= l.fee;
    treasury_collect(w, l.jur, l.fee, Some(l.statute));
    fiscal::record_impact(w, p, l.statute, -l.fee);
    set_ix(w, p, ix, true);
    w.note(p, "law", format!("Paid {} coins to be registered as {}.", coins(l.fee), words(&l.status)));
    true
}

fn lottery(w: &mut World, r: &Ref, ix: usize, pool: &str, count: u32, replace: bool) {
    let mut cands: Vec<PersonId> = residents(w, r.jur).into_iter().filter(|p| person_truth(w, pool, *p)).collect();
    if replace {
        for p in &cands { set_ix(w, *p, ix, false); }
    } else {
        cands.retain(|p| !w.person(*p).has_status(ix));
    }
    w.rng.shuffle(&mut cands);
    for p in cands.into_iter().take(count as usize) { set_ix(w, p, ix, true); }
}

fn rank(w: &mut World, r: &Ref, ix: usize, score: &str, top: u32, pool: &str, replace: bool) {
    let mut cands: Vec<(f32, PersonId)> = residents(w, r.jur).into_iter().filter(|p| person_truth(w, pool, *p)).map(|p| (person_num(w, score, p, &[], f32::NEG_INFINITY), p)).collect();
    cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal).then(a.1.cmp(&b.1)));
    for (i, (_, p)) in cands.into_iter().enumerate() {
        if i < top as usize { set_ix(w, p, ix, true); } else if replace { set_ix(w, p, ix, false); }
    }
}

/// Who confers a status: the holder of the named office, or the members of the named body.
fn appointers_of(w: &World, jur: JurId, name: &str) -> Vec<Actor> {
    if let Some(o) = w.polity.office_by_name(jur, name) { return w.polity.office(o).holder.into_iter().collect(); }
    if let Some(b) = w.polity.body_by_name(jur, name) { return w.polity.body(b).members.clone(); }
    Vec::new()
}

/// An appointed status with places to fill. A townsperson in the office
/// confers it on those they have most regard for (or, if holding it would be
/// a burden, on those they have least regard for). If the player holds the
/// office the appointment waits for them in `LawState::pending`.
fn appoint(w: &mut World, r: &Ref, name: &str, ix: usize, by: &str, count: u32) {
    let clause = r.clause as usize;
    let sid = r.statute;
    let pool = residents(w, r.jur);
    let holders = pool.iter().filter(|p| w.person(**p).has_status(ix)).count() as u32;
    let vacancies = count.saturating_sub(holders);
    let appointers = appointers_of(w, r.jur, by);
    if (count > 0 && vacancies == 0) || appointers.is_empty() {
        w.law.pending.retain(|p| !(p.statute == sid && p.clause == clause));
        return;
    }
    let npcs: Vec<PersonId> = appointers.iter().filter(|a| !is_player(w, **a)).filter_map(|a| match a { Actor::Person(p) if w.persons.get(p.ix()).map(|x| x.present).unwrap_or(false) => Some(*p), _ => None }).collect();
    if npcs.is_empty() {
        if !appointers.iter().any(|a| is_player(w, *a)) { return; }
        match w.law.pending.iter_mut().find(|p| p.statute == sid && p.clause == clause) {
            Some(p) => p.vacancies = vacancies,
            None => w.law.pending.push(PendingAppointment { statute: sid, clause, status: name.to_string(), office: by.to_string(), vacancies }),
        }
        return;
    }
    w.law.pending.retain(|p| !(p.statute == sid && p.clause == clause));
    let mut scored: Vec<(f32, PersonId)> = pool.iter().copied().filter(|c| !w.person(*c).has_status(ix)).map(|c| {
        let favour = npcs.iter().map(|m| decide::regard(w, *m, c)).sum::<f32>() / npcs.len() as f32;
        let burden = impact::status_value(w, c, name) < 0.0;
        (if burden { -favour } else { favour }, c)
    }).collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal).then(a.1.cmp(&b.1)));
    // With no fixed number of places, only those they are close to are favoured.
    let take = if count == 0 { scored.iter().filter(|(s, _)| *s >= 0.5).count() } else { vacancies as usize };
    let chosen: Vec<PersonId> = scored.into_iter().take(take).map(|(_, c)| c).collect();
    if chosen.is_empty() { return; }
    let title = w.statute(sid).map(|s| s.title.clone()).unwrap_or_default();
    for c in &chosen {
        set_ix(w, *c, ix, true);
        w.note(*c, "law", format!("Named {} by the {} under \"{}\".", words(name), by, title));
    }
    let names: Vec<String> = chosen.iter().map(|c| w.person(*c).full_name()).collect();
    w.chronicle_about("politics", format!("The {} named {} as {}.", by, names.join(", "), words(name)), chosen, Some(sid));
}

/// Appointments to statuses that wait on the player as holder of the appointing office.
pub fn pending_appointments(w: &World) -> &[PendingAppointment] { &w.law.pending }

/// The player fills a pending appointment (identified by statute and clause)
/// with the people named. An empty list sets it aside until the next
/// morning. Returns how many were appointed.
pub fn resolve_appointment(w: &mut World, statute: StatuteId, clause: usize, people: &[PersonId]) -> Result<u32, String> {
    let Some(pos) = w.law.pending.iter().position(|p| p.statute == statute && p.clause == clause) else { return Err("no appointment is waiting under that statute".into()) };
    let pending = w.law.pending[pos].clone();
    let Some(s) = w.statute(statute).filter(|s| s.is_active()) else {
        w.law.pending.remove(pos);
        return Err("that statute is no longer in force".into());
    };
    let jur = s.jur;
    if !appointers_of(w, jur, &pending.office).iter().any(|a| is_player(w, *a)) {
        w.law.pending.remove(pos);
        return Err(format!("you no longer hold the office of {}", pending.office));
    }
    let Some(ix) = w.status_ix(&pending.status) else { return Err(format!("the status {} is not registered", pending.status)) };
    let mut chosen: Vec<PersonId> = Vec::new();
    for p in people {
        let Some(person) = w.persons.get(p.ix()) else { return Err(format!("there is no person {}", p.0)) };
        if !person.present { return Err(format!("{} is no longer in town", person.full_name())); }
        if !subject_to(w, *p, jur) { return Err(format!("{} does not live in {}", person.full_name(), jur_name(w, jur))); }
        if !person.has_status(ix) && !chosen.contains(p) { chosen.push(*p); }
    }
    if pending.vacancies > 0 && chosen.len() as u32 > pending.vacancies { return Err(format!("only {} place(s) to fill", pending.vacancies)); }
    for c in &chosen {
        set_ix(w, *c, ix, true);
        w.note(*c, "law", format!("Named {} by the {}.", words(&pending.status), pending.office));
    }
    let n = chosen.len() as u32;
    if n == 0 || (pending.vacancies > 0 && n >= pending.vacancies) {
        w.law.pending.remove(pos);
    } else if pending.vacancies > 0 {
        w.law.pending[pos].vacancies -= n;
    }
    if n > 0 {
        let names: Vec<String> = chosen.iter().map(|c| w.person(*c).full_name()).collect();
        w.chronicle_about("politics", format!("The {} named {} as {}.", pending.office, names.join(", "), words(&pending.status)), chosen, Some(statute));
    }
    Ok(n)
}
