//! Coalition formation and investiture (`Selection::Investiture`).
//!
//! When an office filled by investiture falls to be filled - its body returned anew, or the seat empty - the
//! parties seated in the body form a government. Each party, and each member sitting alone, is a bloc. The
//! formateur is the leader of the largest bloc that has not yet tried. They invite the blocs nearest in mind to
//! their own (their members' `alignment`), nearest first, until the coalition would hold a majority of the seats. A
//! bloc asked to join weighs its share of the posts - shared by seats - against how near the coalition's mind lies
//! to its members' (`decide::coalition_worth`, by its seated members): it goes in if on the whole they would. The
//! body then votes on the formateur: the coalition's members for, the rest as each thinks of them
//! (`decide::investiture_vote`), counted by the charter's majority. Each attempt takes a day. When every attempt
//! allowed has failed, the charter's fallback: a caretaker (and another round a week later), a fresh election, or
//! the formateur who came nearest.
//!
//! A coalition formed shares out the posts its charter names (by seats, highest average, the formateur's bloc
//! first), fills each from the bloc it falls to, and records its programme: the statutes in force its members, by
//! seats, would most keep or undo. While it lasts, a post that falls vacant is filled from the same bloc.
use super::select::{may_hold, sits};
use super::*;
use crate::decide;

/// Members a bloc is judged by (how near two blocs lie in mind).
const SAMPLE: usize = 4;
/// Days a caretaker governs before formation begins again.
const CARETAKER_DAYS: i32 = 7;
/// Statutes a programme names.
const PROGRAMME: usize = 6;

/// A party in a body, or a member sitting alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Bloc { Party(PartyId), Alone(PersonId) }

/// A government formed by investiture.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Coalition {
    pub office: OfficeId,
    pub body: BodyId,
    /// The one invested (or the caretaker).
    pub head: PersonId,
    /// Its blocs, the formateur's first.
    pub blocs: Vec<Bloc>,
    /// The seats it holds, of the body's.
    pub seats: u32,
    pub of: u32,
    /// The posts shared out: each office, and the bloc it fell to.
    pub posts: Vec<(OfficeId, Bloc)>,
    /// What its members, by seats, would most keep (+) or undo (-) of the statutes in force.
    pub programme: Vec<(StatuteId, f32)>,
    pub formed_day: i32,
    /// Governing until one can be formed, not invested.
    pub caretaker: bool,
}

/// A coalition being formed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Formation {
    pub office: OfficeId,
    pub body: BodyId,
    /// Attempts made so far (votes held).
    pub attempt: u8,
    /// Blocs whose leaders have had their turn as formateur.
    pub tried: Vec<Bloc>,
    /// The attempt that came nearest: formateur, ayes, and the coalition they put together.
    pub best: Option<(PersonId, f32, Vec<Bloc>)>,
    /// The day of the next attempt.
    pub next_day: i32,
}

struct Rule { body: BodyId, majority: Majority, attempts: u8, fallback: Fallback, posts: Vec<String> }

fn rule(w: &World, o: OfficeId) -> Option<Rule> {
    let off = w.polity.offices.get(o.ix()).filter(|x| !x.abolished)?;
    let Selection::Investiture { body, majority, attempts, fallback, posts } = &off.def.selection else { return None };
    let b = w.polity.body_by_name(off.jur, body)?;
    Some(Rule { body: b, majority: *majority, attempts: (*attempts).max(1), fallback: *fallback, posts: posts.clone() })
}

/// The name of a bloc, for the chronicle.
pub fn bloc_name(w: &World, b: Bloc) -> String {
    match b {
        Bloc::Party(p) => w.polity.party(p).map(|x| format!("the {}", x.name)).unwrap_or_else(|| "a party".into()),
        Bloc::Alone(p) => format!("{} (alone)", w.person(p).full_name()),
    }
}

