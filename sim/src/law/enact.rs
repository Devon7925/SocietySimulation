//! Putting statutes into force and striking them from the book.
use super::ctx::*;
use super::*;
use crate::enforce;
use crate::gov;
use crate::polity::Actor;

fn register_sanction(w: &mut World, s: &Sanction) {
    if !s.add_status.trim().is_empty() { w.status_ix_or_add(s.add_status.trim()); }
}

/// Put a statute into force: assign its id, apply its one-off effects
/// (property, offices, units, minting, repeals...), index it, chronicle it.
pub fn enact(w: &mut World, mut s: Statute, passed_by: &str) -> StatuteId {
    if s.id.0 == 0 || w.statutes.iter().any(|x| x.id == s.id && x.is_active()) { s.id = next_id(w); }
    s.jur = resolve_jur(w, &s);
    if s.jurisdiction.trim().is_empty() && s.jur != w.polity.town { s.jurisdiction = jur_name(w, s.jur).to_string(); }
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
    for ci in 0..n {
        let Some(clause) = w.statute(id).and_then(|s| s.clauses.get(ci)).cloned() else { break };
        let r = Ref { statute: id, pos: pos as u32, clause: ci as u32, jur };
        apply(w, &r, &clause, &title);
    }
    rebuild(w);
    events::emit_about(w, EventKind::Enactment, sponsor);
    id
}

/// The immediate effect of one clause of a statute that has just come into force.
fn apply(w: &mut World, r: &Ref, clause: &Clause, title: &str) {
    let (sid, jur) = (r.statute, r.jur);
    match clause {
        Clause::Conduct(c) => register_sanction(w, &c.sanction),
        Clause::Price(p) => register_sanction(w, &p.sanction),
        Clause::Levy(_) | Clause::Subsidy(_) | Clause::Research { .. } | Clause::PublicWorks(_) => {}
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
        Clause::Property(p) => { property::execute_transfer(w, sid, &p.select, &p.to, p.compensation, None); }
        Clause::Office(def) => { gov::apply_office(w, jur, def, Some(sid)); }
        Clause::Body(def) => { gov::apply_body(w, jur, def, Some(sid)); }
        Clause::Procedure(def) => gov::apply_procedure(w, jur, def),
        Clause::Unit(def) => enforce::apply_unit(w, jur, def, Some(sid)),
        Clause::Instrument(def) => enforce::apply_instrument(w, jur, def, Some(sid)),
        Clause::Court(def) => {
            let before = w.polity.jur(jur).court.clone();
            w.law.prior_courts.retain(|(s, j, _)| !(*s == sid && *j == jur));
            w.law.prior_courts.push((sid, jur, before));
            w.polity.jur_mut(jur).court = def.clone();
        }
        Clause::Clerks { count, wage } => enforce::set_clerks(w, jur, *count, *wage),
        Clause::Assessment(a) => {
            if !w.assessment_names.iter().any(|n| n.eq_ignore_ascii_case(&a.name)) { w.assessment_names.push(a.name.clone()); }
            register_sanction(w, &a.sanction);
        }
        Clause::Abolish { name } => {
            if !gov::abolish(w, jur, name) { enforce::disband(w, name); }
        }
        Clause::Mint { amount, period } => {
            if *period == Period::Once {
                fiscal::mint(w, jur, *amount);
                w.chronicle_about("economy", format!("{} new coins were struck for the treasury.", coins(*amount)), Vec::new(), Some(sid));
            }
        }
        Clause::Repeal { statutes } => {
            for id in statutes {
                if *id != sid { repeal(w, *id, &format!("\"{title}\"")); }
            }
        }
        Clause::Declaration { text, rename_town } => {
            if !text.trim().is_empty() { w.chronicle_about("law", format!("It is declared: {}", text.trim()), Vec::new(), Some(sid)); }
            let new = rename_town.trim();
            if !new.is_empty() && new != w.town_name {
                let old = std::mem::replace(&mut w.town_name, new.to_string());
                w.chronicle_about("law", format!("{old} shall henceforth be known as {new}."), Vec::new(), Some(sid));
            }
        }
    }
}

/// Strike a statute from the book. Its rules stop binding at once. Standing
/// things it set up are undone where that is meaningful: units it created
/// are disbanded, instruments it switched on are switched off, its clerks
/// are dismissed and its court gives way to the one before (unless another
/// statute in force says otherwise); statuses it alone defined lapse. Offices,
/// bodies and procedures it created stay until abolished or replaced.
pub fn repeal(w: &mut World, id: StatuteId, how: &str) -> bool {
    let Some(pos) = w.statutes.iter().position(|s| s.id == id && s.is_active()) else { return false };
    let day = w.day();
    let (jur, title, clauses) = {
        let s = &mut w.statutes[pos];
        s.status = StatuteStatus::Repealed;
        s.repealed_day = Some(day);
        (s.jur, s.title.clone(), s.clauses.clone())
    };
    rebuild(w);
    w.law.pending.retain(|p| p.statute != id);
    for c in &clauses {
        match c {
            Clause::Unit(_) => {
                let names: Vec<String> = w.polity.units.iter().filter(|u| !u.disbanded && u.created_by == Some(id)).map(|u| u.def.name.clone()).collect();
                for n in names { enforce::disband(w, &n); }
            }
            Clause::Instrument(def) => {
                if def.on { enforce::apply_instrument(w, jur, &InstrumentDef { on: false, ..def.clone() }, Some(id)); }
            }
            Clause::Clerks { wage, .. } => {
                // The latest statute still in force that employs clerks decides; else there are none.
                let standing = w.active_clauses().filter(|(s, _, _)| s.jur == jur).filter_map(|(_, _, c)| match c { Clause::Clerks { count, wage } => Some((*count, *wage)), _ => None }).last();
                let (count, wage) = standing.unwrap_or((0, *wage));
                enforce::set_clerks(w, jur, count, wage);
            }
            Clause::Court(_) => {
                let standing = w.active_clauses().filter(|(s, _, _)| s.jur == jur).filter_map(|(_, _, c)| match c { Clause::Court(d) => Some(d.clone()), _ => None }).last();
                let prior = w.law.prior_courts.iter().position(|(s, j, _)| *s == id && *j == jur).map(|i| w.law.prior_courts.remove(i).2);
                if let Some(court) = standing.or(prior) { w.polity.jur_mut(jur).court = court; }
            }
            Clause::Status(rule) => {
                let still = w.active_clauses().any(|(_, _, c)| matches!(c, Clause::Status(r) if r.name.eq_ignore_ascii_case(&rule.name)));
                if !still {
                    if let Some(ix) = w.status_ix(&rule.name) {
                        for p in 0..w.persons.len() { status::set_ix(w, PersonId(p as u32), ix, false); }
                    }
                }
            }
            _ => {}
        }
    }
    let by = if how.trim().is_empty() { String::new() } else { format!(" ({})", how.trim()) };
    w.chronicle_about("law", format!("\"{title}\" has been repealed{by}."), Vec::new(), Some(id));
    true
}
