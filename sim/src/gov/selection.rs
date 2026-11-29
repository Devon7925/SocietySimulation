//! How seats are filled: every `statute::Selection`, for offices and bodies.
//!
//! A selection runs when a seat is created empty, falls vacant or a term
//! ends. Who puts themselves forward - as a candidate, a bidder or a usurper -
//! is whoever finds the seat worth having: salary against their usual income,
//! standing, and what they could do with it for the things they care about,
//! less the bother and the risk.
use super::constitution::{actor_name, actor_persons, add_member, cap, remove_member};
use super::draft::{self, Proposal};
use super::tally::{self, FirstRound};
use super::*;
use crate::forecast::{self, Change};
use crate::{decide, enforce, law, scope};
use std::cmp::Ordering;

/// Days between the call of an election and polling day.
pub(super) const NOMINATION_DAYS: i32 = 3;
/// How far a change in a voter's own wellbeing since they grew used to things moves their rating of whoever holds the seat (as a forecast change of the same size would, twice over: it has happened).
const RECORD: f32 = 8.0;
pub(super) const POLL_OPENS: f32 = 8.0;
pub(super) const POLL_CLOSES: f32 = 20.0;
const MAX_CANDIDATES: usize = 6;
/// How many of the keenest get a full search for what they would do with the seat.
const SEARCHES: usize = 8;
/// The most a platform can add to what a seat is worth.
const PLATFORM_CAP: f32 = 0.6;
const RETRY_DAYS: i32 = 7;
/// No coup against someone who took the office this recently.
const COUP_REST_DAYS: i32 = 14;

pub(super) fn holds(w: &World, expr: &str, p: PersonId) -> bool { expr.trim().is_empty() || scope::person_bool(w, expr, p, false) }
pub(super) fn eligible(w: &World, p: PersonId, expr: &str) -> bool {
    let x = w.person(p);
    x.present && x.alive && holds(w, expr, p)
}
pub(super) fn ward_of(w: &World, p: PersonId) -> Option<JurId> { w.home_of(p).map(|h| w.place(h).ward) }
fn is_played(w: &World, p: PersonId) -> bool { w.polity.player.possessing == Some(p) }

/// What this module needs to know about a seat, office or body alike.
#[derive(Clone)]
pub(super) struct SeatInfo {
    pub jur: JurId,
    pub name: String,
    pub selection: Selection,
    pub term_days: u32,
    pub salary: f32,
    pub eligibility: Expr,
    pub powers: Vec<Power>,
    pub is_body: bool,
    pub created_by: Option<StatuteId>,
}
pub(super) fn seat_info(w: &World, s: SeatRef) -> Option<SeatInfo> {
    match s {
        SeatRef::Office(id) => w.polity.offices.get(id.ix()).filter(|o| !o.abolished).map(|o| SeatInfo {
            jur: o.jur, name: o.def.name.clone(), selection: o.def.selection.clone(), term_days: o.def.term_days, salary: o.def.salary,
            eligibility: o.def.eligibility.clone(), powers: o.def.powers.clone(), is_body: false, created_by: o.created_by,
        }),
        SeatRef::Body(id) => w.polity.bodies.get(id.ix()).filter(|b| !b.abolished).map(|b| SeatInfo {
            jur: b.jur, name: b.def.name.clone(), selection: b.def.selection.clone(), term_days: b.def.term_days, salary: b.def.salary,
            eligibility: b.def.eligibility.clone(), powers: Vec::new(), is_body: true, created_by: b.created_by,
        }),
    }
}
fn seat_title(w: &World, info: &SeatInfo, ward: Option<JurId>) -> String {
    let place = w.polity.jur(ward.unwrap_or(info.jur)).name.clone();
    if info.is_body { format!("the {} ({place})", info.name) } else { format!("{} of {place}", info.name) }
}

/// Could the holder of this seat introduce ordinary bills, or constitutional ones?
pub(super) fn seat_legislates(w: &World, info: &SeatInfo) -> (bool, bool) {
    if info.powers.contains(&Power::Decree) { return (true, true); }
    let named = |p: &ProcedureDef| p.proposers.iter().any(|pr| match pr {
        Proposer::Office { name } => !info.is_body && name.eq_ignore_ascii_case(&info.name),
        Proposer::Body { name } => info.is_body && name.eq_ignore_ascii_case(&info.name),
        Proposer::Initiative { .. } => false,
    });
    (w.polity.jurisdictions.iter().any(|j| named(&j.procedure)), w.polity.jurisdictions.iter().any(|j| named(&j.amend)))
}

/// How far two people see the standing statutes alike, -1..=1.
pub fn alignment(w: &World, a: PersonId, b: PersonId) -> f32 {
    if a == b { return 1.0; }
    let (pa, pb) = (w.person(a), w.person(b));
    let (mut sum, mut n) = (0.0, 0);
    for (sid, oa) in &pa.opinions {
        if let Some(ob) = pb.opinion(*sid) {
            if w.statute(*sid).map(|s| s.is_active()).unwrap_or(false) { sum += oa * ob; n += 1; }
        }
    }
    if n == 0 { 0.0 } else { sum / n as f32 }
}

/// Whom `chooser` would put in a seat: the one they most expect to serve
/// their interests - who sees the laws as they do and whom they hold dear.
pub(super) fn choose_for(w: &World, chooser: PersonId, pool: &[PersonId]) -> Option<PersonId> {
    let mut best: Option<(PersonId, f32)> = None;
    for c in pool.iter().copied().filter(|c| *c != chooser) {
        let s = alignment(w, chooser, c) + decide::regard(w, chooser, c);
        if best.map(|(_, b)| s > b).unwrap_or(true) { best = Some((c, s)); }
    }
    best.map(|(c, _)| c)
}

/// What a seat is worth to a person before counting what they could do with
/// it: pay against their usual income (as far as they care for wealth) and
/// standing (as far as they care for esteem), less the bother (their taste
/// for leisure) and the danger of being in the crowd's sights (their aversion to risk).
pub(super) fn worth_base(w: &World, p: PersonId, info: &SeatInfo) -> f32 {
    let pr = &w.person(p).prefs;
    let pay = info.salary / decide::daily_scale(w, p) * (0.5 + pr[Pref::Wealth]);
    let prestige = if info.is_body { 0.35 } else { 0.5 } + 0.15 * info.powers.len() as f32;
    let bother = 0.1 + pr[Pref::Leisure] * if info.is_body { 0.35 } else { 0.5 };
    let exposed = info.powers.iter().any(|x| matches!(x, Power::Decree | Power::Command));
    let risk = (1.0 - pr[Pref::Risk]) * (0.1 + w.gov.unrest.share_yesterday * if exposed { 1.5 } else { 0.4 });
    pay + pr[Pref::Esteem] * prestige - bother - risk
}