/// The blocs seated in a body, largest first (ties to the lower id), each with its members.
fn blocs(w: &World, body: BodyId) -> Vec<(Bloc, Vec<PersonId>)> {
    let mut out: Vec<(Bloc, Vec<PersonId>)> = Vec::new();
    for s in &w.polity.body(body).seats {
        let Actor::Person(p) = s.member else { continue };
        let party = s.party.filter(|x| w.polity.party(*x).is_some_and(|y| !y.dissolved));
        let b = match party { Some(x) => Bloc::Party(x), None => Bloc::Alone(p) };
        match out.iter_mut().find(|(x, _)| *x == b) { Some(e) => e.1.push(p), None => out.push((b, vec![p])) }
    }
    let key = |b: &Bloc| match b { Bloc::Party(p) => (0, p.0), Bloc::Alone(p) => (1, p.0) };
    out.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(key(&a.0).cmp(&key(&b.0))));
    out
}

/// Who speaks for a bloc in the body: a party's leader if they sit, else its seated member highest on its list.
fn face(w: &World, b: Bloc, members: &[PersonId]) -> Option<PersonId> {
    match b {
        Bloc::Alone(p) => Some(p),
        Bloc::Party(x) => {
            let party = w.polity.party(x)?;
            if let Some(l) = party.leader.filter(|l| members.contains(l)) { return Some(l); }
            party.order.iter().copied().find(|m| members.contains(m)).or(members.first().copied())
        }
    }
}

/// How near two groups lie in mind: the mean `alignment` of a few of each (-1..=1).
fn nearness(w: &World, a: &[PersonId], b: &[PersonId]) -> f32 {
    let (mut s, mut n) = (0.0, 0);
    for x in a.iter().take(SAMPLE) { for y in b.iter().take(SAMPLE) { s += super::alignment(w, *x, *y); n += 1; } }
    if n == 0 { 0.0 } else { s / n as f32 }
}

/// Begin forming a government for an office filled by investiture, unless one is being formed, or its body has not
/// been returned (no seats yet, or an election for it pending).
pub(super) fn begin(w: &mut World, o: OfficeId) {
    let Some(r) = rule(w, o) else { return };
    if w.gov.formations.iter().any(|f| f.office == o) { return; }
    let body = r.body;
    if w.polity.body(body).seats.is_empty() || w.gov.elections.iter().any(|e| e.seat == SeatRef::Body(body)) || w.gov.dissolved.iter().any(|(b, _)| *b == body) { return; }
    let day = w.day();
    w.gov.formations.push(Formation { office: o, body, attempt: 0, tried: Vec::new(), best: None, next_day: day });
    let (oname, bname) = (w.polity.office(o).def.name.clone(), w.polity.body(body).def.name.clone());
    w.chronicle_about("politics", format!("The parties of the {bname} begin to form a government: the office of {oname} waits on it."), Vec::new(), None);
}

/// Each morning: formations due make their next attempt; coalitions whose head no longer holds the office are over.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    w.gov.coalitions.retain(|c| w.polity.offices.get(c.office.ix()).is_some_and(|o| !o.abolished && o.holder == Some(Actor::Person(c.head))));
    let stale: Vec<OfficeId> = w.gov.formations.iter().filter(|f| !rule(w, f.office).is_some_and(|r| r.body == f.body)).map(|f| f.office).collect();
    w.gov.formations.retain(|f| !stale.contains(&f.office));
    let due: Vec<OfficeId> = w.gov.formations.iter().filter(|f| f.next_day <= day).map(|f| f.office).collect();
    for o in due { attempt(w, o); }
}

