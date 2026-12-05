//! Bills: the steps they pass through (assents, votes of bodies on their sitting days, votes of the people,
//! ratification by districts), the veto and its overrides, removals from office, and early dissolution.
//!
//! Every view comes from `politics::bill_lean`: an office holder assents unless against, a member votes aye or no
//! by their lean (or not at all if it is nothing to them), a voter likewise. A member's vote is an official's
//! discretion like any other, and the sponsor may try to buy it (`enforce::offer_bribe`).
use super::select::{self, holds, lives_in, POLL_CLOSES};
use super::*;
use crate::forecast::{Change, JobId};
use crate::{decide, enforce, life, scope};

/// The hours a body sits on its sitting days; its votes are counted at the close.
pub const SITTING_OPENS: f32 = 9.0;
pub const SITTING_CLOSES: f32 = 17.0;
/// Days an assent or a veto may be awaited before the matter is settled without it.
const ASSENT_DAYS: u32 = 3;
/// Days of notice before a vote of the people.
const REFERENDUM_NOTICE: i32 = 2;
const KEEP_FINISHED: usize = 60;
/// A lean fainter than this, either way, is no vote at all.
const INDIFFERENT: f32 = 0.05;
/// How many days of what a bill is worth to its sponsor they would think it worth paying for a vote.
const LOBBY_DAYS: f32 = 7.0;

/// Where a bill stands beyond its ordinary steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Working through its steps.
    #[default]
    Steps,
    /// Every step passed; an office holder may still forbid it.
    Veto,
    /// Vetoed; the bodies that may override vote in turn (index into `VetoDef::required`).
    Override(u8),
    /// Rejected at a `Step::Chamber` that others may overrule; those bodies vote in turn (index into its `overrides`).
    Overrule(u8),
}

/// One district in a ratification step: its own body (if it ratifies by body), and what it said.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ratifier {
    pub district: JurId,
    pub body: Option<BodyId>,
    pub said: Option<bool>,
    /// Ayes and noes (a body's members, or the district's people).
    pub yes: f32,
    pub no: f32,
}

/// What this module keeps about a bill in progress, beside `polity::Bill`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BillMeta {
    pub bill: BillId,
    pub stage: Stage,
    /// The day the current vote is held (a sitting or polling day); `i32::MIN` if not yet fixed.
    pub opens_day: i32,
    /// How the last decisive step went ("vote of the Council"): becomes `Statute::passed_by`.
    pub last: String,
    /// The forecast commissioned at introduction, read when it falls due.
    pub job: Option<JobId>,
    /// For a removal: the seat, and (for a body) the member.
    pub remove: Option<(SeatRef, Option<Actor>)>,
    /// Who may vote in the vote of the people now open (sorted), and for a ratification by districts' people the
    /// district of each (index into `ratifiers`).
    pub roll: Vec<PersonId>,
    pub roll_area: Vec<u16>,
    /// A ratification by districts under way.
    pub ratifiers: Vec<Ratifier>,
}

fn bill_ix(w: &World, id: BillId) -> Option<usize> { w.polity.bills.iter().position(|b| b.id == id) }
fn finished(b: &Bill) -> bool { matches!(b.state, BillState::Passed | BillState::Failed { .. }) }
fn meta(w: &World, id: BillId) -> BillMeta { w.gov.bills.iter().find(|m| m.bill == id).cloned().unwrap_or(BillMeta { bill: id, opens_day: i32::MIN, ..Default::default() }) }
pub(super) fn meta_mut(w: &mut World, id: BillId) -> &mut BillMeta {
    if let Some(i) = w.gov.bills.iter().position(|m| m.bill == id) { return &mut w.gov.bills[i]; }
    w.gov.bills.push(BillMeta { bill: id, opens_day: i32::MIN, ..Default::default() });
    w.gov.bills.last_mut().expect("just pushed")
}
/// Remember a person's part in the change a bill would make (`note_act`), if it would make one.
fn took_part(w: &mut World, p: PersonId, id: BillId, kind: ActKind, for_it: bool) {
    let Some((sid, repeal)) = w.polity.bills.iter().find(|b| b.id == id).and_then(change_of) else { return };
    note_act(w, p, kind, sid, repeal, for_it, None);
}
fn hist(w: &mut World, id: BillId, line: String) { if let Some(ix) = bill_ix(w, id) { w.polity.bills[ix].history.push(line); } }
fn num(x: f32) -> String { if (x - x.round()).abs() < 0.005 { format!("{x:.0}") } else { format!("{x:.1}") } }
fn what(b: &Bill) -> String {
    match b.kind { BillKind::Repeal => format!("the repeal of \"{}\"", b.statute.title), _ => format!("\"{}\"", b.statute.title) }
}

/// Does a vote carry? A bare majority is more than the share; a larger share (two thirds written 0.667, say) is
/// met by reaching it, as near as the members' numbers allow.
pub fn carries(yes: f32, no: f32, share: f32) -> bool {
    if yes + no <= 0.0 { return false; }
    let s = yes / (yes + no);
    if share <= 0.5 + 1e-6 { s > share } else { s >= share - 0.002 }
}

// ------------------------------------------------------------ sittings

/// The weekdays a body sits on: two working days of the week, never a rest day, set by the body.
pub fn sitting_days(w: &World, body: BodyId) -> Vec<u32> {
    let work: Vec<u32> = (0..DAYS_PER_WEEK).filter(|d| !w.is_rest_weekday(*d)).collect();
    let days = if work.is_empty() { (0..DAYS_PER_WEEK).collect() } else { work };
    let n = days.len();
    let a = body.ix() % n;
    let b = (a + n / 2) % n;
    let mut v = vec![days[a]];
    if b != a { v.push(days[b]); }
    v
}
pub fn sits_on(w: &World, body: BodyId, day: i32) -> bool { sitting_days(w, body).contains(&(day.rem_euclid(DAYS_PER_WEEK as i32) as u32)) }
/// The first sitting day after `after`.
pub fn next_sitting(w: &World, body: BodyId, after: i32) -> i32 { (after + 1..after + 8).find(|d| sits_on(w, body, *d)).unwrap_or(after + 1) }
/// Does the body sit today (and is not sent home for an election)?
pub fn sits_today(w: &World, body: BodyId) -> bool { sits_on(w, body, w.day()) && !w.gov.dissolved.iter().any(|(b, until)| *b == body && w.day() <= *until) }
/// Has the body anyone in town seated on it?
fn seated(w: &World, body: BodyId) -> bool {
    w.polity.bodies.get(body.ix()).is_some_and(|b| b.members().any(|m| match m { Actor::Player => true, Actor::Person(p) => w.persons.get(p.ix()).is_some_and(|x| x.present) }))
}
fn sitting_now(w: &mut World, body: BodyId) {
    let closes = w.slot_at(SITTING_CLOSES);
    if !w.gov.sittings.iter().any(|(b, _)| *b == body) { w.gov.sittings.push((body, closes)); }
    w.gov.next_due = w.gov.next_due.min(closes);
}

// ------------------------------------------------------------ the procedure a bill follows

