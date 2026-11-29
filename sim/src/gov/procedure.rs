//! Bills: who may propose them, the steps they pass through, veto and
//! override, and what becomes of them.
//!
//! Nobody here supports what they judge to be against their interests. An
//! office holder assents, a member votes aye, a citizen votes yes only when
//! their own reading of the bill (`reading`) says it leaves what they care
//! about better off than doing nothing; for a member of an elected body,
//! "what they care about" includes keeping a seat worth keeping.
use super::constitution::{actor_name, actor_persons, cap, honor};
use super::selection::{holds, seat_info, ward_of, worth_base, POLL_CLOSES, POLL_OPENS};
use super::*;
use crate::forecast::{self, Change};
use crate::{law, life, scope};

/// Days an assent may be awaited before the bill lapses.
const ASSENT_DAYS: u32 = 3;
/// Days of notice before a vote of the people.
const REFERENDUM_NOTICE: i32 = 2;
/// The hour at which a sitting ends and the body's votes are counted.
const SITTING_CLOSES: f32 = 18.0;
const KEEP_FINISHED: usize = 60;
/// How much the views of those who elect them weigh with a member who wants to keep the seat, against their own.
const SEAT_PULL: f32 = 0.8;
/// A member whose leaning on a bill is fainter than this, either way, does not vote on it: it is nothing to them.
const INDIFFERENT: f32 = 0.05;

/// The two weekdays on which a body sits (never the rest day).
pub fn sitting_days(body: BodyId) -> [u32; 2] {
    let a = (1 + body.0) % 6;
    [a, (a + 3) % 6]
}
pub fn sits_on(body: BodyId, day: i32) -> bool { sitting_days(body).contains(&(day.rem_euclid(DAYS_PER_WEEK as i32) as u32)) }
/// The first sitting day after `after`.
pub fn next_sitting(body: BodyId, after: i32) -> i32 { (after + 1..after + 8).find(|d| sits_on(body, *d)).unwrap_or(after + 1) }
fn weekday_name(day: i32) -> &'static str { WEEKDAYS[day.rem_euclid(DAYS_PER_WEEK as i32) as usize] }

fn bill_ix(w: &World, id: BillId) -> Option<usize> { w.polity.bills.iter().position(|b| b.id == id) }
fn finished(b: &Bill) -> bool { matches!(b.state, BillState::Passed | BillState::Failed { .. }) }
fn meta(w: &World, id: BillId) -> BillMeta {
    w.gov.bill_meta.iter().find(|m| m.bill == id).cloned().unwrap_or(BillMeta { bill: id, stage: Stage::Steps, opens_day: i32::MIN, last: String::new() })
}
fn meta_mut(w: &mut World, id: BillId) -> &mut BillMeta {
    if let Some(i) = w.gov.bill_meta.iter().position(|m| m.bill == id) { return &mut w.gov.bill_meta[i]; }
    w.gov.bill_meta.push(BillMeta { bill: id, stage: Stage::Steps, opens_day: i32::MIN, last: String::new() });
    w.gov.bill_meta.last_mut().unwrap()
}
fn hist(w: &mut World, id: BillId, line: String) {
    if let Some(ix) = bill_ix(w, id) { w.polity.bills[ix].history.push(line); }
}
fn num(x: f32) -> String { if (x - x.round()).abs() < 0.005 { format!("{x:.0}") } else { format!("{x:.1}") } }

/// The procedure that governs bills of this kind in `jur`: its own, or - for
/// a jurisdiction with no legislature of its own - the nearest one above.
pub(super) fn effective_procedure(w: &World, jur: JurId, constitutional: bool) -> Option<(JurId, ProcedureDef)> {
    for j in w.polity.chain(jur) {
        let jj = w.polity.jur(j);
        let p = if constitutional { &jj.amend } else { &jj.procedure };
        if !p.proposers.is_empty() { return Some((j, p.clone())); }
    }
    None
}

enum Via { Seat, Initiative { franchise: Expr, signatures: f32 } }
fn proposer_via(w: &World, a: Actor, jur: JurId, constitutional: bool) -> Option<Via> {
    let (pjur, proc) = effective_procedure(w, jur, constitutional)?;
    let mut initiative = None;
    for pr in &proc.proposers {
        match pr {
            Proposer::Office { name } => if w.polity.office_by_name(pjur, name).map(|o| w.polity.office(o).holder == Some(a)).unwrap_or(false) { return Some(Via::Seat); },
            Proposer::Body { name } => if w.polity.body_by_name(pjur, name).map(|b| w.polity.body(b).members.contains(&a)).unwrap_or(false) { return Some(Via::Seat); },
            Proposer::Initiative { franchise, signatures } => if let Actor::Person(p) = a {
                if initiative.is_none() && holds(w, franchise, p) { initiative = Some(Via::Initiative { franchise: franchise.clone(), signatures: *signatures }); }
            },
        }
    }
    initiative
}

