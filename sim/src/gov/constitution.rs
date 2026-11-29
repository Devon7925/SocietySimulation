//! The standing structure: jurisdictions, offices, bodies and procedures, and
//! the one place where anybody gains or loses a seat.
use super::*;
use crate::{decide, law};

/// Days of income an office is worth in respect when gained, and costs when lost.
const HONOR_OFFICE: f32 = 2.0;
const HONOR_SEAT: f32 = 1.0;

pub(super) fn actor_name(w: &World, a: Actor) -> String {
    match a {
        Actor::Player => "the founder".to_string(),
        Actor::Person(p) => w.persons.get(p.ix()).map(|p| p.full_name()).unwrap_or_else(|| "someone".to_string()),
    }
}
pub(super) fn actor_persons(a: Actor) -> Vec<PersonId> { match a { Actor::Person(p) => vec![p], Actor::Player => Vec::new() } }

/// Respect gained (or, negative, lost), in days of the person's income.
pub(super) fn honor(w: &mut World, a: Actor, days: f32) {
    if let Actor::Person(p) = a {
        if p.ix() < w.persons.len() {
            let scale = decide::daily_scale(w, p);
            w.person_mut(p).felt.honored += days * scale;
        }
    }
}

fn valid_actor(w: &World, a: Actor) -> bool {
    match a { Actor::Player => true, Actor::Person(p) => w.persons.get(p.ix()).map(|x| x.present && x.alive).unwrap_or(false) }
}

/// The player (as themselves or as the person they live as) has lost a seat:
/// if that was their last office, count it.
fn after_loss(w: &mut World, who: Actor) {
    if who != w.polity.player_actor() || !w.polity.offices_of(who).is_empty() { return; }
    w.polity.player.deposed += 1;
    if who == Actor::Player {
        let town = w.town_name.clone();
        w.chronicle("politics", format!("The founder of {town} now holds no office and has no hand in its laws."));
    }
}

pub(super) fn create_jurisdiction(w: &mut World, name: &str, parent: Option<JurId>) -> JurId {
    let name = name.trim();
    if let Some(j) = w.polity.jurisdictions.iter().find(|j| j.name.eq_ignore_ascii_case(name)) { return j.id; }
    let id = JurId(w.polity.jurisdictions.len() as u32);
    let parent = parent.filter(|p| p.ix() < w.polity.jurisdictions.len());
    w.polity.jurisdictions.push(Jurisdiction {
        id, name: name.to_string(), parent, treasury: 0.0,
        procedure: ProcedureDef::default(), amend: ProcedureDef { constitutional: true, ..Default::default() },
        court: CourtDef::Summary, revenue_today: 0.0, spending_today: 0.0, shortfall_today: 0.0, amenity: 0.0,
    });
    if parent.is_none() && id.0 == 0 { w.polity.town = id; }
    id
}

pub(super) fn seat(w: &mut World, office: OfficeId, holder: Option<Actor>, how: &str) {
    let Some(o) = w.polity.offices.get(office.ix()) else { return };
    if let Some(a) = holder { if o.abolished || !valid_actor(w, a) { return; } }
    let (old, name, term, jur) = (o.holder, o.def.name.clone(), o.def.term_days, o.jur);
    let day = w.day();
    let ends = if term > 0 && holder.is_some() { Some(day + term as i32) } else { None };
    if old == holder {
        w.polity.office_mut(office).term_ends = ends;
        return;
    }
    {
        let o = w.polity.office_mut(office);
        o.holder = holder;
        o.since_day = day;
        o.term_ends = ends;
    }
    let place = w.polity.jur(jur).name.clone();
    let mut persons = Vec::new();
    if let Some(prev) = old {
        w.gov.last_holders.retain(|(o, _)| *o != office);
        w.gov.last_holders.push((office, prev));
        honor(w, prev, -HONOR_OFFICE);
        if let Actor::Person(p) = prev {
            persons.push(p);
            w.note(p, "politics", format!("I am no longer {name} of {place}: {how}."));
        }
    }
    if let Some(new) = holder {
        honor(w, new, HONOR_OFFICE);
        if let Actor::Person(p) = new {
            persons.push(p);
            w.note(p, "politics", format!("I am now {name} of {place} ({how})."));
        }
        // Seated by some other road while an election or appointment was pending: that is settled now.
        if how != "elected" { selection::cancel_elections(w, SeatRef::Office(office)); }
        w.gov.appointments.retain(|a| a.seat != SeatRef::Office(office));
        // The player back in office as themselves no longer lives as someone else.
        if new == Actor::Player && w.polity.player.possessing.is_some() {
            w.polity.player.possessing = None;
            w.polity.player.overrides = Overrides::default();
        }
    }
    let text = match (old, holder) {
        (Some(a), Some(b)) => format!("{} became {name} of {place} ({how}), in place of {}.", cap(&actor_name(w, b)), actor_name(w, a)),
        (None, Some(b)) => format!("{} became {name} of {place} ({how}).", cap(&actor_name(w, b))),
        (Some(a), None) => format!("{} is no longer {name} of {place}: {how}.", cap(&actor_name(w, a))),
        (None, None) => String::new(),
    };
    if !text.is_empty() { w.chronicle_about("politics", text, persons, None); }
    if let Some(prev) = old { after_loss(w, prev); }
}