/// One attempt at forming a government.
fn attempt(w: &mut World, o: OfficeId) {
    let Some(r) = rule(w, o) else { return };
    let Some(fi) = w.gov.formations.iter().position(|f| f.office == o) else { return };
    let f = w.gov.formations[fi].clone();
    // The body must sit whole: an election for it puts formation off until it is returned.
    if w.gov.elections.iter().any(|e| e.seat == SeatRef::Body(r.body)) || w.gov.dissolved.iter().any(|(b, _)| *b == r.body) {
        w.gov.formations.remove(fi);
        return;
    }
    let all = blocs(w, r.body);
    let total = w.polity.body(r.body).seats.len() as u32;
    if total == 0 { w.gov.formations.remove(fi); return; }
    let seat = SeatRef::Office(o);
    // The formateur: the leader of the largest bloc not yet tried who may hold the office.
    let mut tried = f.tried.clone();
    let mut pick: Option<(Bloc, Vec<PersonId>, PersonId)> = None;
    for (b, ms) in &all {
        if tried.contains(b) { continue; }
        match face(w, *b, ms).filter(|p| w.persons[p.ix()].present && (may_hold(w, seat, *p) || sits(w, seat, Actor::Person(*p)))) {
            Some(p) => { pick = Some((*b, ms.clone(), p)); break; }
            None => tried.push(*b),
        }
    }
    let Some((fb, fms, formateur)) = pick.filter(|_| f.attempt < r.attempts) else { return fallback(w, o, &r, &f) };
    tried.push(fb);
    // The coalition: the nearest blocs in mind, nearest first, until it would hold a majority of the seats.
    let mut co: Vec<(Bloc, Vec<PersonId>)> = vec![(fb, fms.clone())];
    let mut held = fms.len() as u32;
    let mut others: Vec<(Bloc, Vec<PersonId>, f32)> = all.iter().filter(|(b, _)| *b != fb).map(|(b, ms)| (*b, ms.clone(), nearness(w, &fms, ms))).collect();
    others.sort_by(|a, b| b.2.total_cmp(&a.2).then(b.1.len().cmp(&a.1.len())));
    for (b, ms, _) in others {
        if held * 2 > total { break; }
        let share = ms.len() as f32 / (held as usize + ms.len()) as f32;
        let inside: Vec<PersonId> = co.iter().flat_map(|(_, m)| m.iter().copied()).collect();
        let near = nearness(w, &ms, &inside);
        let worth = ms.iter().map(|m| decide::coalition_worth(w, *m, share, near)).sum::<f32>() / ms.len() as f32;
        if worth > 0.0 { held += ms.len() as u32; co.push((b, ms)); }
    }
    // The vote of confidence.
    let inside: Vec<PersonId> = co.iter().flat_map(|(_, m)| m.iter().copied()).collect();
    let (mut ayes, mut noes) = (0.0f32, 0.0f32);
    let members: Vec<PersonId> = w.polity.body(r.body).members().filter_map(|a| match a { Actor::Person(p) => Some(p), _ => None }).collect();
    for m in members {
        let per = w.person(m);
        if !per.present || per.jailed_until.is_some() { continue; }
        let kin = super::alignment(w, m, formateur);
        match decide::investiture_vote(w, m, formateur, kin, inside.contains(&m)) { Some(true) => ayes += 1.0, Some(false) => noes += 1.0, None => {} }
    }
    let half = total as f32 / 2.0;
    let carried = match r.majority { Majority::Absolute => ayes > half, Majority::Simple => ayes > noes, Majority::Negative => noes <= half && ayes > 0.0 };
    let (oname, bname) = (w.polity.office(o).def.name.clone(), w.polity.body(r.body).def.name.clone());
    let names: Vec<String> = co.iter().map(|(b, _)| bloc_name(w, *b)).collect();
    let tally = format!("{} to {}", ayes as u32, noes as u32);
    let cb: Vec<Bloc> = co.iter().map(|(b, _)| *b).collect();
    if carried {
        w.gov.formations.remove(fi);
        let why = format!("invested by the {bname}, {tally}");
        invest(w, o, &r, formateur, &co, &why);
        w.chronicle_about("politics", format!("{} is invested as {oname} by the {bname}, {tally}, at the head of {}: {held} of {total} seats.", w.person(formateur).full_name(), join(&names)), vec![formateur], None);
    } else {
        let need = match r.majority { Majority::Absolute => format!("more than {} ayes", half.floor() as u32), Majority::Simple => "more ayes than noes".into(), Majority::Negative => format!("no more than {} against", half.floor() as u32) };
        w.chronicle_about("politics", format!("{} fails to win the {bname}'s confidence as {oname}, {tally} (needing {need}), with {}.", w.person(formateur).full_name(), join(&names)), vec![formateur], None);
        let day = w.day();
        let fm = &mut w.gov.formations[fi];
        fm.attempt += 1;
        fm.tried = tried;
        fm.next_day = day + 1;
        if fm.best.as_ref().is_none_or(|(_, a, _)| ayes > *a) { fm.best = Some((formateur, ayes, cb)); }
    }
}