pub(super) fn can_propose(w: &World, a: Actor, jur: JurId, constitutional: bool) -> bool {
    if jur.ix() >= w.polity.jurisdictions.len() { return false; }
    if let Actor::Person(p) = a { if !w.persons.get(p.ix()).map(|x| x.present).unwrap_or(false) { return false; } }
    w.polity.has_power(a, jur, Power::Decree) || proposer_via(w, a, jur, constitutional).is_some()
}

/// A person's own reading of what a bill would do for what they care about,
/// positive if it serves them. Their formed opinion if they have one (which
/// `life` derives from the forecast as they perceive it); failing that, the
/// first-order effect on themselves and those they have regard for. For a
/// repeal, the reverse of their view of the statute as they have lived it.
pub(super) fn reading(w: &World, p: PersonId, kind: BillKind, s: &Statute) -> f32 {
    let sign = if kind == BillKind::Repeal { -1.0 } else { 1.0 };
    match w.person(p).opinion(s.id) {
        Some(v) => sign * v,
        None => sign * draft::first_order(w, &draft::care_set(w, p), s, &law::direct_impact),
    }
}
fn bill_reading(w: &World, p: PersonId, id: BillId) -> f32 {
    match bill_ix(w, id) { Some(ix) => reading(w, p, w.polity.bills[ix].kind, &w.polity.bills[ix].statute), None => 0.0 }
}
/// What the player has said the person they live as should do about this bill.
fn player_say(w: &World, a: Actor, id: BillId) -> Option<bool> {
    if w.polity.player_actor() != a { return None; }
    w.polity.player.overrides.votes.iter().find(|(b, _)| *b == id).map(|(_, v)| *v)
}

pub(super) fn introduce(w: &mut World, mut s: Statute, sponsor: Actor, kind: BillKind, target: Option<StatuteId>) -> Result<BillId, String> {
    if w.is_fork() { return Err("no bills are introduced inside a forecast".into()); }
    let day = w.day();
    let (jur, target) = match kind {
        BillKind::Enact => {
            let jur = w.polity.jur_by_name(&s.jurisdiction).ok_or_else(|| format!("there is no jurisdiction called \"{}\"", s.jurisdiction))?;
            (jur, None)
        }
        BillKind::Repeal => {
            let t = target.or((s.id.0 != 0).then_some(s.id)).ok_or("a repeal must name the statute to strike")?;
            let st = w.statute(t).ok_or("there is no such statute to repeal")?;
            if !st.is_active() { return Err(format!("\"{}\" is not in force", st.title)); }
            if w.polity.bills.iter().any(|b| !finished(b) && b.kind == BillKind::Repeal && b.target == Some(t)) { return Err(format!("a bill to repeal \"{}\" is already before the town", st.title)); }
            s = st.clone();
            (st.jur, Some(t))
        }
    };
    let constitutional = s.is_constitutional();
    let who = actor_name(w, sponsor);
    if !can_propose(w, sponsor, jur, constitutional) {
        return Err(format!("{who} has no right to propose {} in {}", if constitutional { "changes to the constitution" } else { "laws" }, w.polity.jur(jur).name));
    }
    if kind == BillKind::Enact {
        s.id = law::next_id(w);
        s.jur = jur;
        s.sponsor = Some(sponsor);
        s.proposed_day = day;
        s.status = StatuteStatus::Pending;
        let problems = law::validate(w, &s);
        if !problems.is_empty() { return Err(problems.join("; ")); }
    }
    let sid = s.id;
    let decree = w.polity.has_power(sponsor, jur, Power::Decree);
    let via = if decree { None } else { proposer_via(w, sponsor, jur, constitutional) };
    // What is it expected to do? People form their views of a new bill from this.
    let change = match kind { BillKind::Enact => Change::Enact(s.clone()), BillKind::Repeal => Change::Repeal(sid) };
    let summary = forecast::try_forecast(w, &change).map(|f| {
        let sum = f.summary.clone();
        // A repeal's forecast is not kept under the statute's id: views of a law in force come from living under it.
        if kind == BillKind::Enact { forecast::store(w, sid, f); }
        sum
    });
    if kind == BillKind::Enact { life::form_opinions(w, sid); }
    if let Some(Via::Initiative { franchise, signatures }) = &via {
        let Actor::Person(me) = sponsor else { return Err("an initiative needs a townsperson to carry it".into()) };
        let electors = scope::select_people(w, franchise);
        let need = (signatures.clamp(0.0, 1.0) * electors.len() as f32).ceil() as usize;
        let signed = electors.iter().filter(|p| **p == me || reading(w, **p, kind, &s) > 0.0).count();
        if signed < need {
            if kind == BillKind::Enact { for p in w.persons.iter_mut() { p.opinions.retain(|(id, _)| *id != sid); } }
            return Err(format!("only {signed} would sign; {need} signatures are needed"));
        }
    }
    let id = BillId(w.polity.next_bill.max(1));
    w.polity.next_bill = id.0 + 1;
    let title = s.title.clone();
    let what = if kind == BillKind::Repeal { format!("the repeal of \"{title}\"") } else { format!("\"{title}\"") };
    w.polity.bills.push(Bill {
        id, kind, statute: s, target, sponsor, jur, constitutional, step: 0, state: BillState::Queued, introduced_day: day,
        history: vec![format!("Introduced by {who}.")], forecast: summary,
    });
    if decree {
        finish_pass(w, id, "decree");
        return Ok(id);
    }
    meta_mut(w, id);
    w.chronicle_about("law", format!("{} proposed {what}.", cap(&who)), actor_persons(sponsor), Some(sid));
    advance(w, id);
    Ok(id)
}