/// The procedure that governs bills of this kind in `jur`: its own, or - for a jurisdiction with no legislature of
/// its own - the nearest one above.
pub(super) fn effective_procedure(w: &World, jur: JurId, constitutional: bool) -> Option<(JurId, ProcedureDef)> {
    for j in w.polity.chain(jur) {
        let jj = w.polity.jurisdictions.get(j.ix())?;
        let p = if constitutional { &jj.amend } else { &jj.procedure };
        if !p.proposers.is_empty() { return Some((j, p.clone())); }
    }
    None
}
/// The procedure that governs a bill of these clauses in `jur`: going up from `jur`, the first procedure for a
/// matter one of the clauses falls in (`ProcedureDef::matters`), or else the first general procedure, as
/// `effective_procedure`.
pub(super) fn procedure_for(w: &World, jur: JurId, constitutional: bool, clauses: &[Clause]) -> Option<(JurId, ProcedureDef)> {
    for j in w.polity.chain(jur) {
        let jj = w.polity.jurisdictions.get(j.ix())?;
        let special = jj.by_matter.iter().find(|p| p.constitutional == constitutional && !p.proposers.is_empty() && clauses.iter().any(|c| p.matters.iter().any(|m| super::matter_covers(m, c))));
        if let Some(p) = special { return Some((j, p.clone())); }
        let p = if constitutional { &jj.amend } else { &jj.procedure };
        if !p.proposers.is_empty() { return Some((j, p.clone())); }
    }
    None
}
/// The clauses a bill is about: the statute it would enact, or the one it would strike.
pub(super) fn bill_clauses(w: &World, b: &Bill) -> Vec<Clause> {
    match (b.kind, b.target.and_then(|t| w.statute(t))) {
        (BillKind::Repeal, Some(t)) => t.clauses.clone(),
        _ => b.statute.clauses.clone(),
    }
}
/// The procedure a bill follows (see `procedure_for`).
fn bill_procedure(w: &World, b: &Bill) -> Option<(JurId, ProcedureDef)> { procedure_for(w, b.jur, b.constitutional, &bill_clauses(w, b)) }
/// The steps a bill must pass where it stands: the procedure's (and its veto), or a removal's.
fn route(w: &World, b: &Bill, m: &BillMeta) -> Option<(JurId, Vec<Step>, Option<VetoDef>)> {
    if let Some((seat, _)) = m.remove {
        return match seat {
            SeatRef::Office(o) => w.polity.offices.get(o.ix()).filter(|x| !x.abolished).map(|x| (x.jur, x.def.removal.clone(), None)),
            SeatRef::Body(bd) => w.polity.bodies.get(bd.ix()).filter(|x| !x.abolished).map(|x| (x.jur, x.def.removal.clone(), None)),
        };
    }
    bill_procedure(w, b).map(|(j, p)| (j, p.steps, p.veto))
}
fn under_of(w: &World, jur: JurId, under: &str) -> JurId { if under.trim().is_empty() { jur } else { w.polity.jur_by_name(under).unwrap_or(jur) } }

/// Who the player has said the person they live as (or they themselves) should vote on this bill.
fn player_say(w: &World, a: Actor, id: BillId) -> Option<bool> {
    if w.polity.player_actor() != a { return None; }
    w.polity.player.overrides.votes.iter().find(|(b, _)| *b == id).map(|(_, v)| *v)
}
/// How a person comes down on the bill: the player's word for the person they live as, else their lean.
fn says(w: &mut World, p: PersonId, id: BillId) -> Option<bool> {
    if let Some(v) = player_say(w, Actor::Person(p), id) { return Some(v); }
    let l = super::leans(w, p, id);
    if l > INDIFFERENT { Some(true) } else if l < -INDIFFERENT { Some(false) } else { None }
}

// ------------------------------------------------------------ introduction

/// Record a bill that must follow procedure, commission its forecast, have first opinions formed, and start it.
pub(super) fn begin(w: &mut World, id: BillId, remove: Option<(SeatRef, Option<Actor>)>) {
    let Some(ix) = bill_ix(w, id) else { return };
    let b = w.polity.bills[ix].clone();
    let due = (w.day() as u32 + 1) * SLOTS_PER_DAY;
    let change = match (b.kind, remove) {
        (BillKind::Enact, _) => Some(Change::Enact(b.statute.clone())),
        (BillKind::Repeal, _) => b.target.map(Change::Repeal),
        (BillKind::Remove, Some((SeatRef::Office(o), _))) => Some(Change::Seat(o, None)),
        _ => None,
    };
    let job = change.map(|c| crate::forecast::request_or_recall(w, c, due));
    {
        let m = meta_mut(w, id);
        m.job = job;
        m.remove = remove;
    }
    if b.kind == BillKind::Enact { life::form_opinions(w, b.statute.id); }
    let who = actor_name(w, b.sponsor);
    w.chronicle_about("law", format!("{who} proposed {}.", what(&b)), actor_persons(b.sponsor), Some(b.statute.id));
    advance(w, id);
}

/// An initiative: the sponsor must find enough of those it is open to who would sign (who lean for it).
pub(super) fn signatures(w: &mut World, id: BillId, franchise: &str, share: f32) -> Result<(), String> {
    let electors = scope::select_people(w, franchise);
    let need = (share.clamp(0.0, 1.0) * electors.len() as f32).ceil() as usize;
    let sponsor = w.polity.bills.iter().find(|b| b.id == id).map(|b| b.sponsor);
    let mut signed = 0;
    for p in electors {
        if sponsor == Some(Actor::Person(p)) || super::leans(w, p, id) > INDIFFERENT {
            signed += 1;
            if sponsor != Some(Actor::Person(p)) { took_part(w, p, id, ActKind::Signed, true); }
        }
        if signed >= need { return Ok(()); }
    }
    if signed >= need { Ok(()) } else { Err(format!("only {signed} would sign; {need} signatures are needed")) }
}

// ------------------------------------------------------------ moving a bill on

fn finish_pass(w: &mut World, id: BillId, how: &str) {
    let Some(ix) = bill_ix(w, id) else { return };
    if finished(&w.polity.bills[ix]) { return; }
    let m = meta(w, id);
    w.gov.bills.retain(|x| x.bill != id);
    let b = {
        let b = &mut w.polity.bills[ix];
        b.state = BillState::Passed;
        b.history.push(match b.kind { BillKind::Repeal => format!("Struck from the book by {how}."), BillKind::Remove => format!("Carried by {how}."), BillKind::Enact => format!("Became law by {how}.") });
        b.clone()
    };
    match b.kind {
        BillKind::Enact => { crate::law::enact(w, b.statute.clone(), how); }
        BillKind::Repeal => { if let Some(t) = b.target { crate::law::repeal(w, t, how); } }
        BillKind::Remove => {
            if let Some((seat, member)) = m.remove {
                let why = format!("removed by {how}");
                match seat {
                    SeatRef::Office(o) => { super::seat(w, o, None, &why); select::fill_office_now(w, o); }
                    SeatRef::Body(bd) => {
                        if let Some(a) = member {
                            if let Some(s) = select::remove_seat(w, bd, a, &why) { select::refill_seat(w, bd, s, match a { Actor::Person(p) => Some(p), _ => None }); }
                        }
                    }
                }
            }
        }
    }
}