pub(super) fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() }
}

/// A person named in a statute: by id ("12") or by full name.
fn named_person(w: &World, s: &str) -> Option<PersonId> {
    if let Ok(n) = s.parse::<u32>() {
        return w.persons.get(n as usize).filter(|p| p.present).map(|p| p.id);
    }
    w.persons.iter().find(|p| p.present && p.full_name().eq_ignore_ascii_case(s)).map(|p| p.id)
}

fn valid_jur(w: &World, jur: JurId) -> JurId { if jur.ix() < w.polity.jurisdictions.len() { jur } else { w.polity.town } }

pub(super) fn apply_office(w: &mut World, jur: JurId, def: &OfficeDef, source: Option<StatuteId>) -> OfficeId {
    let jur = valid_jur(w, jur);
    let day = w.day();
    let name = def.name.trim().to_string();
    let existing = w.polity.offices.iter().find(|o| !o.abolished && o.jur == jur && o.def.name.eq_ignore_ascii_case(&name)).map(|o| o.id);
    let id = match existing {
        Some(id) => {
            let o = w.polity.office_mut(id);
            o.def = def.clone();
            o.def.name = name;
            if source.is_some() { o.created_by = source; }
            // Whatever contest was under way was under the old rules.
            selection::cancel_elections(w, SeatRef::Office(id));
            w.gov.appointments.retain(|a| a.seat != SeatRef::Office(id));
            w.gov.retry.retain(|(s, _, _)| *s != SeatRef::Office(id));
            id
        }
        None => {
            let id = OfficeId(w.polity.offices.len() as u32);
            let mut d = def.clone();
            d.name = name;
            w.polity.offices.push(Office { id, jur, def: d, holder: None, since_day: day, term_ends: None, abolished: false, created_by: source });
            id
        }
    };
    let h = def.holder.trim().to_ascii_lowercase();
    if h == "keep" {
        let o = w.polity.office_mut(id);
        o.term_ends = if o.holder.is_some() && o.def.term_days > 0 { Some(day + o.def.term_days as i32) } else { None };
    } else if h == "player" {
        seat(w, id, Some(Actor::Player), "named in the law");
    } else if h.is_empty() {
        seat(w, id, None, "the office is to be filled anew");
    } else {
        match named_person(w, &h) {
            Some(p) => seat(w, id, Some(Actor::Person(p)), "named in the law"),
            None => seat(w, id, None, "the office is to be filled anew"),
        }
    }
    if !w.is_fork() && w.polity.office(id).holder.is_none() { selection::fill_office_now(w, id); }
    id
}

pub(super) fn apply_body(w: &mut World, jur: JurId, def: &BodyDef, source: Option<StatuteId>) -> BodyId {
    let jur = valid_jur(w, jur);
    let day = w.day();
    let name = def.name.trim().to_string();
    let existing = w.polity.bodies.iter().find(|b| !b.abolished && b.jur == jur && b.def.name.eq_ignore_ascii_case(&name)).map(|b| b.id);
    let id = match existing {
        Some(id) => {
            let old = w.polity.body(id).def.clone();
            {
                let b = w.polity.body_mut(id);
                b.def = def.clone();
                b.def.name = name.clone();
                if source.is_some() { b.created_by = source; }
            }
            selection::cancel_elections(w, SeatRef::Body(id));
            w.gov.appointments.retain(|a| a.seat != SeatRef::Body(id));
            w.gov.retry.retain(|(s, _, _)| *s != SeatRef::Body(id));
            // A different way of choosing, or of dividing the town, unseats everyone; otherwise
            // sitting members serve on (the last in losing their places if there are now fewer).
            let reshaped = std::mem::discriminant(&old.selection) != std::mem::discriminant(&def.selection) || old.by_ward != def.by_ward;
            let members = w.polity.body(id).members.clone();
            let keep = if reshaped { 0 } else { def.seats as usize };
            for m in members.iter().skip(keep) { remove_member(w, id, *m, &format!("the {name} was remade")); }
            let b = w.polity.body_mut(id);
            if b.def.term_days == 0 { b.term_ends = None; } else if b.term_ends.is_none() && !b.members.is_empty() { b.term_ends = Some(day + b.def.term_days as i32); }
            id
        }
        None => {
            let id = BodyId(w.polity.bodies.len() as u32);
            let mut d = def.clone();
            d.name = name;
            w.polity.bodies.push(Body { id, jur, def: d, members: Vec::new(), term_ends: None, abolished: false, created_by: source });
            id
        }
    };
    if !w.is_fork() { selection::fill_body_now(w, id); }
    id
}