/// The bill has become law (or, for a repeal, has struck its target).
fn finish_pass(w: &mut World, id: BillId, how: &str) {
    let Some(ix) = bill_ix(w, id) else { return };
    if finished(&w.polity.bills[ix]) { return; }
    w.gov.bill_meta.retain(|m| m.bill != id);
    let (kind, target, sponsor, statute) = {
        let b = &mut w.polity.bills[ix];
        b.state = BillState::Passed;
        b.history.push(if b.kind == BillKind::Repeal { format!("Struck from the book by {how}.") } else { format!("Became law by {how}.") });
        (b.kind, b.target, b.sponsor, b.statute.clone())
    };
    honor(w, sponsor, 0.5);
    if let Actor::Person(p) = sponsor {
        let line = if kind == BillKind::Repeal { format!("\"{}\" is repealed, as I proposed.", statute.title) } else { format!("My bill \"{}\" is now law.", statute.title) };
        w.note(p, "law", line);
    }
    // `law` chronicles the enactment itself and applies whatever the statute sets up.
    match kind {
        BillKind::Enact => { law::enact(w, statute, how); }
        BillKind::Repeal => { if let Some(t) = target { law::repeal(w, t, how); } }
    }
}

fn fail(w: &mut World, id: BillId, reason: String) {
    let Some(ix) = bill_ix(w, id) else { return };
    // A bill falls once: whatever reaches a dead bill afterwards changes nothing and is not chronicled again.
    if finished(&w.polity.bills[ix]) { return; }
    w.gov.bill_meta.retain(|m| m.bill != id);
    let (kind, sponsor, sid, title) = {
        let b = &mut w.polity.bills[ix];
        b.state = BillState::Failed { reason: reason.clone() };
        b.history.push(format!("Fell: {reason}."));
        if b.kind == BillKind::Enact { b.statute.status = StatuteStatus::Rejected; }
        (b.kind, b.sponsor, b.statute.id, b.statute.title.clone())
    };
    let what = if kind == BillKind::Repeal { format!("The bill to repeal \"{title}\"") } else { format!("The bill \"{title}\"") };
    w.chronicle_about("law", format!("{what} fell: {reason}."), actor_persons(sponsor), Some(sid));
    if let Actor::Person(p) = sponsor { w.note(p, "law", format!("My bill on \"{title}\" fell: {reason}.")); }
    // Nobody need keep a view of a bill that is dead.
    if kind == BillKind::Enact { for p in w.persons.iter_mut() { p.opinions.retain(|(s, _)| *s != sid); } }
}

fn pass(w: &mut World, id: BillId) {
    let last = meta(w, id).last;
    finish_pass(w, id, if last.is_empty() { "due procedure" } else { &last });
}

fn step_passed(w: &mut World, id: BillId, line: String, how: String) {
    if let Some(ix) = bill_ix(w, id) {
        let b = &mut w.polity.bills[ix];
        b.history.push(line);
        b.step += 1;
        b.state = BillState::Queued;
    }
    let m = meta_mut(w, id);
    m.last = how;
    m.opens_day = i32::MIN;
}

