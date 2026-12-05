//! Putting statutes into force and striking them from the book. Each clause
//! kind is handed to the module that owns what it makes: offices, bodies and
//! procedures to `gov`, agencies (and the v1 forms that are agencies: units,
//! clerks, public works, research, inspectors) to `public`, watches and
//! instruments to `enforce`; zoning, districts, property, statuses, event
//! rules, the mint and assessments are this module's own.
use super::ctx::*;
use super::index::{rebuild, Ref};
use super::*;
use crate::polity::Actor;
use crate::{enforce, gov, public};

fn register_sanction(w: &mut World, s: &Sanction) {
    if !s.add_status.trim().is_empty() { w.status_ix_or_add(s.add_status.trim()); }
}

/// The agency a clause founds, if it founds one (named for its jurisdiction where the clause names none).
pub(crate) fn agency_of_clause(w: &World, c: &Clause, jur: JurId) -> Option<AgencyDef> {
    let place = jur_name(w, jur);
    match c {
        Clause::Agency(def) => Some(def.clone()),
        Clause::Unit(u) => Some(AgencyDef::from_unit(u)),
        Clause::Clerks { count, wage } => Some(AgencyDef::from_clerks(&format!("Clerks of {place}"), *count, *wage)),
        Clause::PublicWorks(p) => Some(AgencyDef::from_public_works(&if p.label.trim().is_empty() { format!("Public Works of {place}") } else { p.label.trim().to_string() }, p)),
        Clause::Research { field, per_day } => Some(AgencyDef::from_research(&format!("Scholars of {}", field.trim()), field, *per_day)),
        Clause::Instrument(i) => match i.kind {
            InstrumentKind::Inspectors { count, wage } => Some(AgencyDef { name: format!("Inspectors of {place}"), tasks: vec![Task::Inspect], budget: 0.0, staff: count, wage, head: String::new(), eligibility: "is_adult".into() }),
            _ => None,
        },
        _ => None,
    }
}

/// Found (or re-mandate) an agency and, if it enforces, the watch it is.
fn found(w: &mut World, jur: JurId, def: &AgencyDef, sid: StatuteId) {
    let firm = public::found_agency(w, jur, def, Some(sid));
    if let Some(unit) = def.as_unit() { enforce::apply_unit(w, jur, &unit, firm, Some(sid)); }
}

/// Dissolve an agency by name, and the watch it was if it was one.
pub(crate) fn dissolve(w: &mut World, name: &str) -> bool {
    let a = public::dissolve_agency(w, name);
    let b = enforce::disband(w, name);
    a || b
}

/// See `law::enact`.
pub fn enact(w: &mut World, mut s: Statute, passed_by: &str) -> StatuteId {
    if s.id.0 == 0 || w.statutes.iter().any(|x| x.id == s.id && (x.is_active() || x.status == StatuteStatus::Repealed)) { s.id = next_id(w); }
    s.jur = resolve_jur(w, &s);
    if s.jurisdiction.trim().is_empty() && s.jur != w.polity.town { s.jurisdiction = w.polity.jur_name(s.jur).to_string(); }
    s.status = StatuteStatus::Active;
    s.enacted_day = Some(w.day());
    s.repealed_day = None;
    s.passed_by = passed_by.to_string();
    let (id, jur, title) = (s.id, s.jur, s.title.clone());
    let sponsor = match s.sponsor { Some(Actor::Person(p)) if p.ix() < w.persons.len() => Some(p), _ => None };
    let n = s.clauses.len();
    let pos = match w.statutes.iter().position(|x| x.id == id) {
        Some(i) => { w.statutes[i] = s; i }
        None => { w.statutes.push(s); w.statutes.len() - 1 }
    };
    rebuild(w);
    let place = if jur == w.polity.town { String::new() } else { format!(" in {}", jur_name(w, jur)) };
    let how = if passed_by.trim().is_empty() { String::new() } else { format!(" ({})", passed_by.trim()) };
    w.chronicle_about("law", format!("\"{title}\" is now law{place}{how}."), sponsor.into_iter().collect(), Some(id));
    let mut rezone_needed = false;
    let mut narrows = false;
    for ci in 0..n {
        let Some(clause) = w.statute(id).and_then(|s| s.clauses.get(ci)).cloned() else { break };
        let r = Ref { statute: id, pos: pos as u32, clause: ci as u32, jur };
        match &clause { Clause::Zone(_) => rezone_needed = true, Clause::Competence(_) => narrows = true, _ => {} }
        apply(w, &r, &clause, &title);
    }
    rebuild(w);
    if rezone_needed { zoning::rezone(w, None); }
    if narrows { lapse_outside_competence(w, id); }
    events::emit_about(w, EventKind::Enactment, sponsor);
    id
}