fn fail(w: &mut World, id: BillId, reason: String) {
    let Some(ix) = bill_ix(w, id) else { return };
    if finished(&w.polity.bills[ix]) { return; }
    w.gov.bills.retain(|m| m.bill != id);
    let (b, sid) = {
        let b = &mut w.polity.bills[ix];
        b.state = BillState::Failed { reason: reason.clone() };
        b.history.push(format!("Fell: {reason}."));
        if b.kind == BillKind::Enact { b.statute.status = StatuteStatus::Rejected; }
        (b.clone(), b.statute.id)
    };
    let w_ = what(&b);
    w.chronicle_about("law", format!("The bill for {w_} fell: {reason}."), actor_persons(b.sponsor), Some(sid));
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
    m.roll.clear();
    m.roll_area.clear();
    m.ratifiers.clear();
}

/// Move a bill on as far as it will go without waiting on anybody.
pub(super) fn advance(w: &mut World, id: BillId) {
    // Bounded: a bill has few steps, and each turn of the loop passes one or returns.
    for _ in 0..32 {
        let Some(ix) = bill_ix(w, id) else { return };
        let b = w.polity.bills[ix].clone();
        if finished(&b) { return; }
        let m = meta(w, id);
        if m.stage != Stage::Steps { return; }
        let Some((pjur, steps, veto)) = route(w, &b, &m) else { fail(w, id, "there is no longer any way to decide it here".into()); return };
        if b.step >= steps.len() {
            if m.remove.is_some() { pass(w, id); } else { begin_veto(w, id, pjur, veto); }
            return;
        }
        let day = w.day();
        match steps[b.step].clone() {
            Step::Assent { office } => {
                let Some(oid) = w.polity.office_by_name(pjur, &office) else { fail(w, id, format!("there is no {office} to assent to it")); return };
                let oname = w.polity.office(oid).def.name.clone();
                match w.polity.office(oid).holder {
                    Some(h) if h == b.sponsor => step_passed(w, id, format!("{}, who proposed it, assents as {oname}.", actor_name(w, h)), format!("assent of the {oname}")),
                    Some(h) if h == w.polity.player_actor() || h == Actor::Player => match player_say(w, h, id) {
                        Some(true) => step_passed(w, id, format!("{}, {oname}, assents.", actor_name(w, h)), format!("assent of the {oname}")),
                        Some(false) => { fail(w, id, format!("{}, {oname}, refused assent", actor_name(w, h))); return; }
                        None => {
                            let due = w.slot + ASSENT_DAYS * SLOTS_PER_DAY;
                            w.polity.bills[ix].state = BillState::Assent { office: oid, due };
                            w.gov.next_due = w.gov.next_due.min(due);
                            hist(w, id, format!("Awaiting the assent of the {oname}."));
                            return;
                        }
                    },
                    Some(Actor::Person(p)) => {
                        let no = says(w, p, id) == Some(false);
                        took_part(w, p, id, ActKind::Member, !no);
                        if no { fail(w, id, format!("{}, {oname}, refused assent", w.person(p).full_name())); return; }
                        step_passed(w, id, format!("{}, {oname}, assents.", w.person(p).full_name()), format!("assent of the {oname}"));
                    }
                    _ => {
                        if !matches!(w.polity.bills[ix].state, BillState::Assent { .. }) {
                            let due = w.slot + ASSENT_DAYS * SLOTS_PER_DAY;
                            w.polity.bills[ix].state = BillState::Assent { office: oid, due };
                            w.gov.next_due = w.gov.next_due.min(due);
                            hist(w, id, format!("The office of {oname} stands empty; the bill waits on it."));
                        }
                        return;
                    }
                }
            }
            Step::Body { name, .. } | Step::Chamber { name, .. } => {
                let Some(bid) = w.polity.body_by_name(pjur, &name) else { fail(w, id, format!("there is no {name} to vote on it")); return };
                let opens = next_sitting(w, bid, day);
                meta_mut(w, id).opens_day = opens;
                w.polity.bills[ix].state = BillState::Queued;
                hist(w, id, format!("Sent to the {}, which next sits on day {opens}.", w.polity.body(bid).def.name));
                return;
            }
            Step::Referendum { .. } => {
                let opens = day + REFERENDUM_NOTICE;
                meta_mut(w, id).opens_day = opens;
                w.polity.bills[ix].state = BillState::Queued;
                hist(w, id, format!("To be put to a vote of the people on day {opens}."));
                w.chronicle_about("law", format!("{} will be put to a vote of the people on day {opens}.", what(&b)), Vec::new(), Some(b.statute.id));
                return;
            }
            Step::Districts { under, by, .. } => {
                let ds = w.polity.children(under_of(w, pjur, &under));
                if ds.is_empty() { step_passed(w, id, "There are no districts to ratify it.".into(), "due procedure".into()); continue; }
                let ratifiers: Vec<Ratifier> = ds.iter().map(|d| Ratifier {
                    district: *d,
                    body: match &by { Ratify::Body { name } => w.polity.bodies.iter().find(|x| !x.abolished && x.jur == *d && x.def.name.eq_ignore_ascii_case(name.trim())).map(|x| x.id), Ratify::Referendum => None },
                    said: None, yes: 0.0, no: 0.0,
                }).collect();
                let opens = match by { Ratify::Body { .. } => day + 1, Ratify::Referendum => day + REFERENDUM_NOTICE };
                let m = meta_mut(w, id);
                m.ratifiers = ratifiers;
                m.opens_day = opens;
                w.polity.bills[ix].state = BillState::Queued;
                hist(w, id, format!("Sent to the districts ({}) to ratify.", ds.iter().map(|d| w.polity.jur_name(*d).to_string()).collect::<Vec<_>>().join(", ")));
                return;
            }
        }
    }
}

/// Every step is passed. If someone holds a veto, the bill lies before them.
fn begin_veto(w: &mut World, id: BillId, pjur: JurId, veto: Option<VetoDef>) {
    let Some(ix) = bill_ix(w, id) else { return };
    let sponsor = w.polity.bills[ix].sponsor;
    let Some(v) = veto else { pass(w, id); return };
    let Some(oid) = w.polity.office_by_name(pjur, &v.office) else { pass(w, id); return };
    let oname = w.polity.office(oid).def.name.clone();
    match w.polity.office(oid).holder {
        None => pass(w, id),
        Some(h) if h == sponsor => pass(w, id),
        Some(h) if h == w.polity.player_actor() || h == Actor::Player => match player_say(w, h, id) {
            Some(true) => pass(w, id),
            Some(false) => vetoed(w, id, pjur, &v, h),
            None => {
                let due = w.slot + ASSENT_DAYS * SLOTS_PER_DAY;
                w.polity.bills[ix].state = BillState::Assent { office: oid, due };
                w.gov.next_due = w.gov.next_due.min(due);
                meta_mut(w, id).stage = Stage::Veto;
                hist(w, id, format!("It lies before the {oname}, who may forbid it."));
            }
        },
        Some(Actor::Person(p)) => {
            let no = says(w, p, id) == Some(false);
            took_part(w, p, id, ActKind::Member, !no);
            if no { vetoed(w, id, pjur, &v, Actor::Person(p)); } else { hist(w, id, format!("The {oname} lets it pass.")); pass(w, id); }
        }
        Some(Actor::Player) => pass(w, id),
    }
}