/// Move a bill on as far as it will go without waiting on anybody.
pub(super) fn advance(w: &mut World, id: BillId) {
    for _ in 0..32 {
        let Some(ix) = bill_ix(w, id) else { return };
        let (jur, constitutional, step, sponsor) = { let b = &w.polity.bills[ix]; if finished(b) { return; } (b.jur, b.constitutional, b.step, b.sponsor) };
        if meta(w, id).stage != Stage::Steps { return; }
        let Some((pjur, proc)) = effective_procedure(w, jur, constitutional) else { fail(w, id, "there is no longer any way to make such a law here".into()); return };
        if step >= proc.steps.len() { begin_veto(w, id, pjur, &proc); return; }
        let day = w.day();
        match proc.steps[step].clone() {
            Step::Assent { office } => {
                let Some(oid) = w.polity.office_by_name(pjur, &office) else { fail(w, id, format!("there is no {office} to assent to it")); return };
                let oname = w.polity.office(oid).def.name.clone();
                match w.polity.office(oid).holder {
                    Some(h) if h == sponsor => step_passed(w, id, format!("{}, who proposed it, assents as {oname}.", cap(&actor_name(w, h))), format!("assent of the {oname}")),
                    Some(h) if h == w.polity.player_actor() => match player_say(w, h, id) {
                        Some(true) => step_passed(w, id, format!("{}, {oname}, assents.", cap(&actor_name(w, h))), format!("assent of the {oname}")),
                        Some(false) => { fail(w, id, format!("{}, {oname}, refused assent", actor_name(w, h))); return; }
                        None => {
                            let due = w.slot + ASSENT_DAYS * SLOTS_PER_DAY;
                            w.polity.bills[ix].state = BillState::Assent { office: oid, due };
                            hist(w, id, format!("Awaiting the assent of the {oname}."));
                            return;
                        }
                    },
                    Some(Actor::Person(p)) => {
                        // They assent only to what, by their own reading, serves what they care about.
                        if bill_reading(w, p, id) > 0.0 {
                            step_passed(w, id, format!("{}, {oname}, assents.", w.person(p).full_name()), format!("assent of the {oname}"));
                        } else {
                            fail(w, id, format!("{}, {oname}, refused assent", w.person(p).full_name()));
                            return;
                        }
                    }
                    Some(Actor::Player) | None => {
                        let due = w.slot + ASSENT_DAYS * SLOTS_PER_DAY;
                        if !matches!(w.polity.bills[ix].state, BillState::Assent { .. }) {
                            w.polity.bills[ix].state = BillState::Assent { office: oid, due };
                            hist(w, id, format!("The office of {oname} stands empty; the bill waits on it."));
                        }
                        return;
                    }
                }
            }
            Step::Body { name, .. } => {
                let Some(bid) = w.polity.body_by_name(pjur, &name) else { fail(w, id, format!("there is no {name} to vote on it")); return };
                let opens = next_sitting(bid, day);
                meta_mut(w, id).opens_day = opens;
                w.polity.bills[ix].state = BillState::Queued;
                hist(w, id, format!("Sent to the {}, which next sits on {}.", w.polity.body(bid).def.name, weekday_name(opens)));
                return;
            }
            Step::Referendum { .. } => {
                let opens = day + REFERENDUM_NOTICE;
                meta_mut(w, id).opens_day = opens;
                w.polity.bills[ix].state = BillState::Queued;
                let title = w.polity.bills[ix].statute.title.clone();
                let sid = w.polity.bills[ix].statute.id;
                hist(w, id, format!("To be put to a vote of the people on {}.", weekday_name(opens)));
                w.chronicle_about("law", format!("\"{title}\" will be put to a vote of the people on {}.", weekday_name(opens)), Vec::new(), Some(sid));
                return;
            }
        }
    }
}

/// Every step is passed. If someone holds a veto, the bill lies before them.
fn begin_veto(w: &mut World, id: BillId, pjur: JurId, proc: &ProcedureDef) {
    let Some(ix) = bill_ix(w, id) else { return };
    let sponsor = w.polity.bills[ix].sponsor;
    let Some(v) = &proc.veto else { pass(w, id); return };
    let Some(oid) = w.polity.office_by_name(pjur, &v.office) else { pass(w, id); return };
    let oname = w.polity.office(oid).def.name.clone();
    match w.polity.office(oid).holder {
        None | Some(Actor::Player) if w.polity.office(oid).holder != Some(w.polity.player_actor()) => pass(w, id),
        Some(h) if h == sponsor => pass(w, id),
        Some(h) if h == w.polity.player_actor() => match player_say(w, h, id) {
            Some(true) => pass(w, id),
            Some(false) => vetoed(w, id, pjur, v, h),
            None => {
                let due = w.slot + ASSENT_DAYS * SLOTS_PER_DAY;
                w.polity.bills[ix].state = BillState::Assent { office: oid, due };
                meta_mut(w, id).stage = Stage::Veto;
                hist(w, id, format!("It lies before the {oname}, who may forbid it."));
            }
        },
        Some(Actor::Person(p)) => {
            // They forbid what, by their own reading, harms what they care about.
            if bill_reading(w, p, id) < 0.0 { vetoed(w, id, pjur, v, Actor::Person(p)); } else { pass(w, id); }
        }
        _ => pass(w, id),
    }
}