/// Competence has been narrowed: statutes in force left outside their level's competence lapse.
fn lapse_outside_competence(w: &mut World, by: StatuteId) {
    let out: Vec<StatuteId> = w.statutes.iter().filter(|s| s.is_active() && s.id != by)
        .filter(|s| s.clauses.iter().enumerate().any(|(i, c)| s.clause_binds(i) && !review::competent(w, s.jur, c))).map(|s| s.id).collect();
    let title = title_of(w, by);
    for sid in out { super::repeal(w, sid, &format!("lapsed: outside its level's competence under \"{title}\"")); }
}

/// The immediate effect of one clause of a statute that has just come into force.
fn apply(w: &mut World, r: &Ref, clause: &Clause, title: &str) {
    let (sid, jur) = (r.statute, r.jur);
    if let Some(def) = agency_of_clause(w, clause, jur) {
        match clause {
            Clause::Instrument(i) if !i.on => { dissolve(w, &def.name); }
            _ => found(w, jur, &def, sid),
        }
    }
    match clause {
        Clause::Conduct(c) => register_sanction(w, &c.sanction),
        Clause::Price(p) => register_sanction(w, &p.sanction),
        Clause::Plan(p) => register_sanction(w, &p.sanction),
        Clause::Levy(_) | Clause::Subsidy(_) | Clause::Research { .. } | Clause::PublicWorks(_) | Clause::Agency(_) | Clause::Unit(_) | Clause::Clerks { .. } => {}
        Clause::Transfer(t) => { if t.period == Period::Once { fiscal::pay_once(w, r); } }
        Clause::Status(_) => status::on_enact(w, r),
        Clause::Event(e) => {
            for eff in &e.effects {
                match eff {
                    Effect::SetStatus { status, on: true, .. } => { w.status_ix_or_add(status.trim()); }
                    Effect::Punish { sanction, .. } => register_sanction(w, sanction),
                    _ => {}
                }
            }
            if matches!(e.trigger, Trigger::Schedule { period: Period::Once, .. }) { events::fire(w, r, None); }
        }
        Clause::Property(p) => { super::execute_transfer(w, sid, p.what, &p.select, &p.to, p.compensation, None); }
        Clause::Office(def) => { gov::apply_office(w, jur, def, Some(sid)); }
        Clause::Body(def) => { gov::apply_body(w, jur, def, Some(sid)); }
        Clause::Procedure(def) => gov::apply_procedure(w, jur, def),
        Clause::Instrument(def) => enforce::apply_instrument(w, jur, def, Some(sid)),
        Clause::Court(def) => {
            let before = w.polity.jur(jur).court.clone();
            w.law.prior_courts.retain(|(s, j, _)| !(*s == sid && *j == jur));
            w.law.prior_courts.push((sid, jur, before));
            w.polity.jur_mut(jur).court = def.clone();
        }
        Clause::Assessment(a) => {
            if !w.assessment_names.iter().any(|n| n.eq_ignore_ascii_case(&a.name)) { w.assessment_names.push(a.name.trim().to_string()); }
            register_sanction(w, &a.sanction);
        }
        Clause::Abolish { name } => {
            let a = gov::abolish(w, jur, name);
            let b = dissolve(w, name);
            if a || b { w.chronicle_about("politics", format!("The {} is abolished under \"{title}\".", name.trim()), Vec::new(), Some(sid)); }
        }
        Clause::Suspend { statutes, days } => {
            let until = if *days > 0 { w.day() + *days as i32 } else { i32::MAX };
            for t in statutes { if *t != sid { suspend(w, *t, sid, until, title); } }
        }
        Clause::Lapse { .. } => {}
        Clause::Party(def) => gov::charter_party(w, sid, def),
        Clause::Parties(_) => gov::enforce_party_law(w),
        Clause::Borrow(b) => {
            if b.amount > 0.0 && b.period == Period::Once {
                super::debt::issue(w, jur, sid, r.clause, &b.clone(), b.amount);
            }
        }
        Clause::Mint { amount, period } => {
            if *period == Period::Once {
                let made = fiscal::mint(w, jur, *amount);
                w.chronicle_about("economy", format!("{} new coins were struck for the treasury.", coins(made)), Vec::new(), Some(sid));
            }
        }
        Clause::Repeal { statutes } => {
            for id in statutes { if *id != sid { super::repeal(w, *id, &format!("by \"{title}\"")); } }
        }
        Clause::Declaration { text, rename_town } => {
            if !text.trim().is_empty() { w.chronicle_about("law", format!("It is declared: {}", text.trim()), Vec::new(), Some(sid)); }
            let new = rename_town.trim();
            if !new.is_empty() && new != w.town_name {
                let old = std::mem::replace(&mut w.town_name, new.to_string());
                if let Some(j) = w.polity.jurisdictions.get_mut(w.polity.town.ix()) { if j.name == old { j.name = new.to_string(); } }
                w.chronicle_about("law", format!("{old} shall henceforth be known as {new}."), Vec::new(), Some(sid));
            }
        }
        Clause::Zone(_) | Clause::Competence(_) | Clause::Right(_) | Clause::Reserve(_) => {}
        Clause::Districts(def) => {
            let under = if def.under.trim().is_empty() { jur } else { w.polity.jur_by_name(&def.under).unwrap_or(jur) };
            // A level may redraw only what lies at or beneath it.
            if within(w, under, jur) { super::redistrict(w, under, def, Some(sid)); }
        }
    }
}