/// What holding this seat is worth to a person, all told (positive = worth having).
pub fn office_worth(w: &World, p: PersonId, seat: SeatRef) -> f32 {
    let Some(info) = seat_info(w, seat) else { return 0.0 };
    if p.ix() >= w.persons.len() { return 0.0; }
    let (ordinary, constitutional) = seat_legislates(w, &info);
    let mut worth = worth_base(w, p, &info);
    if ordinary || constitutional {
        if let Some((_, v)) = draft::platform(w, p, info.jur, ordinary, constitutional) { worth += v.clamp(0.0, PLATFORM_CAP); }
    }
    worth
}

pub(super) struct Interest {
    pub person: PersonId,
    pub worth: f32,
    pub platform: Option<Proposal>,
}
/// Those in `pool` for whom the seat is worth having, keenest first.
pub(super) fn interested(w: &World, seat: SeatRef, pool: &[PersonId]) -> Vec<Interest> {
    let Some(info) = seat_info(w, seat) else { return Vec::new() };
    let (ordinary, constitutional) = seat_legislates(w, &info);
    let legis = ordinary || constitutional;
    let mut v: Vec<(PersonId, f32)> = pool.iter().map(|p| (*p, worth_base(w, *p, &info))).filter(|(_, b)| *b + if legis { PLATFORM_CAP } else { 0.0 } > 0.0).collect();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    let mut out = Vec::new();
    for (i, (p, base)) in v.into_iter().enumerate() {
        let (mut worth, mut platform) = (base, None);
        if legis && i < SEARCHES {
            if let Some((pr, val)) = draft::platform(w, p, info.jur, ordinary, constitutional) {
                worth += val.clamp(0.0, PLATFORM_CAP);
                platform = Some(pr);
            }
        }
        if worth > 0.0 { out.push(Interest { person: p, worth, platform }); }
    }
    out.sort_by(|a, b| b.worth.partial_cmp(&a.worth).unwrap_or(Ordering::Equal).then(a.person.cmp(&b.person)));
    out
}

fn eligible_pool(w: &World, info: &SeatInfo, seat: SeatRef) -> Vec<PersonId> {
    let members: Vec<Actor> = match seat { SeatRef::Body(b) => w.polity.body(b).members.clone(), SeatRef::Office(_) => Vec::new() };
    w.persons.iter().filter(|p| p.present && eligible(w, p.id, &info.eligibility) && !members.contains(&Actor::Person(p.id))).map(|p| p.id).collect()
}

/// Put a person in a seat of either kind.
fn install(w: &mut World, seat: SeatRef, p: PersonId, how: &str, ward: Option<JurId>) {
    match seat {
        SeatRef::Office(o) => super::seat(w, o, Some(Actor::Person(p)), how),
        SeatRef::Body(b) => {
            if add_member(w, b, Actor::Person(p), how, ward) {
                let (name, who) = (w.polity.body(b).def.name.clone(), w.person(p).full_name());
                w.chronicle_about("politics", format!("{who} took a seat on the {name} ({how})."), vec![p], None);
            }
        }
    }
}

// ------------------------------------------------------------ bookkeeping

fn retry_blocked(w: &World, seat: SeatRef, ward: Option<JurId>) -> bool {
    let day = w.day();
    w.gov.retry.iter().any(|(s, wd, until)| *s == seat && *wd == ward && day < *until)
}
fn set_retry(w: &mut World, seat: SeatRef, ward: Option<JurId>) {
    let until = w.day() + RETRY_DAYS;
    w.gov.retry.retain(|(s, wd, _)| !(*s == seat && *wd == ward));
    w.gov.retry.push((seat, ward, until));
}
fn last_holder(w: &World, o: OfficeId) -> Option<Actor> { w.gov.last_holders.iter().find(|(id, _)| *id == o).map(|(_, a)| *a) }

fn add_pending(w: &mut World, seat: SeatRef, by: &str) {
    if w.gov.appointments.iter().any(|a| a.seat == seat) { return; }
    let day = w.day();
    w.gov.appointments.push(PendingAppointment { seat, by: by.to_string(), since_day: day });
}
/// Seats waiting for the player to name someone.
pub fn pending_appointments(w: &World) -> &[PendingAppointment] { &w.gov.appointments }
/// The player names someone to a seat that is theirs to fill.
pub fn player_appoint(w: &mut World, seat: SeatRef, whom: PersonId) -> Result<(), String> {
    let Some(ix) = w.gov.appointments.iter().position(|a| a.seat == seat) else { return Err("that seat is not waiting on you".into()) };
    let Some(info) = seat_info(w, seat) else { w.gov.appointments.remove(ix); return Err("that seat no longer exists".into()) };
    if whom.ix() >= w.persons.len() { return Err("there is no such person".into()); }
    if !eligible(w, whom, &info.eligibility) { return Err(format!("{} may not hold that seat", w.person(whom).full_name())); }
    let by = w.gov.appointments[ix].by.clone();
    match seat {
        SeatRef::Office(_) => { w.gov.appointments.remove(ix); }
        SeatRef::Body(b) => {
            if w.polity.body(b).members.contains(&Actor::Person(whom)) { return Err("they already sit there".into()); }
            if w.polity.body(b).members.len() + 1 >= w.polity.body(b).def.seats as usize { w.gov.appointments.remove(ix); }
        }
    }
    install(w, seat, whom, &format!("appointed by the {by}"), None);
    Ok(())
}

// --------------------------------------------------- the simpler selections

#[derive(PartialEq)]
enum Fill { Done, Wait, Nobody }

/// The eldest living child of `p`, failing that their nearest kin, among those who may hold the seat.
pub(super) fn heir(w: &World, p: PersonId, eligibility: &str) -> Option<PersonId> {
    let per = w.person(p);
    let ok = |c: &PersonId| *c != p && eligible(w, *c, eligibility);
    let by_age = |v: &mut Vec<PersonId>| { v.sort_by_key(|c| (w.person(*c).birth_day, c.0)); v.dedup(); };
    let mut kids = per.children.clone();
    by_age(&mut kids);
    if let Some(c) = kids.iter().copied().find(|c| ok(c)) { return Some(c); }
    for k in &kids {
        let mut g = w.person(*k).children.clone();
        by_age(&mut g);
        if let Some(c) = g.into_iter().find(|c| ok(c)) { return Some(c); }
    }
    let mut sibs: Vec<PersonId> = [per.mother, per.father].iter().flatten().flat_map(|par| w.person(*par).children.clone()).collect();
    by_age(&mut sibs);
    if let Some(c) = sibs.iter().copied().find(|c| ok(c)) { return Some(c); }
    for s in &sibs {
        let mut g = w.person(*s).children.clone();
        by_age(&mut g);
        if let Some(c) = g.into_iter().find(|c| ok(c)) { return Some(c); }
    }
    [per.spouse, per.mother, per.father].into_iter().flatten().find(|c| ok(c))
}