fn vetoed(w: &mut World, id: BillId, pjur: JurId, v: &VetoDef, by: Actor) {
    let who = actor_name(w, by);
    let oname = w.polity.office_by_name(pjur, &v.office).map(|o| w.polity.office(o).def.name.clone()).unwrap_or_else(|| v.office.clone());
    hist(w, id, format!("{}, {oname}, forbade it.", cap(&who)));
    match w.polity.body_by_name(pjur, &v.override_body).filter(|_| !v.override_body.trim().is_empty()) {
        Some(bid) => {
            let opens = next_sitting(bid, w.day());
            let m = meta_mut(w, id);
            m.stage = Stage::Override;
            m.opens_day = opens;
            if let Some(ix) = bill_ix(w, id) { w.polity.bills[ix].state = BillState::Queued; }
            hist(w, id, format!("The {} may overrule the veto when it sits on {}.", w.polity.body(bid).def.name, weekday_name(opens)));
        }
        None => fail(w, id, format!("vetoed by {who}, {oname}")),
    }
}

/// How a member leans on a bill: their own reading, and - if their seat is
/// elective and worth keeping - the views of those who can vote for them.
fn member_lean(w: &World, p: PersonId, body: BodyId, id: BillId) -> f32 {
    let Some(ix) = bill_ix(w, id) else { return 0.0 };
    let (kind, s) = (w.polity.bills[ix].kind, &w.polity.bills[ix].statute);
    let own = reading(w, p, kind, s);
    let Some(info) = seat_info(w, SeatRef::Body(body)) else { return own };
    let Selection::Election { franchise, .. } = &info.selection else { return own };
    if worth_base(w, p, &info) <= 0.0 { return own; }
    let ward = w.gov.ward_seats.iter().find(|x| x.body == body && x.member == Actor::Person(p)).map(|x| x.ward);
    let sign = if kind == BillKind::Repeal { -1.0 } else { 1.0 };
    let (mut sum, mut n) = (0.0, 0);
    for v in w.persons.iter().filter(|v| v.present && v.id != p) {
        if !holds(w, franchise, v.id) || ward.map(|wd| ward_of(w, v.id) != Some(wd)).unwrap_or(false) { continue; }
        sum += sign * v.opinion(s.id).unwrap_or(0.0);
        n += 1;
    }
    own + SEAT_PULL * if n > 0 { sum / n as f32 } else { 0.0 }
}

/// The votes of a body's members on a bill: (ayes, noes, who voted).
fn body_votes(w: &World, body: BodyId, id: BillId) -> (f32, f32, Vec<PersonId>) {
    let (mut yes, mut no, mut voted) = (0.0, 0.0, Vec::new());
    for m in w.polity.body(body).members.clone() {
        let vote = match m {
            Actor::Player => player_say(w, m, id),
            Actor::Person(p) => {
                let per = w.person(p);
                if !per.present || per.jailed_until.is_some() { None }
                else if let Some(v) = player_say(w, m, id) { Some(v) }
                else { let l = member_lean(w, p, body, id); if l > INDIFFERENT { Some(true) } else if l < -INDIFFERENT { Some(false) } else { None } }
            }
        };
        match vote { Some(true) => yes += 1.0, Some(false) => no += 1.0, None => continue }
        if let Actor::Person(p) = m { voted.push(p); }
    }
    (yes, no, voted)
}

/// Has the body anyone seated on it who is still in town?
fn seated(w: &World, body: BodyId) -> bool {
    w.polity.body(body).members.iter().any(|m| match m { Actor::Player => true, Actor::Person(p) => w.persons.get(p.ix()).map(|x| x.present).unwrap_or(false) })
}