/// Undo what one clause of a statute set standing (it is struck or its statute repealed).
fn undo(w: &mut World, sid: StatuteId, jur: JurId, ci: usize, c: &Clause) {
    match c {
        Clause::Agency(_) | Clause::Unit(_) | Clause::Clerks { .. } | Clause::PublicWorks(_) | Clause::Research { .. } => {
            // The agency this statute founded goes, unless a statute still in force founds one of that name: then
            // it stands as the latest of those statutes writes it (founding is by name, so nothing is duplicated).
            if let Some(def) = agency_of_clause(w, c, jur) {
                let standing = w.statutes.iter().filter(|s| s.is_active() && s.id != sid).flat_map(|s| s.clauses.iter().enumerate().filter(|(i, _)| s.clause_binds(*i)).filter_map(|(_, x)| agency_of_clause(w, x, s.jur).map(|d| (s.jur, d, s.id))))
                    .filter(|(_, d, _)| d.name.eq_ignore_ascii_case(&def.name)).last();
                match standing {
                    Some((j, d, s)) => found(w, j, &d, s),
                    None => { dissolve(w, &def.name); }
                }
            }
        }
        Clause::Instrument(def) => {
            if def.on {
                enforce::apply_instrument(w, jur, &InstrumentDef { on: false, ..def.clone() }, Some(sid));
                if let Some(a) = agency_of_clause(w, c, jur) { dissolve(w, &a.name); }
            }
        }
        Clause::Court(_) => {
            let standing = w.statutes.iter().filter(|s| s.is_active() && s.jur == jur && s.id != sid).flat_map(|s| s.clauses.iter().enumerate().filter(|(i, _)| s.clause_binds(*i)).map(|(_, c)| c))
                .filter_map(|c| match c { Clause::Court(d) => Some(d.clone()), _ => None }).last();
            let prior = w.law.prior_courts.iter().position(|(s, j, _)| *s == sid && *j == jur).map(|i| w.law.prior_courts.remove(i).2);
            if let Some(court) = standing.or(prior) { w.polity.jur_mut(jur).court = court; }
        }
        Clause::Suspend { .. } => release(w, sid),
        Clause::Party(def) => gov::unchartered_party(w, sid, def),
        Clause::Status(rule) => {
            let still = w.statutes.iter().any(|s| s.is_active() && s.id != sid && s.clauses.iter().any(|c| matches!(c, Clause::Status(r) if r.name.eq_ignore_ascii_case(&rule.name))));
            if !still {
                if let Some(ix) = w.status_ix(&rule.name) {
                    for p in 0..w.persons.len() { status::set_ix(w, PersonId(p as u32), ix, false); }
                }
            }
            w.law.pending.retain(|p| !(p.statute == sid && p.clause == ci));
        }
        _ => {}
    }
}

// ------------------------------------------------------------ suspension and sunset

/// Suspend a statute in force under `by` until the day `until`: it binds nobody meanwhile (its status is
/// `Suspended`, so nothing reads it as in force); what it set up stands.
fn suspend(w: &mut World, target: StatuteId, by: StatuteId, until: i32, title: &str) {
    let Some(t) = w.statute(target) else { return };
    if !(t.is_active() || t.status == StatuteStatus::Suspended) { return; }
    let name = t.title.clone();
    w.law.suspended.push((target, by, until));
    if let Some(t) = w.statute_mut(target) { t.status = StatuteStatus::Suspended; }
    let span = if until == i32::MAX { "while it stands".to_string() } else { format!("until day {}", until + 1) };
    w.chronicle_about("law", format!("\"{name}\" is suspended under \"{title}\" {span}."), Vec::new(), Some(target));
}

/// A suspended statute none suspends any longer binds again.
fn restore(w: &mut World, target: StatuteId) {
    if w.law.suspended.iter().any(|e| e.0 == target) { return; }
    let Some(t) = w.statute_mut(target) else { return };
    if t.status != StatuteStatus::Suspended { return; }
    t.status = StatuteStatus::Active;
    let name = t.title.clone();
    rebuild(w);
    w.chronicle_about("law", format!("\"{name}\" is in force again."), Vec::new(), Some(target));
}