/// The choice of a body: each member names their own favourite; most names wins.
fn body_choice(w: &World, members: &[Actor], pool: &[PersonId]) -> Option<PersonId> {
    let mut counts: Vec<(PersonId, u32)> = Vec::new();
    for m in members {
        let Actor::Person(mp) = m else { continue };
        if !w.person(*mp).present { continue; }
        if let Some(c) = choose_for(w, *mp, pool) {
            match counts.iter_mut().find(|(p, _)| *p == c) { Some(e) => e.1 += 1, None => counts.push((c, 1)) }
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    counts.first().map(|(p, _)| *p)
}

fn appoint(w: &mut World, seat: SeatRef, info: &SeatInfo, appointer: &str, ward: Option<JurId>) -> Fill {
    let pool = eligible_pool(w, info, seat);
    if let Some(aid) = w.polity.office_by_name(info.jur, appointer) {
        let name = w.polity.office(aid).def.name.clone();
        match w.polity.office(aid).holder {
            None => Fill::Wait,
            Some(a) if a == w.polity.player_actor() => { add_pending(w, seat, &name); Fill::Wait }
            Some(Actor::Player) => Fill::Wait,
            Some(Actor::Person(ch)) => match choose_for(w, ch, &pool) {
                Some(pick) => { install(w, seat, pick, &format!("appointed by the {name}"), ward); Fill::Done }
                None => Fill::Nobody,
            },
        }
    } else if let Some(bid) = w.polity.body_by_name(info.jur, appointer) {
        let (name, members) = (w.polity.body(bid).def.name.clone(), w.polity.body(bid).members.clone());
        if members.is_empty() { return Fill::Wait; }
        match body_choice(w, &members, &pool) {
            Some(pick) => { install(w, seat, pick, &format!("chosen by the {name}"), ward); Fill::Done }
            None => Fill::Nobody,
        }
    } else {
        Fill::Wait
    }
}

/// Sell the seat. Those for whom it is worth having bid what it is worth to
/// them, as far as their purse allows; the highest bidder pays just over what
/// the runner-up would, into the treasury. Coin moves; none is made or lost.
fn auction(w: &mut World, seat: SeatRef, info: &SeatInfo) -> Fill {
    let pool = eligible_pool(w, info, seat);
    let horizon = if info.term_days > 0 { info.term_days.min(56) } else { 56 } as f32;
    let mut bids: Vec<(PersonId, f32)> = interested(w, seat, &pool).into_iter().filter_map(|i| {
        let value = i.worth * decide::daily_scale(w, i.person) * horizon * 0.5;
        let purse = w.hh_of(i.person).money.max(0.0) * 0.8;
        let bid = value.min(purse);
        (bid >= 1.0).then_some((i.person, bid))
    }).collect();
    bids.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    let Some((winner, top)) = bids.first().copied() else { return Fill::Nobody };
    let price = bids.get(1).map(|(_, b)| b + 1.0).unwrap_or(1.0).min(top).max(1.0);
    w.hh_of_mut(winner).money -= price;
    law::treasury_collect(w, info.jur, price, info.created_by);
    w.note(winner, "money", format!("Paid {price:.0} coins for the place of {}.", info.name));
    install(w, seat, winner, &format!("bought at auction for {price:.0} coins"), None);
    Fill::Done
}

fn fill_office(w: &mut World, id: OfficeId) -> Fill {
    let seat = SeatRef::Office(id);
    let Some(info) = seat_info(w, seat) else { return Fill::Wait };
    let current = w.polity.office(id).holder;
    match info.selection.clone() {
        Selection::Lottery { pool } => {
            let c: Vec<PersonId> = eligible_pool(w, &info, seat).into_iter().filter(|p| holds(w, &pool, *p)).collect();
            if c.is_empty() { return Fill::Nobody; }
            let pick = c[w.rng.index(c.len())];
            install(w, seat, pick, "drawn by lot", None);
            Fill::Done
        }
        Selection::Heredity => match current.or(last_holder(w, id)) {
            Some(Actor::Person(prev)) => match heir(w, prev, &info.eligibility) {
                Some(h) => { install(w, seat, h, "by inheritance", None); Fill::Done }
                None => Fill::Nobody,
            },
            _ => Fill::Nobody,
        },
        Selection::Merit { score } => {
            let mut best: Option<(PersonId, f32)> = None;
            for p in eligible_pool(w, &info, seat) {
                let s = scope::person_num(w, &score, p, f32::NEG_INFINITY);
                if s.is_finite() && best.map(|(_, b)| s > b).unwrap_or(true) { best = Some((p, s)); }
            }
            match best {
                Some((p, _)) => { install(w, seat, p, "on merit", None); Fill::Done }
                None => Fill::Nobody,
            }
        }
        Selection::Appointment { appointer } => appoint(w, seat, &info, &appointer, None),
        Selection::Cooptation => match current.or(last_holder(w, id)) {
            Some(Actor::Person(prev)) if !is_played(w, prev) => {
                let pool = eligible_pool(w, &info, seat);
                match choose_for(w, prev, &pool) {
                    Some(pick) => { install(w, seat, pick, "named by their predecessor", None); Fill::Done }
                    None => Fill::Nobody,
                }
            }
            Some(_) => { add_pending(w, seat, &info.name); Fill::Wait }
            None => Fill::Nobody,
        },
        Selection::Auction => auction(w, seat, &info),
        Selection::Fixed | Selection::Force | Selection::Election { .. } => Fill::Wait,
    }
}

/// Fill a vacant office by its rule, or set the filling in motion.
pub(super) fn fill_office_now(w: &mut World, id: OfficeId) {
    let seat = SeatRef::Office(id);
    let Some(info) = seat_info(w, seat) else { return };
    match info.selection {
        Selection::Fixed | Selection::Force => {}
        Selection::Election { .. } => {
            if !election_pending(w, seat, None) {
                let day = w.day() + NOMINATION_DAYS;
                call_election(w, seat, None, 1, false, day);
            }
        }
        _ => {
            if fill_office(w, id) == Fill::Nobody {
                set_retry(w, seat, None);
                let title = seat_title(w, &info, None);
                w.chronicle("politics", format!("Nobody could be found to be {title}; the place stands empty."));
            }
        }
    }
}

fn fill_body(w: &mut World, id: BodyId) -> Fill {
    let seat = SeatRef::Body(id);
    let Some(info) = seat_info(w, seat) else { return Fill::Wait };
    let vacancies = (w.polity.body(id).def.seats as usize).saturating_sub(w.polity.body(id).members.len());
    if vacancies == 0 { return Fill::Done; }
    let mut result = Fill::Done;
    for _ in 0..vacancies {
        let r = match info.selection.clone() {
            Selection::Lottery { pool } => {
                let c: Vec<PersonId> = eligible_pool(w, &info, seat).into_iter().filter(|p| holds(w, &pool, *p)).collect();
                if c.is_empty() { Fill::Nobody } else { let pick = c[w.rng.index(c.len())]; install(w, seat, pick, "drawn by lot", None); Fill::Done }
            }
            Selection::Merit { score } => {
                let mut best: Option<(PersonId, f32)> = None;
                for p in eligible_pool(w, &info, seat) {
                    let s = scope::person_num(w, &score, p, f32::NEG_INFINITY);
                    if s.is_finite() && best.map(|(_, b)| s > b).unwrap_or(true) { best = Some((p, s)); }
                }
                match best { Some((p, _)) => { install(w, seat, p, "on merit", None); Fill::Done } None => Fill::Nobody }
            }
            Selection::Appointment { appointer } => appoint(w, seat, &info, &appointer, None),
            Selection::Cooptation => {
                let members = w.polity.body(id).members.clone();
                let pool = eligible_pool(w, &info, seat);
                if members.is_empty() {
                    // Nobody sits yet to do the choosing: whoever wrote the body into law takes the first seat.
                    match info.created_by.and_then(|s| w.statute(s)).and_then(|s| s.sponsor) {
                        Some(Actor::Person(p)) if pool.contains(&p) => { install(w, seat, p, "as its founder", None); Fill::Done }
                        Some(a) if a == w.polity.player_actor() => { add_pending(w, seat, &info.name); Fill::Wait }
                        _ if pool.is_empty() => Fill::Nobody,
                        _ => { let pick = pool[w.rng.index(pool.len())]; install(w, seat, pick, "drawn by lot to begin it", None); Fill::Done }
                    }
                } else {
                    match body_choice(w, &members, &pool) {
                        Some(pick) => { install(w, seat, pick, "chosen by the sitting members", None); Fill::Done }
                        None => Fill::Nobody,
                    }
                }
            }
            Selection::Auction => auction(w, seat, &info),
            // Seats pass to heirs as they fall vacant (see `departures`); an empty hereditary house stays empty.
            Selection::Heredity | Selection::Fixed | Selection::Force | Selection::Election { .. } => Fill::Wait,
        };
        if r != Fill::Done { result = r; break; }
    }
    result
}

/// Fill a body's empty seats by its rule, or set the filling in motion.
pub(super) fn fill_body_now(w: &mut World, id: BodyId) {
    let seat = SeatRef::Body(id);
    let Some(info) = seat_info(w, seat) else { return };
    let body = w.polity.body(id).clone();
    match info.selection {
        Selection::Election { .. } => call_body_elections(w, &body, false),
        Selection::Fixed | Selection::Force | Selection::Heredity => {}
        _ => {
            if body.members.len() < body.def.seats as usize && !retry_blocked(w, seat, None) && fill_body(w, id) == Fill::Nobody { set_retry(w, seat, None); }
        }
    }
}

fn call_body_elections(w: &mut World, body: &Body, term_due: bool) {
    let seat = SeatRef::Body(body.id);
    let poll_day = match body.term_ends { Some(t) if term_due && t > w.day() => t, _ => w.day() + NOMINATION_DAYS };
    if body.def.by_ward && !w.polity.wards.is_empty() {
        for ward in w.polity.wards.clone() {
            let has = w.gov.ward_seats.iter().any(|s| s.body == body.id && s.ward == ward);
            if (term_due || !has) && !election_pending(w, seat, Some(ward)) && !retry_blocked(w, seat, Some(ward)) {
                call_election(w, seat, Some(ward), 1, term_due, poll_day);
            }
        }
    } else {
        let vacancies = (body.def.seats as usize).saturating_sub(body.members.len()) as u32;
        if (term_due || vacancies > 0) && !election_pending(w, seat, None) && !retry_blocked(w, seat, None) {
            call_election(w, seat, None, if term_due { body.def.seats } else { vacancies }, term_due, poll_day);
        }
    }
}

// ------------------------------------------------------------ the morning

pub(super) fn morning(w: &mut World) {
    departures(w);
    review_offices(w);
    review_bodies(w);
    elections_morning(w);
    coups(w);
    let day = w.day();
    w.gov.retry.retain(|(_, _, until)| *until > day);
}

/// Seats whose holders have died or left fall vacant.
fn departures(w: &mut World) {
    for i in 0..w.polity.offices.len() {
        let o = &w.polity.offices[i];
        if o.abolished { continue; }
        if let Some(Actor::Person(p)) = o.holder {
            let per = w.person(p);
            if !per.present {
                let why = if per.alive { "they left the town" } else { "they died" };
                super::seat(w, OfficeId(i as u32), None, why);
            }
        }
    }
    for i in 0..w.polity.bodies.len() {
        if w.polity.bodies[i].abolished { continue; }
        let id = BodyId(i as u32);
        for m in w.polity.bodies[i].members.clone() {
            let Actor::Person(p) = m else { continue };
            if w.person(p).present { continue; }
            let why = if w.person(p).alive { "they left the town" } else { "they died" };
            remove_member(w, id, m, why);
            if matches!(w.polity.body(id).def.selection, Selection::Heredity) {
                let elig = w.polity.body(id).def.eligibility.clone();
                let members = w.polity.body(id).members.clone();
                if let Some(h) = heir(w, p, &elig).filter(|h| !members.contains(&Actor::Person(*h))) { install(w, SeatRef::Body(id), h, "by inheritance", None); }
            }
        }
    }
}

fn review_offices(w: &mut World) {
    let day = w.day();
    for i in 0..w.polity.offices.len() {
        let o = &w.polity.offices[i];
        if o.abolished { continue; }
        let (id, seat) = (o.id, SeatRef::Office(o.id));
        let (vacant, term_ends, term_days) = (o.holder.is_none(), o.term_ends, o.def.term_days);
        let kind = o.def.selection.clone();
        match kind {
            Selection::Fixed | Selection::Force => {}
            Selection::Election { .. } => {
                let due = vacant || term_ends.map(|t| t - day <= NOMINATION_DAYS).unwrap_or(false);
                if due && !election_pending(w, seat, None) && !retry_blocked(w, seat, None) {
                    let poll_day = match term_ends { Some(t) if !vacant && t > day => t, _ => day + NOMINATION_DAYS };
                    call_election(w, seat, None, 1, !vacant, poll_day);
                }
            }
            _ => {
                let due = vacant || term_ends.map(|t| t <= day).unwrap_or(false);
                if !due || retry_blocked(w, seat, None) || w.gov.appointments.iter().any(|a| a.seat == seat) { continue; }
                if fill_office(w, id) == Fill::Nobody { set_retry(w, seat, None); }
                // Whoever holds it now (confirmed in place, or because nobody else could be found) begins a new term.
                let o = w.polity.office_mut(id);
                if o.holder.is_some() && o.term_ends.map(|t| t <= day).unwrap_or(false) {
                    o.term_ends = if term_days > 0 { Some(day + term_days as i32) } else { None };
                }
            }
        }
    }
}

fn review_bodies(w: &mut World) {
    let day = w.day();
    for i in 0..w.polity.bodies.len() {
        if w.polity.bodies[i].abolished { continue; }
        let body = w.polity.bodies[i].clone();
        let id = body.id;
        match body.def.selection {
            Selection::Fixed | Selection::Force => {}
            Selection::Election { .. } => {
                let term_due = body.term_ends.map(|t| t - day <= NOMINATION_DAYS).unwrap_or(false);
                call_body_elections(w, &body, term_due);
            }
            _ => {
                if body.term_ends.map(|t| t <= day).unwrap_or(false) {
                    // The term is up. Bodies that renew themselves (by co-optation or blood) simply carry on;
                    // the rest are emptied and chosen afresh.
                    if !matches!(body.def.selection, Selection::Cooptation | Selection::Heredity) {
                        for m in body.members.clone() { remove_member(w, id, m, ""); }
                        let name = body.def.name.clone();
                        w.chronicle("politics", format!("The term of the {name} has ended; its seats are to be filled again."));
                    }
                    w.polity.body_mut(id).term_ends = if body.def.term_days > 0 { Some(day + body.def.term_days as i32) } else { None };
                }
                fill_body_now(w, id);
            }
        }
    }
}

// --------------------------------------------------------------- elections

pub(super) fn election_pending(w: &World, seat: SeatRef, ward: Option<JurId>) -> bool { w.gov.elections.iter().any(|e| e.seat == seat && e.ward == ward) }
pub(super) fn cancel_elections(w: &mut World, seat: SeatRef) { w.gov.elections.retain(|e| e.seat != seat); }

fn townhall(w: &World) -> PlaceId { w.place_of_kind(PlaceKind::Townhall).unwrap_or(w.map.plaza) }

/// May this person stand in this election (the law of candidacy, not their wish)?
fn may_stand(w: &World, e: &Election, info: &SeatInfo, p: PersonId) -> bool {
    eligible(w, p, &info.eligibility) && holds(w, &e.candidacy, p) && e.ward.map(|wd| ward_of(w, p) == Some(wd)).unwrap_or(true)
}

/// The person puts their name forward, if the law lets them (`Action::StandForOffice`).
fn declare(w: &mut World, e: &mut Election, title: &str, i: Interest) -> bool {
    if e.candidates.iter().any(|c| c.person == i.person) { return false; }
    let value = i.worth.max(0.1) * decide::daily_scale(w, i.person) * 7.0;
    let hall = townhall(w);
    if !law::attempt(w, i.person, &Act::new(Action::StandForOffice, hall, value)).proceeds() { return false; }
    w.note(i.person, "politics", format!("I put my name forward for {title}."));
    e.candidates.push(Candidate { person: i.person, worth: i.worth, platform: i.platform, outlook: Vec::new(), foreseen: false, list: 0 });
    true
}

pub(super) fn call_election(w: &mut World, seat: SeatRef, ward: Option<JurId>, seats: u32, full: bool, poll_day: i32) {
    let Some(info) = seat_info(w, seat) else { return };
    let Selection::Election { method, franchise, weight, candidacy } = info.selection.clone() else { return };
    if seats == 0 { return; }
    let id = w.gov.next_election;
    w.gov.next_election += 1;
    let day = w.day();
    let mut e = Election {
        id, seat, jur: info.jur, ward, seats, full, method, franchise, weight, candidacy, called_day: day, poll_day: poll_day.max(day + 1),
        phase: ElectionPhase::Nominations, candidates: Vec::new(), lists: Vec::new(), ballots: Vec::new(), voted: Vec::new(), runoff: None,
    };
    let title = seat_title(w, &info, ward);
    // Sitting members are not candidates in a by-election for the empty places beside them.
    let sitting: Vec<Actor> = match seat { SeatRef::Body(b) if !full => w.polity.body(b).members.clone(), _ => Vec::new() };
    let pool: Vec<PersonId> = w.persons.iter().filter(|p| p.present && !is_played(w, p.id) && !sitting.contains(&Actor::Person(p.id)) && may_stand(w, &e, &info, p.id)).map(|p| p.id).collect();
    for i in interested(w, seat, &pool) {
        if e.candidates.len() >= MAX_CANDIDATES { break; }
        declare(w, &mut e, &title, i);
    }
    let names: Vec<String> = e.candidates.iter().map(|c| w.person(c.person).full_name()).collect();
    let when = WEEKDAYS[(e.poll_day.rem_euclid(7)) as usize];
    let standing = if names.is_empty() { "Nobody has yet put their name forward.".to_string() } else { format!("Standing: {}.", names.join(", ")) };
    let persons = e.candidates.iter().map(|c| c.person).collect();
    w.chronicle_about("politics", format!("An election for {title} is called for {when}. {standing}"), persons, None);
    w.gov.elections.push(e);
}

/// What a candidate's platform is forecast to do for each person: a real
/// forecast if one can be had (`foresee`, and today's budget allows),
/// otherwise its first-order effects.
fn outlook_of(w: &mut World, pr: &Proposal, foresee: bool) -> Vec<f32> {
    let change = match pr.kind { BillKind::Enact => Change::Enact(pr.statute.clone()), BillKind::Repeal => Change::Repeal(pr.target.unwrap_or(pr.statute.id)) };
    if foresee {
        if let Some(f) = forecast::try_forecast(w, &change) {
            if f.delta.iter().any(|d| *d != 0.0) { return f.delta; }
        }
    }
    let sign = if pr.kind == BillKind::Repeal { -1.0 } else { 1.0 };
    (0..w.persons.len()).map(|i| {
        let p = PersonId(i as u32);
        if !w.persons[i].present { return 0.0; }
        draft::FIRST_ORDER * sign * law::direct_impact(w, p, &pr.statute) / decide::daily_scale(w, p)
    }).collect()
}

/// Candidates gather into lists around the leading figures they most agree with.
fn form_lists(w: &World, e: &mut Election) {
    let n = e.candidates.len();
    let voters: Vec<PersonId> = w.persons.iter().filter(|p| p.present && holds(w, &e.franchise, p.id)).map(|p| p.id).collect();
    let standing: Vec<f32> = e.candidates.iter().map(|c| voters.iter().map(|v| decide::regard(w, *v, c.person)).sum()).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| standing[*b].partial_cmp(&standing[*a]).unwrap_or(Ordering::Equal).then(a.cmp(b)));
    let n_lists = ((n as f32).sqrt().round() as usize).clamp(2, n.min(e.seats.max(2) as usize));
    let leaders: Vec<usize> = order.iter().copied().take(n_lists).collect();
    let mut lists: Vec<Vec<u16>> = leaders.iter().map(|l| vec![*l as u16]).collect();
    for c in order.iter().copied().filter(|c| !leaders.contains(c)) {
        let me = e.candidates[c].person;
        let mut best = (0usize, f32::NEG_INFINITY);
        for (li, l) in leaders.iter().enumerate() {
            let s = alignment(w, me, e.candidates[*l].person) + decide::regard(w, me, e.candidates[*l].person);
            if s > best.1 { best = (li, s); }
        }
        lists[best.0].push(c as u16);
    }
    for (li, l) in lists.iter().enumerate() { for c in l { e.candidates[*c as usize].list = li as u16; } }
    e.lists = lists;
}

fn postpone_term(w: &mut World, seat: SeatRef) {
    let until = w.day() + RETRY_DAYS;
    match seat {
        SeatRef::Office(o) => { let o = w.polity.office_mut(o); if o.term_ends.is_some() { o.term_ends = Some(until); } }
        SeatRef::Body(b) => { let b = w.polity.body_mut(b); if b.term_ends.is_some() { b.term_ends = Some(until); } }
    }
}

/// On the morning of polling day nominations close and the polls open.
fn elections_morning(w: &mut World) {
    let day = w.day();
    let mut ix = 0;
    while ix < w.gov.elections.len() {
        if w.gov.elections[ix].phase != ElectionPhase::Nominations || w.gov.elections[ix].poll_day > day { ix += 1; continue; }
        let mut e = w.gov.elections.remove(ix);
        let Some(info) = seat_info(w, e.seat) else { continue };
        let title = seat_title(w, &info, e.ward);
        // The person the player lives as stands or not as the player says; left alone, they judge for themselves.
        if let Some(p) = w.polity.player.possessing {
            let said = w.polity.player.overrides.stand.iter().find(|(n, _)| n.eq_ignore_ascii_case(&info.name)).map(|(_, v)| *v);
            let allowed = may_stand(w, &e, &info, p);
            match said {
                Some(false) => e.candidates.retain(|c| c.person != p),
                Some(true) if allowed => { declare(w, &mut e, &title, Interest { person: p, worth: 0.1, platform: None }); }
                None if allowed => { if let Some(i) = interested(w, e.seat, &[p]).pop() { declare(w, &mut e, &title, i); } }
                _ => {}
            }
        }
        if e.candidates.is_empty() {
            w.chronicle("politics", format!("Nobody stood for {title}. The election is put off."));
            set_retry(w, e.seat, e.ward);
            postpone_term(w, e.seat);
            continue;
        }
        if e.candidates.len() <= e.seats as usize {
            let winners: Vec<PersonId> = e.candidates.iter().map(|c| c.person).collect();
            let names: Vec<String> = winners.iter().map(|p| w.person(*p).full_name()).collect();
            w.chronicle_about("politics", format!("{} stood unopposed for {title}.", names.join(" and ")), winners.clone(), None);
            finish_election(w, &e, &winners, "elected unopposed");
            continue;
        }
        // What each platform plainly does is known at once; what it is forecast to do is worked
        // out one platform a slot through the morning (`on_slot`), mostly before the polls open.
        for c in 0..e.candidates.len() {
            if let Some(pr) = e.candidates[c].platform.clone() { e.candidates[c].outlook = outlook_of(w, &pr, false); }
        }
        if e.method == VoteMethod::Proportional && e.seats > 1 { form_lists(w, &mut e); }
        e.phase = ElectionPhase::Polling;
        let names: Vec<String> = e.candidates.iter().map(|c| w.person(c.person).full_name()).collect();
        let persons = e.candidates.iter().map(|c| c.person).collect();
        w.chronicle_about("politics", format!("The polls for {title} are open at the town hall until evening. Standing: {}.", names.join(", ")), persons, None);
        w.gov.elections.insert(ix, e);
        ix += 1;
    }
}

fn polls_open(w: &World) -> bool { (POLL_OPENS..POLL_CLOSES).contains(&w.hour()) }

fn open_for(w: &World, e: &Election, p: PersonId) -> bool {
    e.phase != ElectionPhase::Nominations && e.poll_day == w.day() && !e.voted.contains(&p) && holds(w, &e.franchise, p) && e.ward.map(|wd| ward_of(w, p) == Some(wd)).unwrap_or(true)
}

pub(super) fn has_ballot(w: &World, p: PersonId) -> bool {
    !w.gov.elections.is_empty() && polls_open(w) && w.gov.elections.iter().any(|e| open_for(w, e, p))
}

/// How a voter rates a candidate: what the candidate's platform is forecast
/// to do for the voter (as the voter reads it), how alike the two see the
/// standing statutes, and what the voter thinks of them as a person.
/// Someone who already holds the seat is also judged on their record, which
/// to a voter is how the voter's own life has gone against what they were
/// used to while that person sat.
fn rate(w: &mut World, voter: PersonId, cand: PersonId, outlook: f32, sitting: bool) -> f32 {
    let seen = if outlook != 0.0 { decide::perceive(w, voter, outlook) } else { 0.0 };
    let record = if sitting { let v = w.person(voter); if v.civic.accustomed_set { (RECORD * (v.wellbeing.total - v.civic.accustomed)).clamp(-1.5, 1.5) } else { 0.0 } } else { 0.0 };
    (seen * 4.0).clamp(-1.5, 1.5) + record + 0.5 * alignment(w, voter, cand) + 0.8 * decide::regard(w, voter, cand)
}

pub(super) fn cast(w: &mut World, p: PersonId) {
    if w.gov.elections.is_empty() || !polls_open(w) { return; }
    for ix in 0..w.gov.elections.len() {
        if !open_for(w, &w.gov.elections[ix], p) { continue; }
        let field: Vec<(usize, PersonId, f32)> = {
            let e = &w.gov.elections[ix];
            e.candidates.iter().enumerate()
                .filter(|(c, _)| e.runoff.map(|(a, b)| *c == a as usize || *c == b as usize).unwrap_or(true))
                .map(|(c, x)| (c, x.person, x.outlook.get(p.ix()).copied().unwrap_or(0.0))).collect()
        };
        let mut scores: Vec<(usize, f32)> = Vec::with_capacity(field.len());
        let seat = w.gov.elections[ix].seat;
        for (c, cand, outlook) in field {
            let sitting = match seat { SeatRef::Office(o) => w.polity.office(o).holder == Some(Actor::Person(cand)), SeatRef::Body(b) => w.polity.body(b).members.contains(&Actor::Person(cand)) };
            let s = rate(w, p, cand, outlook, sitting);
            scores.push((c, s));
        }
        scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
        let mean = scores.iter().map(|(_, s)| *s).sum::<f32>() / scores.len().max(1) as f32;
        let approved = scores.iter().filter(|(_, s)| *s > mean).count().max(1) as u16;
        let weight_expr = w.gov.elections[ix].weight.clone();
        let weight = scope::person_num(w, &weight_expr, p, 1.0).max(0.0);
        let title = seat_info(w, w.gov.elections[ix].seat).map(|i| seat_title(w, &i, w.gov.elections[ix].ward)).unwrap_or_default();
        let first = scores.first().map(|(c, _)| w.person(w.gov.elections[ix].candidates[*c].person).full_name()).unwrap_or_default();
        let e = &mut w.gov.elections[ix];
        e.ballots.push(Ballot { weight, ranking: scores.iter().map(|(c, _)| *c as u16).collect(), approved });
        e.voted.push(p);
        w.note(p, "politics", format!("Voted in the election for {title}; {first} had my first choice."));
    }
}

pub(super) fn on_slot(w: &mut World) {
    if w.gov.elections.is_empty() { return; }
    let (day, hour) = (w.day(), w.hour());
    // One candidate's platform is forecast, if a forecast can be had in this slot.
    if forecast::free_now(w) {
        let next = w.gov.elections.iter().enumerate().filter(|(_, e)| e.phase != ElectionPhase::Nominations && e.poll_day == day)
            .find_map(|(i, e)| e.candidates.iter().position(|c| !c.foreseen && c.platform.is_some()).map(|c| (i, c)));
        if let Some((i, c)) = next {
            if let Some(pr) = w.gov.elections[i].candidates[c].platform.clone() {
                let outlook = outlook_of(w, &pr, true);
                let cand = &mut w.gov.elections[i].candidates[c];
                cand.outlook = outlook;
                cand.foreseen = true;
            }
        }
    }
    let mut ix = 0;
    while ix < w.gov.elections.len() {
        let e = &w.gov.elections[ix];
        let due = e.phase != ElectionPhase::Nominations && (e.poll_day < day || (e.poll_day == day && hour >= POLL_CLOSES));
        if due { close_poll(w, ix); } else { ix += 1; }
    }
}

fn num(x: f32) -> String { if (x - x.round()).abs() < 0.005 { format!("{x:.0}") } else { format!("{x:.1}") } }

/// Count the ballots of the election at `ix`. Removes it from the list unless
/// it goes to a second round.
fn close_poll(w: &mut World, ix: usize) {
    let mut e = w.gov.elections.remove(ix);
    let Some(info) = seat_info(w, e.seat) else { return };
    let title = seat_title(w, &info, e.ward);
    let n = e.candidates.len();
    if e.ballots.is_empty() {
        w.chronicle("politics", format!("Nobody came to vote for {title}. The election is put off."));
        set_retry(w, e.seat, e.ward);
        postpone_term(w, e.seat);
        return;
    }
    let mut lot: Vec<u32> = (0..n as u32).collect();
    w.rng.shuffle(&mut lot);
    let all = vec![true; n];
    let chosen: Vec<usize> = if e.phase == ElectionPhase::SecondRound {
        tally::plurality(&e.ballots, n, &lot).into_iter().collect()
    } else if e.method == VoteMethod::Runoff && e.seats == 1 {
        match tally::runoff_first_round(&e.ballots, n, &all, &lot) {
            Some(FirstRound::Winner(a)) => vec![a],
            Some(FirstRound::SecondRound(a, b)) => {
                let (na, nb) = (w.person(e.candidates[a].person).full_name(), w.person(e.candidates[b].person).full_name());
                e.phase = ElectionPhase::SecondRound;
                e.runoff = Some((a as u16, b as u16));
                e.ballots.clear();
                e.voted.clear();
                e.poll_day = w.day() + 2;
                let when = WEEKDAYS[(e.poll_day.rem_euclid(7)) as usize];
                let persons = vec![e.candidates[a].person, e.candidates[b].person];
                w.chronicle_about("politics", format!("Nobody won more than half the votes for {title}. {na} and {nb} meet in a second round on {when}."), persons, None);
                // Back in its place: polling day now lies ahead, so the caller steps past it.
                w.gov.elections.insert(ix, e);
                return;
            }
            None => Vec::new(),
        }
    } else if e.method == VoteMethod::Proportional && e.seats > 1 && !e.lists.is_empty() {
        tally::proportional(&e.ballots, &e.lists, e.seats, &lot)
    } else {
        tally::winners(e.method, &e.ballots, n, e.seats as usize, &lot)
    };
    let winners: Vec<PersonId> = chosen.iter().map(|c| e.candidates[*c].person).filter(|p| w.person(*p).present).collect();
    if winners.is_empty() {
        w.chronicle("politics", format!("The election for {title} chose nobody. It is put off."));
        set_retry(w, e.seat, e.ward);
        postpone_term(w, e.seat);
        return;
    }
    let firsts = tally::plurality_scores(&e.ballots, n, &all);
    let cast: f32 = e.ballots.iter().map(|b| b.weight).sum();
    let electorate = w.persons.iter().filter(|p| p.present && holds(w, &e.franchise, p.id) && e.ward.map(|wd| ward_of(w, p.id) == Some(wd)).unwrap_or(true)).count();
    let lines: Vec<String> = chosen.iter().filter(|c| w.person(e.candidates[**c].person).present).map(|c| format!("{} ({} first choices)", w.person(e.candidates[*c].person).full_name(), num(firsts[*c]))).collect();
    w.chronicle_about("politics", format!("The count for {title}: {} elected, of {} votes cast. {} of {} who could vote did.", lines.join(", "), num(cast), e.voted.len(), electorate), winners.clone(), None);
    finish_election(w, &e, &winners, "elected");
}

fn finish_election(w: &mut World, e: &Election, winners: &[PersonId], how: &str) {
    let day = w.day();
    match e.seat {
        SeatRef::Office(o) => {
            if let Some(p) = winners.first() {
                // `seat` cancels pending contests unless told the holder was elected.
                super::seat(w, o, Some(Actor::Person(*p)), "elected");
                if how != "elected" { w.note(*p, "politics", "Nobody stood against me."); }
            }
        }
        SeatRef::Body(b) => {
            if e.full {
                let leaving: Vec<Actor> = match e.ward {
                    Some(wd) => w.gov.ward_seats.iter().filter(|s| s.body == b && s.ward == wd).map(|s| s.member).collect(),
                    None => w.polity.body(b).members.clone(),
                };
                for m in leaving { if !winners.iter().any(|p| Actor::Person(*p) == m) { remove_member(w, b, m, "not returned at the election"); } }
            }
            for p in winners {
                if e.ward.is_some() { w.gov.ward_seats.retain(|s| !(s.body == b && s.member == Actor::Person(*p))); }
                if !add_member(w, b, Actor::Person(*p), how, e.ward) {
                    if let Some(wd) = e.ward { w.gov.ward_seats.push(WardSeat { body: b, ward: wd, member: Actor::Person(*p) }); }
                }
            }
            let body = w.polity.body_mut(b);
            if body.def.term_days > 0 && (e.full || body.term_ends.map(|t| t <= day).unwrap_or(true)) { body.term_ends = Some(day + body.def.term_days as i32); }
        }
    }
    for p in winners { law::emit(w, EventKind::Election, *p); }
}

// ------------------------------------------------------------------- force

/// Would this enforcer march with their commander against the holder of an office?
fn follows(w: &World, e: PersonId, commander: PersonId) -> bool {
    if e == commander { return true; }
    let p = w.person(e);
    let s = decide::regard(w, e, commander) + 0.5 * alignment(w, e, commander) + (0.5 - p.trust) - 0.4 * p.prefs[Pref::Conformity] * p.trust - 0.2 * (1.0 - p.prefs[Pref::Risk]);
    s > 0.0
}

/// Each commander of armed men, with the men.
fn followings(w: &World) -> Vec<(Actor, Vec<PersonId>)> {
    let mut out: Vec<(Actor, Vec<PersonId>)> = Vec::new();
    for u in w.polity.units.iter().filter(|u| !u.disbanded && !u.def.commander.trim().is_empty()) {
        let Some(oid) = w.polity.office_by_name(u.jur, &u.def.commander) else { continue };
        let Some(holder) = w.polity.office(oid).holder else { continue };
        let Some(firm) = w.firms.get(u.firm.ix()) else { continue };
        let men: Vec<PersonId> = firm.workers.iter().copied().filter(|p| w.person(*p).present && w.person(*p).jailed_until.is_none()).collect();
        match out.iter_mut().find(|(a, _)| *a == holder) {
            Some(e) => { for m in men { if !e.1.contains(&m) { e.1.push(m); } } }
            None => out.push((holder, men)),
        }
    }
    out
}

/// Offices held by force change hands when the commander of the strongest
/// armed following finds the office worth taking and enough of their men
/// would follow them against whoever holds it.
fn coups(w: &mut World) {
    let day = w.day();
    let ids: Vec<OfficeId> = w.polity.offices.iter().filter(|o| !o.abolished && matches!(o.def.selection, Selection::Force)).map(|o| o.id).collect();
    if ids.is_empty() { return; }
    let groups = followings(w);
    if groups.is_empty() { return; }
    let force = |w: &World, men: &[PersonId]| -> f32 { men.iter().map(|m| enforce::force_of(w, *m)).sum() };
    for id in ids {
        let o = w.polity.office(id).clone();
        if o.holder.is_some() && day - o.since_day < COUP_REST_DAYS { continue; }
        // The strongest following not already the holder's.
        let mut best: Option<(PersonId, &Vec<PersonId>, f32)> = None;
        for (a, men) in &groups {
            let Actor::Person(c) = a else { continue };
            if Some(*a) == o.holder || !eligible(w, *c, &o.def.eligibility) { continue; }
            let f = force(w, men);
            if f > 0.0 && best.map(|(_, _, b)| f > b).unwrap_or(true) { best = Some((*c, men, f)); }
        }
        let Some((chief, men, all)) = best else { continue };
        // The person the player lives as moves only on the player's word.
        if is_played(w, chief) && w.polity.player.overrides.rebel != Some(true) { continue; }
        let with: Vec<PersonId> = men.iter().copied().filter(|m| follows(w, *m, chief)).collect();
        let mine = force(w, &with);
        if mine < 0.5 * all { continue; }
        let defenders: Vec<PersonId> = match o.holder {
            Some(h) => groups.iter().filter(|(a, _)| *a == h).flat_map(|(_, m)| m.iter().copied()).filter(|m| !men.contains(m) && unrest::loyalty(w, *m, &[], &[]) > 0.0).collect(),
            None => Vec::new(),
        };
        if mine <= force(w, &defenders) * 1.2 { continue; }
        let worth = office_worth(w, chief, SeatRef::Office(id));
        let danger = 0.1 + 0.3 * (1.0 - w.person(chief).prefs[Pref::Risk]);
        if !is_played(w, chief) && worth <= if o.holder.is_some() { danger } else { 0.0 } { continue; }
        let (name, who) = (o.def.name.clone(), w.person(chief).full_name());
        let against = o.holder.map(|h| format!(" from {}", actor_name(w, h))).unwrap_or_default();
        let mut persons = vec![chief];
        if let Some(h) = o.holder { persons.extend(actor_persons(h)); }
        w.chronicle_about("unrest", format!("{} marched on the town hall with {} armed followers and took the office of {name}{against}.", cap(&who), with.len()), persons, None);
        super::seat(w, id, Some(Actor::Person(chief)), "seized by force");
        for p in w.present() { w.person_mut(p).felt.disorder += 1.0; }
    }
}