fn join(names: &[String]) -> String {
    match names.len() { 0 => String::new(), 1 => names[0].clone(), n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]) }
}

/// Install the head of a government formed, record the coalition, share out its posts.
fn invest(w: &mut World, o: OfficeId, r: &Rule, head: PersonId, co: &[(Bloc, Vec<PersonId>)], why: &str) {
    if w.polity.office(o).holder != Some(Actor::Person(head)) { super::seat(w, o, Some(Actor::Person(head)), why); }
    let total = w.polity.body(r.body).seats.len() as u32;
    let held = co.iter().map(|(_, m)| m.len() as u32).sum();
    let programme = programme(w, co);
    let mut c = Coalition { office: o, body: r.body, head, blocs: co.iter().map(|(b, _)| *b).collect(), seats: held, of: total, posts: Vec::new(), programme, formed_day: w.day(), caretaker: false };
    // The posts, by seats: each to the bloc with the highest average (seats over posts it has + 1), the formateur's first on a tie.
    let jur = w.polity.office(o).jur;
    let mut had = vec![0u32; co.len()];
    for name in &r.posts {
        let Some(post) = w.polity.office_by_name(jur, name) else { continue };
        if post == o { continue; }
        let k = (0..co.len()).max_by(|a, b| { let (x, y) = (co[*a].1.len() as f32 / (had[*a] + 1) as f32, co[*b].1.len() as f32 / (had[*b] + 1) as f32); x.total_cmp(&y).then(b.cmp(a)) }).expect("a coalition has a bloc");
        had[k] += 1;
        c.posts.push((post, co[k].0));
    }
    w.gov.coalitions.retain(|x| x.office != o);
    let posts = c.posts.clone();
    w.gov.coalitions.push(c);
    for (post, b) in posts { fill_post(w, post, b, head); }
}

/// Fill a post of a coalition from the bloc it fell to: whoever of them already holds it keeps it; else the first
/// on the party's list (or the member alone) who may hold it and holds no other post.
fn fill_post(w: &mut World, post: OfficeId, b: Bloc, head: PersonId) {
    if let Some(Actor::Person(h)) = w.polity.office(post).holder { if in_bloc(w, b, h) { return; } }
    let pool = post_pool(w, SeatRef::Office(post)).unwrap_or_default();
    let Some(p) = pool.into_iter().filter(|p| *p != head).find(|p| super::stands(w, *p, SeatRef::Office(post))) else { return };
    let name = bloc_name(w, b);
    super::seat(w, post, Some(Actor::Person(p)), &format!("a post of the coalition, for {name}"));
}

fn in_bloc(w: &World, b: Bloc, p: PersonId) -> bool { match b { Bloc::Alone(x) => x == p, Bloc::Party(x) => w.person(p).civic.party == Some(x) } }

/// For a post a coalition has shared out: those of the bloc it fell to who may hold it and hold no other of the
/// coalition's posts, in the party's list order. None if the seat is no such post.
pub(super) fn post_pool(w: &World, seat: SeatRef) -> Option<Vec<PersonId>> {
    let SeatRef::Office(o) = seat else { return None };
    let c = w.gov.coalitions.iter().find(|c| !c.caretaker && c.posts.iter().any(|(x, _)| *x == o))?;
    let b = c.posts.iter().find(|(x, _)| *x == o).map(|(_, b)| *b)?;
    let other_posts: Vec<OfficeId> = c.posts.iter().map(|(x, _)| *x).filter(|x| *x != o).collect();
    let busy = |p: PersonId| other_posts.iter().any(|x| w.polity.office(*x).holder == Some(Actor::Person(p)));
    let cands: Vec<PersonId> = match b {
        Bloc::Alone(p) => vec![p],
        Bloc::Party(x) => w.polity.party(x).map(|y| y.order.clone()).unwrap_or_default(),
    };
    Some(cands.into_iter().filter(|p| w.persons.get(p.ix()).is_some_and(|x| x.present && x.alive) && !busy(*p) && (may_hold(w, seat, *p) || sits(w, seat, Actor::Person(*p)))).collect())
}