pub(super) fn apply_procedure(w: &mut World, jur: JurId, def: &ProcedureDef) {
    let jur = valid_jur(w, jur);
    {
        let j = w.polity.jur_mut(jur);
        if def.constitutional { j.amend = def.clone(); } else { j.procedure = def.clone(); }
    }
    procedure::restart_bills(w, jur, def.constitutional);
}

pub(super) fn abolish(w: &mut World, jur: JurId, name: &str) -> bool {
    let jur = valid_jur(w, jur);
    let name = name.trim();
    let office = w.polity.offices.iter().find(|o| !o.abolished && o.def.name.eq_ignore_ascii_case(name) && w.polity.within(o.jur, jur)).map(|o| o.id);
    if let Some(id) = office {
        seat(w, id, None, "the office was abolished");
        w.polity.office_mut(id).abolished = true;
        selection::cancel_elections(w, SeatRef::Office(id));
        w.gov.appointments.retain(|a| a.seat != SeatRef::Office(id));
        w.gov.last_holders.retain(|(o, _)| *o != id);
        let (n, place) = (w.polity.office(id).def.name.clone(), w.polity.jur(w.polity.office(id).jur).name.clone());
        w.chronicle("politics", format!("The office of {n} of {place} is abolished."));
        return true;
    }
    let body = w.polity.bodies.iter().find(|b| !b.abolished && b.def.name.eq_ignore_ascii_case(name) && w.polity.within(b.jur, jur)).map(|b| b.id);
    if let Some(id) = body {
        let n = w.polity.body(id).def.name.clone();
        for m in w.polity.body(id).members.clone() { remove_member(w, id, m, ""); }
        w.polity.body_mut(id).abolished = true;
        selection::cancel_elections(w, SeatRef::Body(id));
        w.gov.appointments.retain(|a| a.seat != SeatRef::Body(id));
        let place = w.polity.jur(w.polity.body(id).jur).name.clone();
        w.chronicle("politics", format!("The {n} of {place} is abolished."));
        return true;
    }
    false
}

/// Give someone a seat on a body. False if they already sit or cannot.
pub(super) fn add_member(w: &mut World, body: BodyId, a: Actor, how: &str, ward: Option<JurId>) -> bool {
    let Some(b) = w.polity.bodies.get(body.ix()) else { return false };
    if b.abolished || b.members.contains(&a) || !valid_actor(w, a) { return false; }
    let (name, term) = (b.def.name.clone(), b.def.term_days);
    let day = w.day();
    {
        let b = w.polity.body_mut(body);
        b.members.push(a);
        if term > 0 && b.term_ends.is_none() { b.term_ends = Some(day + term as i32); }
    }
    if let Some(wd) = ward { w.gov.ward_seats.push(WardSeat { body, ward: wd, member: a }); }
    honor(w, a, HONOR_SEAT);
    if let Actor::Person(p) = a { w.note(p, "politics", format!("I have a seat on the {name} ({how}).")); }
    true
}

/// Take a seat away. A non-empty `why` puts a line in the chronicle.
pub(super) fn remove_member(w: &mut World, body: BodyId, a: Actor, why: &str) {
    let Some(b) = w.polity.bodies.get(body.ix()) else { return };
    if !b.members.contains(&a) { return; }
    let name = b.def.name.clone();
    w.polity.body_mut(body).members.retain(|m| *m != a);
    w.gov.ward_seats.retain(|s| !(s.body == body && s.member == a));
    honor(w, a, -HONOR_SEAT);
    if let Actor::Person(p) = a {
        if w.person(p).present { w.note(p, "politics", format!("I have lost my seat on the {name}.")); }
    }
    if !why.is_empty() {
        let who = cap(&actor_name(w, a));
        w.chronicle_about("politics", format!("{who} no longer sits on the {name}: {why}."), actor_persons(a), None);
    }
}

/// Salaries of offices and seats, paid each morning from the treasury that
/// owes them (as far as it can) to the holder as wage income. Moves coin;
/// creates none.
pub(super) fn pay_salaries(w: &mut World) {
    let mut due: Vec<(PersonId, JurId, f32, Option<StatuteId>)> = Vec::new();
    for o in w.polity.offices.iter().filter(|o| !o.abolished && o.def.salary > 0.0) {
        if let Some(Actor::Person(p)) = o.holder { due.push((p, o.jur, o.def.salary, o.created_by)); }
    }
    for b in w.polity.bodies.iter().filter(|b| !b.abolished && b.def.salary > 0.0) {
        for m in &b.members { if let Actor::Person(p) = m { due.push((*p, b.jur, b.def.salary, b.created_by)); } }
    }
    for (p, jur, amount, src) in due {
        if !w.person(p).present { continue; }
        let paid = law::treasury_pay(w, jur, amount, src);
        if paid > 0.0 { law::pay_income(w, p, paid, IncomeKind::Wage); }
    }
}