fn vetoed(w: &mut World, id: BillId, pjur: JurId, v: &VetoDef, by: Actor) {
    let who = actor_name(w, by);
    let oname = w.polity.office_by_name(pjur, &v.office).map(|o| w.polity.office(o).def.name.clone()).unwrap_or_else(|| v.office.clone());
    hist(w, id, format!("{who}, {oname}, forbade it."));
    let Some((first, _)) = v.required().into_iter().next() else { fail(w, id, format!("vetoed by {who}, {oname}")); return };
    let Some(bid) = w.polity.body_by_name(pjur, &first) else { fail(w, id, format!("vetoed by {who}, {oname}")); return };
    let opens = next_sitting(w, bid, w.day());
    let m = meta_mut(w, id);
    m.stage = Stage::Override(0);
    m.opens_day = opens;
    if let Some(ix) = bill_ix(w, id) { w.polity.bills[ix].state = BillState::Queued; }
    let bname = w.polity.body(bid).def.name.clone();
    hist(w, id, format!("The {bname} may vote to override the veto when it sits on day {opens}."));
}

/// Which body votes on the bill now, and the share it needs.
fn voting_body(w: &World, b: &Bill, m: &BillMeta) -> Option<(BodyId, f32)> {
    let (pjur, steps, veto) = route(w, b, m)?;
    match m.stage {
        Stage::Override(i) => { let (name, share) = veto?.required().into_iter().nth(i as usize)?; w.polity.body_by_name(pjur, &name).map(|x| (x, share)) }
        Stage::Steps => match steps.get(b.step)? { Step::Body { name, threshold } | Step::Chamber { name, threshold, .. } => w.polity.body_by_name(pjur, name).map(|x| (x, *threshold)), _ => None },
        Stage::Overrule(i) => match steps.get(b.step)? { Step::Chamber { overrides, .. } => { let (name, share) = overrides.get(i as usize)?; w.polity.body_by_name(pjur, name).map(|x| (x, *share)) } _ => None },
        Stage::Veto => None,
    }
}
fn current_step(w: &World, b: &Bill, m: &BillMeta) -> Option<Step> {
    if m.stage != Stage::Steps { return None; }
    route(w, b, m).and_then(|(_, steps, _)| steps.get(b.step).cloned())
}

/// Who may vote in a vote of the people on this bill: the franchise, among those living where it applies (for the
/// recall of a district's member, that district).
fn referendum_roll(w: &World, b: &Bill, m: &BillMeta, franchise: &str) -> Vec<PersonId> {
    let area = match m.remove { Some((SeatRef::Body(bd), Some(a))) => w.polity.body(bd).seat_of(a).and_then(|s| s.district).unwrap_or(b.jur), _ => b.jur };
    // Bounded by the people: once, the morning the polls open.
    w.persons.iter().filter(|p| p.present && p.alive && w.is_adult(p.id)).map(|p| p.id).filter(|p| lives_in(w, *p, area) && holds(w, franchise, *p)).collect()
}

// ------------------------------------------------------------ the day

/// Morning: forecasts come in; sittings open; polling days begin; empty offices a bill waits on are looked at again.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    w.gov.sittings.clear();
    let ids: Vec<BillId> = w.polity.bills.iter().filter(|b| !finished(b)).map(|b| b.id).collect();
    for id in ids {
        // The forecast commissioned yesterday.
        if let Some(job) = meta(w, id).job {
            if crate::forecast::ready(w, job) {
                if let Some(f) = crate::forecast::take(w, job) {
                    let (kind, sid) = w.polity.bills.iter().find(|b| b.id == id).map(|b| (b.kind, b.statute.id)).unwrap_or((BillKind::Remove, StatuteId(0)));
                    super::attach_forecast(w, id, &f);
                    if kind == BillKind::Enact { crate::forecast::store(w, sid, f); life::form_opinions(w, sid); }
                }
                meta_mut(w, id).job = None;
            }
        }
        let Some(ix) = bill_ix(w, id) else { continue };
        let b = w.polity.bills[ix].clone();
        let m = meta(w, id);
        match b.state {
            BillState::Queued => {
                if m.opens_day == i32::MIN { advance(w, id); continue; }
                if m.opens_day > day { continue; }
                open_vote(w, id, &b, &m);
            }
            BillState::Assent { office, .. } if m.stage == Stage::Steps => {
                if matches!(w.polity.offices.get(office.ix()).and_then(|o| o.holder), Some(Actor::Person(p)) if w.polity.player.possessing != Some(p)) { w.polity.bills[ix].state = BillState::Queued; advance(w, id); }
            }
            _ => {}
        }
    }
    // Bodies sit for whatever else they have to do today: consent to a nominee, choose an officer, hear a case.
    let extra: Vec<BodyId> = w.gov.confirmations.iter().filter(|c| c.day == day).map(|c| c.body).chain(w.gov.elections.iter().filter(|e| e.poll_day == day).filter_map(|e| e.by_body)).collect();
    for b in extra { if sits_today(w, b) { sitting_now(w, b); } }
}