/// Which body, if any, votes on the bill at its present stage, and the share of votes it needs.
fn voting_body(w: &World, b: &Bill) -> Option<(BodyId, f32)> {
    let (pjur, proc) = effective_procedure(w, b.jur, b.constitutional)?;
    match meta(w, b.id).stage {
        Stage::Override => { let v = proc.veto.as_ref()?; w.polity.body_by_name(pjur, &v.override_body).map(|bid| (bid, v.override_threshold)) }
        Stage::Steps => match proc.steps.get(b.step)? { Step::Body { name, threshold } => w.polity.body_by_name(pjur, name).map(|bid| (bid, *threshold)), _ => None },
        Stage::Veto => None,
    }
}
fn referendum_step(w: &World, b: &Bill) -> Option<(Expr, Expr, f32, f32)> {
    if meta(w, b.id).stage != Stage::Steps { return None; }
    let (_, proc) = effective_procedure(w, b.jur, b.constitutional)?;
    match proc.steps.get(b.step)? { Step::Referendum { franchise, weight, threshold, turnout } => Some((franchise.clone(), weight.clone(), *threshold, *turnout)), _ => None }
}

pub(super) fn may_vote(w: &World, p: PersonId, bill: BillId) -> bool {
    let Some(ix) = bill_ix(w, bill) else { return false };
    let b = &w.polity.bills[ix];
    if finished(b) || p.ix() >= w.persons.len() { return false; }
    if let Some((bid, _)) = voting_body(w, b) { return w.polity.body(bid).members.contains(&Actor::Person(p)); }
    match referendum_step(w, b) { Some((franchise, ..)) => holds(w, &franchise, p), None => false }
}

fn polls_open(w: &World) -> bool { (POLL_OPENS..POLL_CLOSES).contains(&w.hour()) }
fn open_referendum(w: &World, b: &Bill, p: PersonId) -> bool {
    match &b.state {
        BillState::Voting { voted, .. } => !voted.contains(&p) && referendum_step(w, b).map(|(f, ..)| holds(w, &f, p)).unwrap_or(false),
        _ => false,
    }
}
pub(super) fn has_ballot(w: &World, p: PersonId) -> bool {
    !w.polity.bills.is_empty() && polls_open(w) && w.polity.bills.iter().any(|b| open_referendum(w, b, p))
}

/// A vote of the people, cast in person.
pub(super) fn cast(w: &mut World, p: PersonId) {
    if !polls_open(w) { return; }
    for ix in 0..w.polity.bills.len() {
        if !open_referendum(w, &w.polity.bills[ix], p) { continue; }
        let id = w.polity.bills[ix].id;
        let Some((_, weight, ..)) = referendum_step(w, &w.polity.bills[ix]) else { continue };
        let says = match player_say(w, Actor::Person(p), id) {
            Some(v) => Some(v),
            None => { let r = bill_reading(w, p, id); if r > 0.0 { Some(true) } else if r < 0.0 { Some(false) } else { None } }
        };
        let wt = scope::person_num(w, &weight, p, 1.0).max(0.0);
        let title = w.polity.bills[ix].statute.title.clone();
        let repeal = w.polity.bills[ix].kind == BillKind::Repeal;
        if let BillState::Voting { yes, no, voted, .. } = &mut w.polity.bills[ix].state {
            match says { Some(true) => *yes += wt, Some(false) => *no += wt, None => {} }
            voted.push(p);
        }
        let what = if repeal { format!("the repeal of \"{title}\"") } else { format!("\"{title}\"") };
        w.note(p, "politics", match says { Some(true) => format!("Voted for {what}."), Some(false) => format!("Voted against {what}."), None => format!("Went to the vote on {what} and could not make up my mind.") });
    }
}