/// What a coalition's members, by seats, would most keep (+) or undo (-) of the statutes in force: their mean view.
fn programme(w: &World, co: &[(Bloc, Vec<PersonId>)]) -> Vec<(StatuteId, f32)> {
    let members: Vec<PersonId> = co.iter().flat_map(|(_, m)| m.iter().copied()).collect();
    if members.is_empty() { return Vec::new(); }
    let mut out: Vec<(StatuteId, f32)> = w.statutes.iter().rev().filter(|s| s.is_active()).take(40).map(|s| {
        let v = members.iter().map(|m| w.person(*m).opinion(s.id).unwrap_or(0.0)).sum::<f32>() / members.len() as f32;
        (s.id, v)
    }).filter(|(_, v)| v.abs() > 0.1).collect();
    out.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()).then(a.0.cmp(&b.0)));
    out.truncate(PROGRAMME);
    out
}

/// Every attempt has failed: the charter's fallback.
fn fallback(w: &mut World, o: OfficeId, r: &Rule, f: &Formation) {
    let (oname, bname) = (w.polity.office(o).def.name.clone(), w.polity.body(r.body).def.name.clone());
    w.gov.formations.retain(|x| x.office != o);
    match r.fallback {
        Fallback::Plurality => {
            let Some((p, ayes, cb)) = f.best.clone().filter(|(p, _, _)| w.persons[p.ix()].present) else { return };
            let all = blocs(w, r.body);
            let co: Vec<(Bloc, Vec<PersonId>)> = cb.iter().filter_map(|b| all.iter().find(|(x, _)| x == b).cloned()).collect();
            invest(w, o, r, p, &co, &format!("invested by the {bname} on the most ayes of any, {}", ayes as u32));
            w.chronicle_about("politics", format!("No one won a majority: {} is invested as {oname}, having had the most ayes of any.", w.person(p).full_name()), vec![p], None);
        }
        Fallback::Dissolve => {
            let poll = super::procedure::send_to_people(w, r.body);
            w.chronicle_about("politics", format!("No government could be formed: the {bname} is dissolved, and goes to the people on day {poll}."), Vec::new(), None);
            super::select::review_body(w, r.body);
        }
        Fallback::Caretaker => {
            // The outgoing holder governs on; failing them, whoever came nearest.
            let prev = match w.polity.office(o).holder { Some(Actor::Person(p)) => Some(p), _ => w.gov.last_holders.iter().rev().find(|(x, _)| *x == o).and_then(|(_, a)| match a { Actor::Person(p) => Some(*p), _ => None }) };
            let who = prev.filter(|p| w.persons[p.ix()].present && w.persons[p.ix()].alive).or(f.best.as_ref().map(|b| b.0).filter(|p| w.persons[p.ix()].present));
            let day = w.day();
            if let Some(p) = who {
                if w.polity.office(o).holder != Some(Actor::Person(p)) { super::seat(w, o, Some(Actor::Person(p)), "as caretaker until a government is formed"); }
                let total = w.polity.body(r.body).seats.len() as u32;
                w.gov.coalitions.retain(|x| x.office != o);
                let b = match w.person(p).civic.party { Some(x) => Bloc::Party(x), None => Bloc::Alone(p) };
                w.gov.coalitions.push(Coalition { office: o, body: r.body, head: p, blocs: vec![b], seats: 0, of: total, posts: Vec::new(), programme: Vec::new(), formed_day: day, caretaker: true });
                w.chronicle_about("politics", format!("No government could be formed: {} governs as caretaker {oname}; the parties of the {bname} try again in a week.", w.person(p).full_name()), vec![p], None);
            } else {
                w.chronicle_about("politics", format!("No government could be formed; the parties of the {bname} try again in a week."), Vec::new(), None);
            }
            w.gov.formations.push(Formation { office: o, body: r.body, attempt: 0, tried: Vec::new(), best: None, next_day: day + CARETAKER_DAYS });
        }
    }
}