/// Open today's vote on a bill, if its body sits today (else it waits for the next sitting).
fn open_vote(w: &mut World, id: BillId, b: &Bill, m: &BillMeta) {
    let day = w.day();
    let Some(ix) = bill_ix(w, id) else { return };
    if let Some((bid, _)) = voting_body(w, b, m) {
        let name = w.polity.body(bid).def.name.clone();
        if !seated(w, bid) || !sits_today(w, bid) {
            let opens = next_sitting(w, bid, day);
            meta_mut(w, id).opens_day = opens;
            if !seated(w, bid) {
                let line = format!("The {name} has no members yet; the bill waits until it has.");
                if w.polity.bills[ix].history.last() != Some(&line) { hist(w, id, line); }
            }
            return;
        }
        let closes = w.slot_at(SITTING_CLOSES);
        w.polity.bills[ix].state = BillState::Voting { closes, yes: 0.0, no: 0.0, voted: Vec::new() };
        sitting_now(w, bid);
        hist(w, id, format!("The {name} takes it up today."));
        return;
    }
    match current_step(w, b, m) {
        Some(Step::Referendum { franchise, .. }) => {
            let roll = referendum_roll(w, b, m, &franchise);
            meta_mut(w, id).roll = roll;
            let closes = w.slot_at(POLL_CLOSES);
            w.polity.bills[ix].state = BillState::Voting { closes, yes: 0.0, no: 0.0, voted: Vec::new() };
            w.gov.polls_today = true;
            w.gov.next_due = w.gov.next_due.min(closes);
            hist(w, id, "The polls are open until evening.".to_string());
            w.chronicle_about("law", format!("The people vote today on {}.", what(b)), Vec::new(), Some(b.statute.id));
        }
        Some(Step::Districts { by: Ratify::Body { .. }, .. }) => {
            let today: Vec<BodyId> = m.ratifiers.iter().filter(|r| r.said.is_none()).filter_map(|r| r.body).filter(|x| seated(w, *x) && sits_today(w, *x)).collect();
            if today.is_empty() {
                let next = m.ratifiers.iter().filter(|r| r.said.is_none()).filter_map(|r| r.body).map(|x| next_sitting(w, x, day)).min().unwrap_or(day + 1);
                // A district with no such body cannot ratify: it is counted as not having done so.
                if m.ratifiers.iter().filter(|r| r.said.is_none()).all(|r| r.body.is_none()) { close_ratification(w, id); return; }
                meta_mut(w, id).opens_day = next;
                return;
            }
            let closes = w.slot_at(SITTING_CLOSES);
            w.polity.bills[ix].state = BillState::Voting { closes, yes: 0.0, no: 0.0, voted: Vec::new() };
            for x in today { sitting_now(w, x); }
        }
        Some(Step::Districts { by: Ratify::Referendum, .. }) => {
            let ds: Vec<JurId> = m.ratifiers.iter().map(|r| r.district).collect();
            let mut roll = Vec::new();
            let mut area = Vec::new();
            for p in w.persons.iter().filter(|p| p.present && p.alive && w.is_adult(p.id)).map(|p| p.id) {
                let h = select::home_jur(w, p);
                if let Some(i) = ds.iter().position(|d| w.polity.within(h, *d)) { roll.push(p); area.push(i as u16); }
            }
            let mm = meta_mut(w, id);
            mm.roll = roll;
            mm.roll_area = area;
            let closes = w.slot_at(POLL_CLOSES);
            w.polity.bills[ix].state = BillState::Voting { closes, yes: 0.0, no: 0.0, voted: Vec::new() };
            w.gov.polls_today = true;
            w.gov.next_due = w.gov.next_due.min(closes);
            w.chronicle_about("law", format!("The districts vote today on {}.", what(b)), Vec::new(), Some(b.statute.id));
        }
        _ => { meta_mut(w, id).opens_day = i32::MIN; advance(w, id); }
    }
}

/// Votes and assents whose time has come.
pub(super) fn close_due(w: &mut World) {
    let now = w.slot;
    let due: Vec<BillId> = w.polity.bills.iter().filter(|b| match b.state { BillState::Voting { closes, .. } => closes <= now, BillState::Assent { due, .. } => due <= now, _ => false }).map(|b| b.id).collect();
    for id in due {
        let Some(ix) = bill_ix(w, id) else { continue };
        match w.polity.bills[ix].state { BillState::Voting { .. } => close_vote(w, id), BillState::Assent { office, .. } => assent_due(w, id, office), _ => {} }
    }
    if w.gov.sittings.iter().all(|(_, c)| *c <= now) { w.gov.sittings.retain(|(_, c)| *c > now); }
}

/// A body's members vote: each by their lean, unless the sponsor buys their vote first. Returns ayes, noes, voters,
/// and how each townsperson who voted voted.
fn body_votes(w: &mut World, body: BodyId, id: BillId, share: f32) -> (f32, f32, Vec<PersonId>, Vec<(PersonId, bool)>) {
    let members: Vec<Actor> = w.polity.body(body).members().collect();
    let mut votes: Vec<(Actor, Option<bool>)> = Vec::new();
    for m in members {
        let v = match m {
            Actor::Player => player_say(w, m, id),
            Actor::Person(p) => { let per = w.person(p); if !per.present || per.jailed_until.is_some() { None } else { says(w, p, id) } }
        };
        votes.push((m, v));
    }
    let tally = |v: &[(Actor, Option<bool>)]| (v.iter().filter(|x| x.1 == Some(true)).count() as f32, v.iter().filter(|x| x.1 == Some(false)).count() as f32);
    // Lobbying: a sponsor who is a townsperson, seeing the vote go against them, may offer members against it
    // something for their vote, one at a time, until it would carry. Each member decides whether to take it.
    if let Some(Actor::Person(sponsor)) = w.polity.bills.iter().find(|b| b.id == id).map(|b| b.sponsor) {
        let (yes, no) = tally(&votes);
        if !carries(yes, no, share) && w.persons.get(sponsor.ix()).is_some_and(|x| x.present) {
            let worth = super::leans(w, sponsor, id).max(0.0) * decide::daily_scale(w, sponsor) * LOBBY_DAYS;
            if worth > 0.0 {
                // Bounded by the body's members.
                for i in 0..votes.len() {
                    let (yes, no) = tally(&votes);
                    if carries(yes, no, share) { break; }
                    let Actor::Person(m) = votes[i].0 else { continue };
                    if votes[i].1 == Some(true) || m == sponsor { continue; }
                    if enforce::offer_bribe(w, sponsor, m, worth, None, "a vote in a body").bought() { votes[i].1 = Some(true); }
                }
            }
        }
    }
    let (yes, no) = tally(&votes);
    for (m, v) in &votes { if let (Actor::Person(p), Some(v)) = (m, v) { took_part(w, *p, id, ActKind::Member, *v); } }
    let voted = votes.iter().filter(|x| x.1.is_some()).filter_map(|x| match x.0 { Actor::Person(p) => Some(p), _ => None }).collect();
    let said = votes.iter().filter_map(|x| match x { (Actor::Person(p), Some(v)) => Some((*p, *v)), _ => None }).collect();
    (yes, no, voted, said)
}

/// A chamber's blocs (`Step::Chamber::blocs`): the first whose members, voting, did not carry it by the share, with
/// their tally.
fn bloc_against(w: &World, blocs: &[Expr], said: &[(PersonId, bool)], share: f32) -> Option<(String, f32, f32)> {
    for e in blocs {
        let (mut y, mut n) = (0.0, 0.0);
        for (p, v) in said { if holds(w, e, *p) { if *v { y += 1.0 } else { n += 1.0 } } }
        if y + n > 0.0 && !carries(y, n, share) { return Some((e.trim().to_string(), y, n)); }
    }
    None
}