/// Morning: sittings open, polling days begin, vacant offices are looked at again.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    let ids: Vec<BillId> = w.polity.bills.iter().filter(|b| !finished(b)).map(|b| b.id).collect();
    for id in ids {
        let Some(ix) = bill_ix(w, id) else { continue };
        let b = w.polity.bills[ix].clone();
        let m = meta(w, id);
        match b.state {
            BillState::Queued => {
                if m.opens_day == i32::MIN { advance(w, id); continue; }
                if m.opens_day > day { continue; }
                if let Some((bid, _)) = voting_body(w, &b) {
                    let name = w.polity.body(bid).def.name.clone();
                    // A body with nobody yet seated on it (newly made, its first election still to come) cannot sit: the bill waits for it.
                    if !seated(w, bid) {
                        let opens = next_sitting(bid, day);
                        meta_mut(w, id).opens_day = opens;
                        let line = format!("The {name} has no members yet; the bill waits until it has.");
                        if w.polity.bills[ix].history.last() != Some(&line) { hist(w, id, line); }
                        continue;
                    }
                    w.polity.bills[ix].state = BillState::Voting { closes: w.slot_at(SITTING_CLOSES), yes: 0.0, no: 0.0, voted: Vec::new() };
                    hist(w, id, format!("The {name} takes it up today."));
                } else if referendum_step(w, &b).is_some() {
                    w.polity.bills[ix].state = BillState::Voting { closes: w.slot_at(POLL_CLOSES), yes: 0.0, no: 0.0, voted: Vec::new() };
                    hist(w, id, "The polls are open at the town hall until evening.".to_string());
                    w.chronicle_about("law", format!("The town votes today on \"{}\".", b.statute.title), Vec::new(), Some(b.statute.id));
                } else {
                    // The procedure changed under it.
                    meta_mut(w, id).opens_day = i32::MIN;
                    advance(w, id);
                }
            }
            // An office that stood empty may have been filled; a townsperson newly in it answers at once.
            BillState::Assent { office, .. } if m.stage == Stage::Steps => {
                if matches!(w.polity.office(office).holder, Some(Actor::Person(p)) if w.polity.player.possessing != Some(p)) { advance(w, id); }
            }
            _ => {}
        }
    }
}

pub(super) fn on_slot(w: &mut World) {
    if w.gov.bill_meta.is_empty() { return; }
    let now = w.slot;
    let due: Vec<BillId> = w.polity.bills.iter().filter(|b| match b.state {
        BillState::Voting { closes, .. } => closes <= now,
        BillState::Assent { due, .. } => due <= now,
        _ => false,
    }).map(|b| b.id).collect();
    for id in due {
        let Some(ix) = bill_ix(w, id) else { continue };
        match w.polity.bills[ix].state {
            BillState::Voting { .. } => close_vote(w, id),
            BillState::Assent { office, .. } => assent_due(w, id, office),
            _ => {}
        }
    }
}

fn close_vote(w: &mut World, id: BillId) {
    let Some(ix) = bill_ix(w, id) else { return };
    let b = w.polity.bills[ix].clone();
    let stage = meta(w, id).stage;
    if let Some((bid, threshold)) = voting_body(w, &b) {
        let name = w.polity.body(bid).def.name.clone();
        if !seated(w, bid) {
            // Emptied while it sat (dissolved for an election, say): the bill goes back to wait for the next sitting.
            w.polity.bills[ix].state = BillState::Queued;
            meta_mut(w, id).opens_day = next_sitting(bid, w.day());
            hist(w, id, format!("The {name} has no members; the bill waits until it has."));
            return;
        }
        let (yes, no, voted) = body_votes(w, bid, id);
        w.polity.bills[ix].state = BillState::Voting { closes: w.slot, yes, no, voted };
        // A body decides nothing unless half of those seated on it vote: two members cannot make a law while the rest look away.
        let quorate = yes + no >= 0.5 * w.polity.body(bid).members.len() as f32;
        let carried = quorate && yes + no > 0.0 && yes / (yes + no) > threshold;
        let tally = format!("{} to {}", num(yes), num(no));
        match (stage, carried) {
            (Stage::Override, true) => {
                hist(w, id, format!("The {name} overruled the veto, {tally}."));
                meta_mut(w, id).last = format!("vote of the {name} over a veto");
                pass(w, id);
            }
            (Stage::Override, false) => fail(w, id, format!("vetoed, and the {name} did not overrule it ({tally})")),
            (_, true) => {
                step_passed(w, id, format!("Passed the {name}, {tally}."), format!("vote of the {name}"));
                advance(w, id);
            }
            (_, false) => fail(w, id, if !quorate && yes > no { format!("too few of the {name} voted on it ({tally})") } else if yes + no > 0.0 { format!("defeated in the {name}, {tally}") } else { format!("no member of the {name} voted on it") }),
        }
    } else if let Some((franchise, weight, threshold, turnout)) = referendum_step(w, &b) {
        let BillState::Voting { yes, no, voted, .. } = b.state.clone() else { return };
        let electors = scope::select_people(w, &franchise);
        let total: f32 = electors.iter().map(|p| scope::person_num(w, &weight, *p, 1.0).max(0.0)).sum();
        let came: f32 = voted.iter().map(|p| scope::person_num(w, &weight, *p, 1.0).max(0.0)).sum();
        let tally = format!("{} to {}", num(yes), num(no));
        if total > 0.0 && came / total < turnout {
            fail(w, id, format!("too few voted for the result to stand ({} of {})", voted.len(), electors.len()));
        } else if yes + no > 0.0 && yes / (yes + no) > threshold {
            step_passed(w, id, format!("Carried by the people, {tally}; {} of {} voted.", voted.len(), electors.len()), "referendum".to_string());
            advance(w, id);
        } else {
            fail(w, id, if yes + no > 0.0 { format!("rejected by the people, {tally}") } else { "nobody voted on it".to_string() });
        }
    } else {
        // The step it was voting under is gone.
        w.polity.bills[ix].state = BillState::Queued;
        meta_mut(w, id).opens_day = i32::MIN;
        advance(w, id);
    }
}

