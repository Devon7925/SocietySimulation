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

struct Rule { body: BodyId }

fn rule(w: &World, o: OfficeId) -> Option<Rule> {
    let off = w.polity.offices.get(o.ix()).filter(|x| !x.abolished)?;
    let Selection::Investiture { body, .. } = &off.def.selection else { return None };
    let b = w.polity.body_by_name(off.jur, body)?;
    Some(Rule { body: b })
}

/// The name of a bloc, for the chronicle.
pub fn bloc_name(w: &World, b: Bloc) -> String {
    match b {
        Bloc::Party(p) => w.polity.party(p).map(|x| format!("the {}", x.name)).unwrap_or_else(|| "a party".into()),
        Bloc::Alone(p) => format!("{} (alone)", w.person(p).full_name()),
    }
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