fn close_vote(w: &mut World, id: BillId) {
    let Some(ix) = bill_ix(w, id) else { return };
    let b = w.polity.bills[ix].clone();
    let m = meta(w, id);
    if let Some((bid, share)) = voting_body(w, &b, &m) {
        let name = w.polity.body(bid).def.name.clone();
        if !seated(w, bid) {
            w.polity.bills[ix].state = BillState::Queued;
            meta_mut(w, id).opens_day = next_sitting(w, bid, w.day());
            hist(w, id, format!("The {name} has no members; the bill waits until it has."));
            return;
        }
        let (yes, no, voted, said) = body_votes(w, bid, id, share);
        w.polity.bills[ix].state = BillState::Voting { closes: w.slot, yes, no, voted };
        // A body decides nothing unless half of those seated on it vote.
        let quorate = yes + no >= 0.5 * w.polity.body(bid).seats.len() as f32;
        let mut carried = quorate && carries(yes, no, share);
        let tally = format!("{} to {}", num(yes), num(no));
        // A chamber whose blocs must each carry it, and whose rejection others may overrule.
        let (blocs, overrides) = match (m.stage, current_step(w, &b, &m)) { (Stage::Steps, Some(Step::Chamber { blocs, overrides, .. })) => (blocs, overrides), _ => (Vec::new(), Vec::new()) };
        let blocked = if carried { bloc_against(w, &blocs, &said, share) } else { None };
        if blocked.is_some() { carried = false; }
        match (m.stage, carried) {
            (Stage::Override(i), true) => {
                hist(w, id, format!("The {name} voted to override the veto, {tally}."));
                let next = route(w, &b, &m).and_then(|(pjur, _, v)| v.and_then(|v| v.required().into_iter().nth(i as usize + 1)).and_then(|(n, _)| w.polity.body_by_name(pjur, &n)));
                match next {
                    Some(nb) => {
                        let opens = next_sitting(w, nb, w.day());
                        let mm = meta_mut(w, id);
                        mm.stage = Stage::Override(i + 1);
                        mm.opens_day = opens;
                        w.polity.bills[ix].state = BillState::Queued;
                    }
                    None => { meta_mut(w, id).last = "votes overriding a veto".to_string(); pass(w, id); }
                }
            }
            (Stage::Override(_), false) => fail(w, id, format!("vetoed, and the {name} did not override it ({tally})")),
            (Stage::Overrule(i), true) => {
                hist(w, id, format!("The {name} voted to overrule, {tally}."));
                let next = route(w, &b, &m).and_then(|(pjur, steps, _)| match steps.get(b.step) { Some(Step::Chamber { overrides, .. }) => overrides.get(i as usize + 1).and_then(|(n, _)| w.polity.body_by_name(pjur, n)), _ => None });
                match next {
                    Some(nb) => {
                        let opens = next_sitting(w, nb, w.day());
                        let mm = meta_mut(w, id);
                        mm.stage = Stage::Overrule(i + 1);
                        mm.opens_day = opens;
                        w.polity.bills[ix].state = BillState::Queued;
                    }
                    None => {
                        meta_mut(w, id).stage = Stage::Steps;
                        step_passed(w, id, format!("Carried over the chamber's rejection by the {name}, {tally}."), format!("votes of the {name} overruling a rejection"));
                        advance(w, id);
                    }
                }
            }
            (Stage::Overrule(_), false) => fail(w, id, format!("rejected, and the {name} did not overrule it ({tally})")),
            (_, true) => { step_passed(w, id, format!("Passed the {name}, {tally}."), format!("vote of the {name}")); advance(w, id); }
            (_, false) => {
                let why = match &blocked {
                    Some((bloc, y, n)) => format!("defeated in the {name}: carried {tally}, but the members [{bloc}] voted {} to {}", num(*y), num(*n)),
                    None if !quorate && yes + no > 0.0 => format!("too few of the {name} voted on it ({tally})"),
                    None if yes + no > 0.0 => format!("defeated in the {name}, {tally}"),
                    None => format!("no member of the {name} voted on it"),
                };
                let pjur = route(w, &b, &m).map(|r| r.0).unwrap_or(b.jur);
                let first = overrides.first().and_then(|(n, _)| w.polity.body_by_name(pjur, n));
                match first {
                    Some(ob) if yes + no > 0.0 => {
                        let opens = next_sitting(w, ob, w.day());
                        let oname = w.polity.body(ob).def.name.clone();
                        hist(w, id, format!("Rejected: {why}. The {oname} may overrule it when it sits on day {opens}."));
                        let mm = meta_mut(w, id);
                        mm.stage = Stage::Overrule(0);
                        mm.opens_day = opens;
                        w.polity.bills[ix].state = BillState::Queued;
                    }
                    _ => fail(w, id, why),
                }
            }
        }
        return;
    }
    match current_step(w, &b, &m) {
        Some(Step::Referendum { threshold, turnout, weight, .. }) => {
            let BillState::Voting { yes, no, voted, .. } = b.state.clone() else { return };
            let total: f32 = m.roll.iter().map(|p| select::weight_of(w, &weight, *p)).sum();
            let came: f32 = voted.iter().map(|p| select::weight_of(w, &weight, *p)).sum();
            let tally = format!("{} to {}", num(yes), num(no));
            if total > 0.0 && came / total < turnout {
                fail(w, id, format!("too few voted for the result to stand ({} of {})", voted.len(), m.roll.len()));
            } else if carries(yes, no, threshold) {
                step_passed(w, id, format!("Carried by the people, {tally}; {} of {} voted.", voted.len(), m.roll.len()), "referendum".to_string());
                advance(w, id);
            } else {
                fail(w, id, if yes + no > 0.0 { format!("rejected by the people, {tally}") } else { "nobody voted on it".to_string() });
            }
        }
        Some(Step::Districts { by: Ratify::Body { .. }, .. }) => {
            for r in m.ratifiers.iter().filter(|r| r.said.is_none()) {
                let Some(x) = r.body else { continue };
                if !seated(w, x) || !sits_today(w, x) { continue; }
                let (yes, no, _, _) = body_votes(w, x, id, 0.5);
                let quorate = yes + no >= 0.5 * w.polity.body(x).seats.len() as f32;
                let said = quorate && carries(yes, no, 0.5);
                if let Some(rr) = meta_mut(w, id).ratifiers.iter_mut().find(|q| q.district == r.district) { rr.said = Some(said); rr.yes = yes; rr.no = no; }
                let (bn, dn) = (w.polity.body(x).def.name.clone(), w.polity.jur_name(r.district).to_string());
                hist(w, id, format!("The {bn} of {dn} {} it, {} to {}.", if said { "ratified" } else { "did not ratify" }, num(yes), num(no)));
            }
            w.polity.bills[ix].state = BillState::Queued;
            let mm = meta(w, id);
            if mm.ratifiers.iter().any(|r| r.said.is_none() && r.body.is_some()) { meta_mut(w, id).opens_day = w.day() + 1; } else { close_ratification(w, id); }
        }
        Some(Step::Districts { by: Ratify::Referendum, .. }) => {
            for r in meta_mut(w, id).ratifiers.iter_mut() { r.said = Some(r.yes > r.no); }
            close_ratification(w, id);
        }
        _ => { w.polity.bills[ix].state = BillState::Queued; meta_mut(w, id).opens_day = i32::MIN; advance(w, id); }
    }
}

/// Every district has had its say (or cannot): the step passes if enough of them said yes.
fn close_ratification(w: &mut World, id: BillId) {
    let Some(ix) = bill_ix(w, id) else { return };
    let b = w.polity.bills[ix].clone();
    let m = meta(w, id);
    let Some(Step::Districts { share, .. }) = current_step(w, &b, &m) else { return };
    let n = m.ratifiers.len().max(1) as f32;
    let ayes = m.ratifiers.iter().filter(|r| r.said == Some(true)).count();
    let line = format!("{} of {} districts ratified it", ayes, m.ratifiers.len());
    w.polity.bills[ix].state = BillState::Queued;
    if ayes as f32 / n >= share - 1e-4 { step_passed(w, id, format!("{line}."), "ratification by the districts".to_string()); advance(w, id); } else { fail(w, id, format!("only {line}")); }
}