/// The suspensions `by` imposed end (it is repealed, lapses, or the clause is struck).
fn release(w: &mut World, by: StatuteId) {
    let freed: Vec<StatuteId> = w.law.suspended.iter().filter(|e| e.1 == by).map(|e| e.0).collect();
    w.law.suspended.retain(|e| e.1 != by);
    for t in freed { restore(w, t); }
}

/// Each morning: suspensions whose days are out end, and statutes whose sunset has come lapse.
pub(crate) fn lapses(w: &mut World) {
    let day = w.day();
    if !w.law.suspended.is_empty() {
        let over: Vec<(StatuteId, StatuteId)> = w.law.suspended.iter().filter(|(_, by, until)| *until <= day || !w.statute(*by).is_some_and(|s| s.is_active())).map(|(t, b, _)| (*t, *b)).collect();
        if !over.is_empty() {
            w.law.suspended.retain(|(t, b, _)| !over.contains(&(*t, *b)));
            for (t, _) in over { restore(w, t); }
        }
    }
    // Bounded by the statute book: one look at each statute in force.
    let ending: Vec<(StatuteId, u32)> = w.statutes.iter().filter(|s| s.is_active()).filter_map(|s| {
        let days = s.clauses.iter().enumerate().find_map(|(i, c)| match c { Clause::Lapse { days } if s.clause_binds(i) => Some(*days), _ => None })?;
        s.enacted_day.filter(|e| day - e >= days as i32).map(|_| (s.id, days))
    }).collect();
    for (sid, days) in ending { lapse(w, sid, days); }
}

/// A statute's sunset has come: it is struck from the book, and the offices and bodies it created are abolished.
fn lapse(w: &mut World, sid: StatuteId, days: u32) {
    let made: Vec<(JurId, String)> = w.polity.offices.iter().filter(|o| !o.abolished && o.created_by == Some(sid)).map(|o| (o.jur, o.def.name.clone()))
        .chain(w.polity.bodies.iter().filter(|b| !b.abolished && b.created_by == Some(sid)).map(|b| (b.jur, b.def.name.clone()))).collect();
    let title = title_of(w, sid);
    super::repeal(w, sid, &format!("lapsed after {days} days"));
    for (jur, name) in made {
        if gov::abolish(w, jur, &name) { w.chronicle_about("politics", format!("The {} is abolished as \"{title}\" lapses.", name.trim()), Vec::new(), Some(sid)); }
    }
}

/// See `law::repeal`.
pub fn repeal(w: &mut World, id: StatuteId, how: &str) -> bool {
    let Some(pos) = w.statutes.iter().position(|s| s.id == id && (s.is_active() || s.status == StatuteStatus::Suspended)) else { return false };
    w.law.suspended.retain(|e| e.0 != id);
    let day = w.day();
    let (jur, title, clauses, struck) = {
        let s = &mut w.statutes[pos];
        s.status = StatuteStatus::Repealed;
        s.repealed_day = Some(day);
        (s.jur, s.title.clone(), s.clauses.clone(), s.struck.clone())
    };
    rebuild(w);
    w.law.pending.retain(|p| p.statute != id);
    let mut rezone_needed = false;
    for (ci, c) in clauses.iter().enumerate() {
        if struck.contains(&(ci as u32)) { continue; }
        if matches!(c, Clause::Zone(_)) { rezone_needed = true; }
        undo(w, id, jur, ci, c);
    }
    if rezone_needed { zoning::rezone(w, None); }
    let by = if how.trim().is_empty() { String::new() } else { format!(" ({})", how.trim()) };
    w.chronicle_about("law", format!("\"{title}\" has been repealed{by}."), Vec::new(), Some(id));
    true
}

/// See `law::strike`.
pub fn strike(w: &mut World, sid: StatuteId, clause: Option<usize>, by: &str) {
    match clause {
        None => {
            if super::repeal(w, sid, &format!("struck down by {}", by.trim())) {
                w.chronicle_about("law", format!("{} struck down \"{}\".", by.trim(), title_of(w, sid)), Vec::new(), Some(sid));
            }
        }
        Some(i) => {
            let Some(s) = w.statute(sid) else { return };
            if !s.is_active() || i >= s.clauses.len() || s.struck.contains(&(i as u32)) { return; }
            let (jur, c) = (s.jur, s.clauses[i].clone());
            if let Some(s) = w.statute_mut(sid) { s.struck.push(i as u32); }
            rebuild(w);
            undo(w, sid, jur, i, &c);
            if matches!(c, Clause::Zone(_)) { zoning::rezone(w, None); }
            w.chronicle_about("law", format!("{} struck down clause {} of \"{}\" ({}).", by.trim(), i + 1, title_of(w, sid), c.kind().replace('_', " ")), Vec::new(), Some(sid));
        }
    }
}