/// Nobody answered in time.
fn assent_due(w: &mut World, id: BillId, office: OfficeId) {
    let m = meta(w, id);
    let oname = w.polity.office(office).def.name.clone();
    let holder = w.polity.office(office).holder.filter(|_| !w.polity.office(office).abolished);
    match (m.stage, holder) {
        (Stage::Veto, Some(Actor::Person(p))) if bill_reading(w, p, id) < 0.0 => answer(w, id, false),
        (Stage::Veto, _) => { hist(w, id, format!("The {oname} let it pass.")); pass(w, id); }
        // Left to themselves, the person the player lives as answers as they see fit.
        (_, Some(Actor::Person(p))) => { let yes = bill_reading(w, p, id) > 0.0; answer(w, id, yes); }
        (_, Some(Actor::Player)) => fail(w, id, format!("it lapsed: the {oname} gave no answer")),
        (_, None) => fail(w, id, format!("it lapsed: the office of {oname} stood empty")),
    }
}

/// The holder of the office a bill is waiting on says yes or no.
fn answer(w: &mut World, id: BillId, approve: bool) {
    let Some(ix) = bill_ix(w, id) else { return };
    let BillState::Assent { office, .. } = w.polity.bills[ix].state else { return };
    let (jur, constitutional) = (w.polity.bills[ix].jur, w.polity.bills[ix].constitutional);
    let oname = w.polity.office(office).def.name.clone();
    let who = w.polity.office(office).holder.map(|h| actor_name(w, h)).unwrap_or_else(|| "nobody".to_string());
    match meta(w, id).stage {
        Stage::Veto => {
            if approve { hist(w, id, format!("{}, {oname}, let it pass.", cap(&who))); pass(w, id); return; }
            match (effective_procedure(w, jur, constitutional), w.polity.office(office).holder) {
                (Some((pjur, ProcedureDef { veto: Some(v), .. })), Some(h)) => vetoed(w, id, pjur, &v, h),
                _ => fail(w, id, format!("vetoed by {who}, {oname}")),
            }
        }
        _ => {
            if approve {
                step_passed(w, id, format!("{}, {oname}, assents.", cap(&who)), format!("assent of the {oname}"));
                advance(w, id);
            } else {
                fail(w, id, format!("{who}, {oname}, refused assent"));
            }
        }
    }
}

pub(super) fn player_assent(w: &mut World, bill: BillId, approve: bool) -> Result<(), String> {
    let Some(ix) = bill_ix(w, bill) else { return Err("there is no such bill".into()) };
    let BillState::Assent { office, .. } = w.polity.bills[ix].state else { return Err("that bill is not waiting on anyone's assent".into()) };
    if w.polity.office(office).abolished || w.polity.office(office).holder != Some(w.polity.player_actor()) { return Err("that decision is not yours to make".into()); }
    answer(w, bill, approve);
    Ok(())
}

/// The procedure of `jur` has been replaced: bills under it begin again.
pub(super) fn restart_bills(w: &mut World, jur: JurId, constitutional: bool) {
    let ids: Vec<BillId> = w.polity.bills.iter().filter(|b| !finished(b) && b.constitutional == constitutional && w.polity.within(b.jur, jur)).map(|b| b.id).collect();
    for id in ids {
        let Some(ix) = bill_ix(w, id) else { continue };
        let b = &mut w.polity.bills[ix];
        b.step = 0;
        b.state = BillState::Queued;
        b.history.push("The way laws are made has changed; the bill begins again.".to_string());
        let m = meta_mut(w, id);
        m.stage = Stage::Steps;
        m.opens_day = i32::MIN;
        m.last.clear();
    }
}

/// Keep the record of finished bills to a reasonable length.
pub(super) fn prune(w: &mut World) {
    let done = w.polity.bills.iter().filter(|b| finished(b)).count();
    if done <= KEEP_FINISHED { return; }
    let mut drop = done - KEEP_FINISHED;
    w.polity.bills.retain(|b| { if drop > 0 && finished(b) { drop -= 1; false } else { true } });
}