/// Nobody answered in time: a veto not used lets the bill pass; an assent not given lets it lapse, unless the
/// holder is a townsperson, who answers as they see fit.
fn assent_due(w: &mut World, id: BillId, office: OfficeId) {
    let m = meta(w, id);
    let o = w.polity.office(office).clone();
    let holder = o.holder.filter(|_| !o.abolished);
    let oname = o.def.name.clone();
    match (m.stage, holder) {
        (Stage::Veto, Some(Actor::Person(p))) if says(w, p, id) == Some(false) => answer(w, id, false),
        (Stage::Veto, _) => { hist(w, id, format!("The {oname} let it pass.")); pass(w, id); }
        (_, Some(Actor::Person(p))) => { let yes = says(w, p, id) != Some(false); answer(w, id, yes); }
        (_, Some(Actor::Player)) => fail(w, id, format!("it lapsed: the {oname} gave no answer")),
        (_, None) => fail(w, id, format!("it lapsed: the office of {oname} stood empty")),
    }
}

/// The holder of the office a bill is waiting on says yes or no.
fn answer(w: &mut World, id: BillId, approve: bool) {
    let Some(ix) = bill_ix(w, id) else { return };
    let BillState::Assent { office, .. } = w.polity.bills[ix].state else { return };
    let b = w.polity.bills[ix].clone();
    let oname = w.polity.office(office).def.name.clone();
    let holder = w.polity.office(office).holder;
    let who = holder.map(|h| actor_name(w, h)).unwrap_or_else(|| "nobody".to_string());
    if let Some(Actor::Person(p)) = holder { took_part(w, p, id, ActKind::Member, approve); }
    match meta(w, id).stage {
        Stage::Veto => {
            if approve { hist(w, id, format!("{who}, {oname}, let it pass.")); pass(w, id); return; }
            match (bill_procedure(w, &b), holder) {
                (Some((pjur, ProcedureDef { veto: Some(v), .. })), Some(h)) => vetoed(w, id, pjur, &v, h),
                _ => fail(w, id, format!("vetoed by {who}, {oname}")),
            }
        }
        _ => {
            if approve { w.polity.bills[ix].state = BillState::Queued; step_passed(w, id, format!("{who}, {oname}, assents."), format!("assent of the {oname}")); advance(w, id); } else { fail(w, id, format!("{who}, {oname}, refused assent")); }
        }
    }
}

pub(super) fn player_assent(w: &mut World, bill: BillId, approve: bool) -> Result<(), String> {
    let Some(ix) = bill_ix(w, bill) else { return Err("there is no such bill".into()) };
    let BillState::Assent { office, .. } = w.polity.bills[ix].state else { return Err("that bill is not waiting on anyone's assent".into()) };
    let o = w.polity.office(office);
    if o.abolished || (o.holder != Some(w.polity.player_actor()) && o.holder != Some(Actor::Player)) { return Err("that decision is not yours to make".into()); }
    answer(w, bill, approve);
    Ok(())
}

// ------------------------------------------------------------ the people's votes

fn open_referendum(w: &World, b: &Bill, p: PersonId) -> bool {
    match &b.state {
        BillState::Voting { voted, closes, .. } => *closes > w.slot && !voted.contains(&p) && w.gov.bills.iter().find(|m| m.bill == b.id).is_some_and(|m| m.roll.binary_search(&p).is_ok()),
        _ => false,
    }
}
pub(super) fn has_ballot(w: &World, p: PersonId) -> bool {
    w.gov.polls_today && (select::POLL_OPENS..POLL_CLOSES).contains(&w.hour()) && w.polity.bills.iter().any(|b| open_referendum(w, b, p))
}
/// Votes of the people, cast in person.
pub(super) fn cast(w: &mut World, p: PersonId) {
    if !has_ballot(w, p) { return; }
    for ix in 0..w.polity.bills.len() {
        if !open_referendum(w, &w.polity.bills[ix], p) { continue; }
        let id = w.polity.bills[ix].id;
        let b = w.polity.bills[ix].clone();
        let m = meta(w, id);
        let weight = match current_step(w, &b, &m) { Some(Step::Referendum { weight, .. }) => select::weight_of(w, &weight, p), _ => 1.0 };
        let said = says(w, p, id);
        let area = m.roll.binary_search(&p).ok().and_then(|i| m.roll_area.get(i).copied());
        if let BillState::Voting { yes, no, voted, .. } = &mut w.polity.bills[ix].state {
            match said { Some(true) => *yes += weight, Some(false) => *no += weight, None => {} }
            voted.push(p);
        }
        if let Some(a) = area {
            if let Some(r) = meta_mut(w, id).ratifiers.get_mut(a as usize) { match said { Some(true) => r.yes += weight, Some(false) => r.no += weight, None => {} } }
        }
        if let Some(v) = said { took_part(w, p, id, ActKind::Ballot, v); }
        let t = what(&b);
        w.note(p, "politics", match said { Some(true) => format!("Voted for {t}."), Some(false) => format!("Voted against {t}."), None => format!("Went to the vote on {t} and could not make up my mind.") });
    }
}

/// May this person vote in the step the bill is at?
pub(super) fn may_vote(w: &World, p: PersonId, bill: BillId) -> bool {
    let Some(ix) = bill_ix(w, bill) else { return false };
    let b = &w.polity.bills[ix];
    if finished(b) || p.ix() >= w.persons.len() { return false; }
    let m = meta(w, bill);
    if let Some((bid, _)) = voting_body(w, b, &m) { return w.polity.body(bid).has_member(Actor::Person(p)); }
    match current_step(w, b, &m) {
        Some(Step::Referendum { .. }) | Some(Step::Districts { by: Ratify::Referendum, .. }) => m.roll.binary_search(&p).is_ok(),
        Some(Step::Districts { by: Ratify::Body { .. }, .. }) => m.ratifiers.iter().filter(|r| r.said.is_none()).filter_map(|r| r.body).any(|x| w.polity.body(x).has_member(Actor::Person(p))),
        _ => false,
    }
}

// ------------------------------------------------------------ removals and dissolution

fn allowed(w: &World, by: &[Proposer], a: Actor, jur: JurId) -> bool {
    by.iter().any(|pr| match pr {
        Proposer::Office { name } => w.polity.office_by_name(jur, name).is_some_and(|o| w.polity.office(o).holder == Some(a)),
        Proposer::Body { name } => w.polity.body_by_name(jur, name).is_some_and(|b| w.polity.body(b).has_member(a)),
        Proposer::Initiative { franchise, .. } => match a { Actor::Person(p) => holds(w, franchise, p), Actor::Player => false },
    })
}

pub(super) fn move_removal(w: &mut World, mover: Actor, target: SeatRef, member: Option<Actor>) -> Result<BillId, String> {
    if w.is_fork() { return Err("no removals are moved inside a forecast".into()); }
    let (jur, name, steps, by, holder) = match target {
        SeatRef::Office(o) => {
            let x = w.polity.offices.get(o.ix()).filter(|x| !x.abolished).ok_or("there is no such office")?;
            (x.jur, x.def.name.clone(), x.def.removal.clone(), x.def.removal_by.clone(), x.holder.ok_or_else(|| format!("nobody holds the office of {}", x.def.name))?)
        }
        SeatRef::Body(b) => {
            let x = w.polity.bodies.get(b.ix()).filter(|x| !x.abolished).ok_or("there is no such body")?;
            let m = member.ok_or("name the member to be removed")?;
            if !x.has_member(m) { return Err(format!("{} does not sit on the {}", actor_name(w, m), x.def.name)); }
            (x.jur, x.def.name.clone(), x.def.removal.clone(), x.def.removal_by.clone(), m)
        }
    };
    if steps.is_empty() { return Err(format!("no holder of {name} may be removed before their time")); }
    if !allowed(w, &by, mover, jur) { return Err(format!("{} has no right to move the removal of one who holds {name}", actor_name(w, mover))); }
    if w.gov.bills.iter().any(|m| m.remove == Some((target, Some(holder))) || (m.remove.is_some_and(|(s, _)| s == target) && matches!(target, SeatRef::Office(_)))) { return Err("a motion to remove them is already before the town".into()); }
    let who = actor_name(w, holder);
    let mut s = Statute::draft(&format!("The removal of {who} from {}", match target { SeatRef::Office(_) => format!("the office of {name}"), SeatRef::Body(_) => format!("the {name}") }), Vec::new());
    s.jurisdiction = w.polity.jur_name(jur).to_string();
    s.jur = jur;
    s.sponsor = Some(mover);
    s.proposed_day = w.day();
    // (Also written where readers of the statute alone can find it: `removal_of` is the way to ask.)
    if let Actor::Person(p) = holder { s.notes = format!("remove:{}", p.0); }
    let id = BillId(w.polity.next_bill.max(1));
    w.polity.next_bill = id.0 + 1;
    w.polity.bills.push(Bill { id, kind: BillKind::Remove, statute: s, target: None, sponsor: mover, jur, constitutional: false, step: 0, state: BillState::Queued, introduced_day: w.day(), history: vec!["Moved.".to_string()], forecast: None });
    w.gov.removals.push((id, target, Some(holder)));
    let initiative = by.iter().find_map(|p| match p { Proposer::Initiative { franchise, signatures } if !matches!(p, Proposer::Office { .. } | Proposer::Body { .. }) => Some((franchise.clone(), *signatures)), _ => None });
    let by_seat = by.iter().any(|p| !matches!(p, Proposer::Initiative { .. })) && allowed(w, &by.iter().filter(|p| !matches!(p, Proposer::Initiative { .. })).cloned().collect::<Vec<_>>(), mover, jur);
    if let (Some((f, share)), false) = (initiative, by_seat) {
        meta_mut(w, id).remove = Some((target, Some(holder)));
        if let Err(e) = signatures(w, id, &f, share) { w.polity.bills.retain(|b| b.id != id); w.gov.bills.retain(|m| m.bill != id); w.gov.removals.retain(|(b, _, _)| *b != id); return Err(e); }
    }
    begin(w, id, Some((target, Some(holder))));
    Ok(id)
}

pub(super) fn dissolve(w: &mut World, by: Actor, body: BodyId) -> Result<(), String> {
    if w.is_fork() { return Err("nothing is dissolved inside a forecast".into()); }
    let b = w.polity.bodies.get(body.ix()).filter(|b| !b.abolished).ok_or("there is no such body")?.clone();
    let may = w.polity.offices.iter().any(|o| !o.abolished && o.holder == Some(by) && o.def.may_dissolve.iter().any(|n| w.polity.body_by_name(o.jur, n) == Some(body)));
    if !may { return Err(format!("{} may not dissolve the {}", actor_name(w, by), b.def.name)); }
    let poll = send_to_people(w, body);
    let who = actor_name(w, by);
    w.chronicle_about("politics", format!("{who} dissolved the {}; it goes to the people on day {poll}.", b.def.name), actor_persons(by), None);
    select::review_body(w, body);
    Ok(())
}

/// A body is sent to an early election (dissolved): every seat's term ends on the polling day, returned.
pub(super) fn send_to_people(w: &mut World, body: BodyId) -> i32 {
    let poll = w.day() + select::NOMINATION_DAYS;
    w.gov.elections.retain(|e| e.seat != SeatRef::Body(body));
    for s in w.polity.body_mut(body).seats.iter_mut() { s.term_ends = Some(poll); }
    w.polity.body_mut(body).term_ends = Some(poll);
    w.gov.dissolved.retain(|(x, _)| *x != body);
    w.gov.dissolved.push((body, poll));
    poll
}

// ------------------------------------------------------------ housekeeping

/// The procedure of `jur` has been replaced: bills under it begin again.
pub(super) fn restart_bills(w: &mut World, jur: JurId, constitutional: bool) {
    let ids: Vec<BillId> = w.polity.bills.iter().filter(|b| !finished(b) && b.kind != BillKind::Remove && b.constitutional == constitutional && w.polity.within(b.jur, jur)).map(|b| b.id).collect();
    for id in ids {
        let Some(ix) = bill_ix(w, id) else { continue };
        // A bill must not begin again under the procedure it is itself setting up, mid-way through passing.
        let b = &mut w.polity.bills[ix];
        b.step = 0;
        b.state = BillState::Queued;
        b.history.push("The way laws are made has changed; the bill begins again.".to_string());
        let m = meta_mut(w, id);
        m.stage = Stage::Steps;
        m.opens_day = i32::MIN;
        m.last.clear();
        m.roll.clear();
        m.ratifiers.clear();
    }
}

/// A seat is gone (abolished): motions to remove its holder fall.
pub(super) fn drop_removals(w: &mut World, seat: SeatRef) {
    let ids: Vec<BillId> = w.gov.bills.iter().filter(|m| m.remove.is_some_and(|(s, _)| s == seat)).map(|m| m.bill).collect();
    for id in ids { fail(w, id, "the seat no longer exists".into()); }
}

/// Keep the record of finished bills to a reasonable length.
pub(super) fn prune(w: &mut World) {
    let done = w.polity.bills.iter().filter(|b| finished(b)).count();
    if done <= KEEP_FINISHED { return; }
    let mut drop = done - KEEP_FINISHED;
    w.polity.bills.retain(|b| { if drop > 0 && finished(b) { drop -= 1; false } else { true } });
    let kept: Vec<BillId> = w.polity.bills.iter().map(|b| b.id).collect();
    w.gov.removals.retain(|(b, _, _)| kept.contains(b));
}

/// Where and until when a person's seat calls them today: a sitting of a body they sit on.
pub(super) fn summons(w: &World, p: PersonId) -> Option<(PlaceId, u32)> {
    if w.gov.sittings.is_empty() || w.hour() < SITTING_OPENS - 1.0 { return super::review::summons(w, p); }
    let now = w.slot;
    // Bounded by the bodies sitting today.
    for (b, closes) in &w.gov.sittings {
        if *closes <= now { continue; }
        let Some(body) = w.polity.bodies.get(b.ix()) else { continue };
        if body.has_member(Actor::Person(p)) { return Some((poll_place(w, body.jur), *closes)); }
    }
    super::review::summons(w, p)
}
