//! How seats are filled: every `statute::Selection`, for offices and for each seat group of a body; elections from
//! the call to the count; apportionment; departures; appointments and their consent; coups.
//!
//! Nobody here decides anything for anyone. Who stands is `politics::will_stand`; how a voter ranks the field is
//! `politics::rate_candidate` / `rate_list`; whom an appointer names is the one they rate highest among those willing
//! to serve; whether a consenting member agrees is their rating of the nominee. This file only counts and seats.
use super::tally::{self, ListRules};
use super::*;
use crate::{decide, enforce, law, scope};

/// Days between the call of an election and polling day.
pub const NOMINATION_DAYS: i32 = 3;
/// Polls are open from and to these hours on polling day.
pub const POLL_OPENS: f32 = 8.0;
pub const POLL_CLOSES: f32 = 20.0;
/// Days between the rounds of a two-round election.
const SECOND_ROUND_DAYS: i32 = 2;
/// Most who stand in one contest beyond the seats it fills.
const FIELD_BEYOND_SEATS: usize = 5;
/// Those willing to serve that an appointer, a co-opting body or the sitting members look over.
const SHORTLIST: usize = 6;
/// Lone candidates (lists of one) in a list vote.
const LONE_LISTS: usize = 4;
/// Days before a seat nobody could be found for is looked at again.
const RETRY_DAYS: i32 = 7;
/// No coup against someone who took the office this recently.
const COUP_REST_DAYS: i32 = 14;
/// A consenting member whose rating of a nominee is fainter than this, either way, abstains.
const INDIFFERENT: f32 = 0.05;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Names are put forward; polling is on `poll_day`.
    #[default]
    Nominations,
    /// The polls are open (or open on `poll_day`).
    Polling,
    /// Nobody had a majority: the two leaders meet again on `poll_day`.
    SecondRound,
}

/// Someone standing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub person: PersonId,
    /// The party they stand for (None: alone).
    pub party: Option<PartyId>,
}

/// A list in a list vote: a party's, or a lone candidate's list of one. `members` are candidate numbers in the
/// order they take seats (the party's order).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct List {
    pub party: Option<PartyId>,
    pub members: Vec<u16>,
}

/// How an office chosen through a college of districts shares out its electors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CollegeRule {
    pub electors: Expr,
    pub winner_take_all: bool,
}

/// An election from the call to the count: for an office, or for the seats of one seat group of a body returned
/// by one constituency.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Election {
    pub id: u32,
    pub seat: SeatRef,
    /// The body's seat group (0 for an office).
    pub group: u8,
    /// The district that returns these seats (None: the group's whole constituency, or an office's jurisdiction).
    pub district: Option<JurId>,
    /// The class whose seats are up (None: every seat of the constituency, or the empty places of a by-election).
    pub class: Option<u8>,
    pub seats: u32,
    /// Every seat of the constituency (and class) is up, not only empty places.
    pub full: bool,
    pub method: VoteMethod,
    pub franchise: Expr,
    pub weight: Expr,
    pub candidacy: Expr,
    pub roll: Expr,
    /// Filled after the body's other groups, to match the whole body to this list vote.
    pub compensatory: bool,
    /// The members of this body are the electors (an office chosen by a college that is a body). They vote at
    /// its sitting; nobody walks to a poll.
    pub by_body: Option<BodyId>,
    /// An office chosen by electors returned by districts: the districts (`areas`) and how electors go.
    pub college: Option<CollegeRule>,
    pub called_day: i32,
    pub poll_day: i32,
    pub phase: Phase,
    pub candidates: Vec<Candidate>,
    pub lists: Vec<List>,
    /// Who may vote, fixed when the polls open (sorted).
    pub electorate: Vec<PersonId>,
    /// For a college of districts: the districts, and the district of each ballot (index into `areas`).
    pub areas: Vec<JurId>,
    pub ballot_area: Vec<u16>,
    pub ballots: Vec<Ballot>,
    /// Who has voted (sorted).
    pub voted: Vec<PersonId>,
    /// The two candidates in a second round.
    pub runoff: Option<(u16, u16)>,
    /// The slot the polls close.
    pub closes: u32,
}

/// A nominee waiting on a body's consent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Confirmation {
    pub seat: SeatRef,
    pub group: u8,
    pub nominee: PersonId,
    pub body: BodyId,
    pub share: f32,
    /// Who named them, for the chronicle.
    pub by: String,
    /// The day the body takes it up.
    pub day: i32,
}

/// One constituency of a seat group: the district that returns its seats (None: the whole constituency), how
/// many, and the index within the group of its first seat (for classes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constituency {
    pub district: Option<JurId>,
    pub seats: u32,
    pub first: u32,
}

// ------------------------------------------------------------ small helpers

/// Does this person meet an expression (an empty or plain "true" one without asking)?
pub(super) fn holds(w: &World, expr: &str, p: PersonId) -> bool {
    let e = expr.trim();
    e.is_empty() || e == "true" || scope::person_bool(w, e, p, false)
}
/// What a person's ballot counts for (a plain "1" without asking).
pub(super) fn weight_of(w: &World, expr: &str, p: PersonId) -> f32 {
    let e = expr.trim();
    if e.is_empty() || e == "1" { 1.0 } else { scope::person_num(w, e, p, 1.0).max(0.0) }
}
/// The lowest-level district a person lives in (where they are, for those with no roof).
pub(super) fn home_jur(w: &World, p: PersonId) -> JurId {
    match w.home_of(p) { Some(h) => w.jur_of_place(h), None => w.jur_of_place(w.person(p).loc) }
}
pub(super) fn lives_in(w: &World, p: PersonId, jur: JurId) -> bool { w.polity.within(home_jur(w, p), jur) }
fn alive_here(w: &World, p: PersonId) -> bool { w.persons.get(p.ix()).is_some_and(|x| x.present && x.alive) }
fn adult_here(w: &World, p: PersonId) -> bool { alive_here(w, p) && w.is_adult(p) }

pub(super) fn group_of(w: &World, body: BodyId, g: u8) -> Option<SeatGroup> { w.polity.bodies.get(body.ix())?.def.seat_groups().into_iter().nth(g as usize) }
pub(super) fn seat_jur(w: &World, seat: SeatRef) -> Option<JurId> {
    match seat { SeatRef::Office(o) => w.polity.offices.get(o.ix()).filter(|x| !x.abolished).map(|x| x.jur), SeatRef::Body(b) => w.polity.bodies.get(b.ix()).filter(|x| !x.abolished).map(|x| x.jur) }
}
pub(super) fn seat_title(w: &World, seat: SeatRef, district: Option<JurId>) -> String {
    match seat {
        SeatRef::Office(o) => w.polity.offices.get(o.ix()).map(|x| format!("{} of {}", x.def.name, w.polity.jur_name(x.jur))).unwrap_or_default(),
        SeatRef::Body(b) => w.polity.bodies.get(b.ix()).map(|x| match district { Some(d) => format!("the {} ({})", x.def.name, w.polity.jur_name(d)), None => format!("the {} of {}", x.def.name, w.polity.jur_name(x.jur)) }).unwrap_or_default(),
    }
}
fn eligibility(w: &World, seat: SeatRef) -> Expr {
    match seat { SeatRef::Office(o) => w.polity.offices.get(o.ix()).map(|x| x.def.eligibility.clone()), SeatRef::Body(b) => w.polity.bodies.get(b.ix()).map(|x| x.def.eligibility.clone()) }.unwrap_or_default()
}
fn term_limit(w: &World, seat: SeatRef) -> u32 {
    match seat { SeatRef::Office(o) => w.polity.offices.get(o.ix()).map(|x| x.def.term_limit), SeatRef::Body(b) => w.polity.bodies.get(b.ix()).map(|x| x.def.term_limit) }.unwrap_or(0)
}
fn terms_served(w: &World, seat: SeatRef, a: Actor) -> u32 {
    match seat { SeatRef::Office(o) => w.polity.offices.get(o.ix()).map(|x| x.terms_of(a)), SeatRef::Body(b) => w.polity.bodies.get(b.ix()).map(|x| x.terms_of(a)) }.unwrap_or(0)
}
/// Does this person sit in the seat now?
pub(super) fn sits(w: &World, seat: SeatRef, a: Actor) -> bool {
    match seat { SeatRef::Office(o) => w.polity.offices.get(o.ix()).is_some_and(|x| x.holder == Some(a)), SeatRef::Body(b) => w.polity.bodies.get(b.ix()).is_some_and(|x| x.has_member(a)) }
}
/// May this person hold the seat: in town, an adult, eligible by its law, and within its term limit (a sitting
/// holder seeking another term counts the one they are serving).
pub(super) fn may_hold(w: &World, seat: SeatRef, p: PersonId) -> bool {
    if !adult_here(w, p) { return false; }
    let limit = term_limit(w, seat);
    if limit > 0 && terms_served(w, seat, Actor::Person(p)) >= limit { return false; }
    holds(w, &eligibility(w, seat), p)
}
fn is_played(w: &World, p: PersonId) -> bool { w.polity.player.possessing == Some(p) }
fn lot(w: &mut World, n: usize) -> Vec<u32> {
    let mut l: Vec<u32> = (0..n as u32).collect();
    w.rng.shuffle(&mut l);
    l
}
fn retry_blocked(w: &World, seat: SeatRef, group: u8) -> bool { let d = w.day(); w.gov.retry.iter().any(|(s, g, until)| *s == seat && *g == group && d < *until) }
fn set_retry(w: &mut World, seat: SeatRef, group: u8) {
    let until = w.day() + RETRY_DAYS;
    w.gov.retry.retain(|(s, g, _)| !(*s == seat && *g == group));
    w.gov.retry.push((seat, group, until));
}
pub(super) fn pending(w: &World, seat: SeatRef, group: u8) -> bool { w.gov.elections.iter().any(|e| e.seat == seat && e.group == group) }
pub(super) fn cancel_elections(w: &mut World, seat: SeatRef) {
    w.gov.elections.retain(|e| e.seat != seat);
    w.gov.confirmations.retain(|c| c.seat != seat);
    w.gov.appointments.retain(|a| a.seat != seat);
}

// ------------------------------------------------------------ body seats

/// Give someone a seat on a body. False if they already sit there or cannot.
pub(super) fn add_seat(w: &mut World, body: BodyId, s: Seat, how: &str) -> bool {
    let Some(b) = w.polity.bodies.get(body.ix()) else { return false };
    if b.abolished || b.has_member(s.member) { return false; }
    if let Actor::Person(p) = s.member { if !alive_here(w, p) { return false; } }
    let name = b.def.name.clone();
    let b = w.polity.body_mut(body);
    b.seats.push(s);
    match b.served.iter_mut().find(|(a, _)| *a == s.member) { Some(e) => e.1 += 1, None => b.served.push((s.member, 1)) }
    refresh_term(w, body);
    if let Actor::Person(p) = s.member { w.note(p, "politics", format!("I have a seat on the {name} ({how}).")); }
    true
}
/// Take a seat away. A non-empty `why` puts a line in the chronicle.
pub(super) fn remove_seat(w: &mut World, body: BodyId, a: Actor, why: &str) -> Option<Seat> {
    let b = w.polity.bodies.get_mut(body.ix())?;
    let i = b.seats.iter().position(|s| s.member == a)?;
    let s = b.seats.remove(i);
    let name = b.def.name.clone();
    refresh_term(w, body);
    if a == Actor::Player && w.polity.offices_of(Actor::Player).is_empty() && w.polity.bodies_of(Actor::Player).is_empty() { w.polity.player.deposed += 1; }
    if !why.is_empty() {
        let who = actor_name(w, a);
        w.chronicle_about("politics", format!("{who} no longer sits on the {name}: {why}."), actor_persons(a), None);
    }
    Some(s)
}
/// A body's next election falls due when the first of its seats' terms ends.
fn refresh_term(w: &mut World, body: BodyId) {
    let b = w.polity.body_mut(body);
    b.term_ends = b.seats.iter().filter_map(|s| s.term_ends).min();
}

// ------------------------------------------------------------ apportionment

fn under_of(w: &World, body_jur: JurId, under: &str) -> JurId { if under.trim().is_empty() { body_jur } else { w.polity.jur_by_name(under).unwrap_or(body_jur) } }

/// Reckon how many seats each district returns for every group returned by district (`Body::apportion`).
pub(super) fn reapportion(w: &mut World, body: BodyId) {
    let Some(b) = w.polity.bodies.get(body.ix()).filter(|b| !b.abolished) else { return };
    let jur = b.jur;
    let mut out: Vec<(u8, JurId, u32)> = Vec::new();
    for (g, group) in b.def.seat_groups().iter().enumerate() {
        match &group.constituency {
            Constituency_::EachDistrict { under, seats_each } => {
                for d in w.polity.children(under_of(w, jur, under)) { out.push((g as u8, d, *seats_each)); }
            }
            Constituency_::Apportioned { under, by, min_each, .. } => {
                let ds = w.polity.children(under_of(w, jur, under));
                if ds.is_empty() { continue; }
                let measure = measure(w, &ds, by);
                for (d, n) in ds.iter().zip(shares(&measure, group.seats, *min_each)) { out.push((g as u8, *d, n)); }
            }
            _ => {}
        }
    }
    let day = w.day();
    let b = w.polity.body_mut(body);
    b.apportion = out;
    b.apportioned_day = day;
}
type Constituency_ = crate::statute::Constituency;

/// The measure of each district: its people, its adults, its land, or the people matching an expression.
fn measure(w: &World, ds: &[JurId], by: &str) -> Vec<f64> {
    let mut m = vec![0.0f64; ds.len()];
    let by = by.trim();
    if by.eq_ignore_ascii_case("land") {
        for pc in &w.parcels { if let Some(i) = ds.iter().position(|d| w.polity.within(pc.jur, *d)) { m[i] += (pc.rect.w * pc.rect.h).max(1) as f64; } }
        return m;
    }
    let day = w.day();
    for p in w.persons.iter().filter(|p| p.present) {
        let ok = match by { "" | "people" => true, "adults" => p.age_on(day) >= ADULT_AGE, e => scope::person_bool(w, e, p.id, false) };
        if !ok { continue; }
        let home = home_jur(w, p.id);
        if let Some(i) = ds.iter().position(|d| w.polity.within(home, *d)) { m[i] += 1.0; }
    }
    m
}
/// Share `seats` among districts by measure, largest remainders, each getting at least `min_each` (as far as
/// the seats go round).
pub fn shares(measure: &[f64], seats: u32, min_each: u32) -> Vec<u32> {
    let n = measure.len();
    let mut fixed = vec![false; n];
    let mut out = vec![0u32; n];
    // Bounded by n: each round fixes at least one more district or ends.
    for _ in 0..=n {
        let left = seats.saturating_sub(fixed.iter().zip(&out).filter(|(f, _)| **f).map(|(_, o)| *o).sum());
        let v: Vec<f32> = (0..n).map(|i| if fixed[i] { 0.0 } else { measure[i].max(0.0) as f32 + 1e-6 }).collect();
        let share = tally::largest_remainder(&v, left, &[], &[]);
        let mut changed = false;
        for i in 0..n {
            if fixed[i] { continue; }
            out[i] = share[i];
            if share[i] < min_each { out[i] = min_each.min(left); fixed[i] = true; changed = true; }
        }
        if !changed { break; }
    }
    out
}

/// The constituencies of a group as things stand.
pub(super) fn constituencies(w: &World, body: BodyId, g: u8) -> Vec<Constituency> {
    let Some(b) = w.polity.bodies.get(body.ix()) else { return Vec::new() };
    let Some(group) = b.def.seat_groups().into_iter().nth(g as usize) else { return Vec::new() };
    let mut out = Vec::new();
    let mut first = 0;
    let mut push = |d: Option<JurId>, n: u32| { if n > 0 { out.push(Constituency { district: d, seats: n, first }); first += n; } };
    match &group.constituency {
        Constituency_::EachDistrict { seats_each, .. } => {
            let mine: Vec<(JurId, u32)> = b.apportion.iter().filter(|(x, _, _)| *x == g).map(|(_, d, n)| (*d, *n)).collect();
            if mine.is_empty() { push(None, group.seats.max(*seats_each)); }
            for (d, n) in mine { push(Some(d), n); }
        }
        Constituency_::Apportioned { single_member, .. } => {
            for (_, d, n) in b.apportion.iter().filter(|(x, _, _)| *x == g) {
                let kids = w.polity.children(*d);
                if *single_member && *n > 0 && kids.len() == *n as usize { for k in kids { push(Some(k), 1); } } else { push(Some(*d), *n); }
            }
        }
        _ => push(None, group.seats),
    }
    out
}
/// Does this person live in a group's constituency (`district`, or the whole of it)?
pub(super) fn in_constituency(w: &World, p: PersonId, body: BodyId, g: u8, district: Option<JurId>) -> bool {
    if let Some(d) = district { return lives_in(w, p, d); }
    let Some(b) = w.polity.bodies.get(body.ix()) else { return false };
    match group_of(w, body, g).map(|x| x.constituency) {
        Some(Constituency_::Named { districts }) => districts.iter().filter_map(|n| w.polity.jur_by_name(n)).any(|d| lives_in(w, p, d)),
        _ => lives_in(w, p, b.jur),
    }
}
/// Seats in a group, as its constituencies now stand.
pub(super) fn group_size(w: &World, body: BodyId, g: u8) -> u32 { constituencies(w, body, g).iter().map(|c| c.seats).sum() }

// ------------------------------------------------------------ the morning

pub(super) fn morning(w: &mut World) {
    departures(w);
    crate::engine::probe("gov: select departures");
    regencies(w);
    review_offices(w);
    super::coalition::morning(w);
    crate::engine::probe("gov: select review_offices");
    review_bodies(w);
    crate::engine::probe("gov: select review_bodies");
    confirmations(w);
    crate::engine::probe("gov: select confirmations");
    polls_morning(w);
    crate::engine::probe("gov: select polls_morning");
    coups(w);
    crate::engine::probe("gov: select coups");
    let day = w.day();
    w.gov.retry.retain(|(_, _, until)| *until > day);
    w.gov.rejected.retain(|(_, _, d)| *d + 28 > day);
}

/// Seats whose holders have died or left fall vacant; a hereditary seat passes to the heir at once, a list seat to
/// the next on the list.
fn departures(w: &mut World) {
    for i in 0..w.polity.offices.len() {
        let o = &w.polity.offices[i];
        if o.abolished { continue; }
        let Some(Actor::Person(p)) = o.holder else { continue };
        if alive_here(w, p) { continue; }
        let why = if w.person(p).alive { "they left the town" } else { "they died" };
        super::seat(w, OfficeId(i as u32), None, why);
    }
    for i in 0..w.polity.bodies.len() {
        if w.polity.bodies[i].abolished { continue; }
        let id = BodyId(i as u32);
        let gone: Vec<Seat> = w.polity.bodies[i].seats.iter().filter(|s| matches!(s.member, Actor::Person(p) if !alive_here(w, p))).copied().collect();
        for s in gone {
            let Actor::Person(p) = s.member else { continue };
            let why = if w.person(p).alive { "they left the town" } else { "they died" };
            remove_seat(w, id, s.member, why);
            refill_seat(w, id, s, Some(p));
        }
    }
}

/// A seat has fallen empty before its time: a hereditary seat passes to the heir, a list seat to the next on the
/// party's list who will serve. Anything else waits for the review (a by-election, a fresh appointment).
pub(super) fn refill_seat(w: &mut World, body: BodyId, s: Seat, prev: Option<PersonId>) {
    let Some(group) = group_of(w, body, s.group) else { return };
    let seat = SeatRef::Body(body);
    match &group.selection {
        Selection::Heredity => {
            if let Some(h) = prev.and_then(|p| heir(w, p, seat)) { add_seat(w, body, Seat { member: Actor::Person(h), since_day: w.day(), ..s }, "by inheritance"); }
        }
        Selection::Election { method, .. } if method.is_list() => {
            let Some(party) = s.party else { return };
            let order = w.polity.party(party).map(|x| x.order.clone()).unwrap_or_default();
            for c in order {
                if sits(w, seat, Actor::Person(c)) || !may_hold(w, seat, c) || !super::stands(w, c, seat) { continue; }
                if add_seat(w, body, Seat { member: Actor::Person(c), since_day: w.day(), ..s }, "next on the list") {
                    let (who, title) = (w.person(c).full_name(), seat_title(w, seat, None));
                    w.chronicle_about("politics", format!("{who}, next on the list, takes the empty seat on {title}."), vec![c], None);
                }
                return;
            }
        }
        _ => {}
    }
}

fn review_offices(w: &mut World) {
    let day = w.day();
    for i in 0..w.polity.offices.len() {
        let o = &w.polity.offices[i];
        if o.abolished { continue; }
        let id = o.id;
        let seat = SeatRef::Office(id);
        let (vacant, ends, term_days) = (o.holder.is_none(), o.term_ends, o.def.term_days);
        match o.def.selection.clone() {
            Selection::Fixed | Selection::Force => {}
            // An office held on merit is held on the standing list: one filled before everyone had sat the
            // examination goes to a later sitter who scores higher (the place was the best score's, not the first).
            Selection::Merit { score } if !vacant && !ends.is_some_and(|t| t <= day) => {
                let Some(Actor::Person(h)) = w.polity.office(id).holder else { continue };
                let held = scope::person_num(w, &score, h, f32::NEG_INFINITY);
                if let Some((p, _)) = best_on_merit(w, seat, 0, None, &score).filter(|(_, s)| *s > held + 1e-6) {
                    super::seat(w, id, Some(Actor::Person(p)), "on merit, scoring above the holder");
                }
            }
            Selection::Election { .. } | Selection::Indirect { .. } => {
                let due = vacant || ends.is_some_and(|t| t - day <= NOMINATION_DAYS);
                if due && !pending(w, seat, 0) && !retry_blocked(w, seat, 0) {
                    let poll = match ends { Some(t) if !vacant && t > day => t, _ => day + NOMINATION_DAYS };
                    call_office(w, id, poll);
                }
            }
            _ => {
                let due = vacant || ends.is_some_and(|t| t <= day);
                if !due || retry_blocked(w, seat, 0) || w.gov.appointments.iter().any(|a| a.seat == seat) || w.gov.confirmations.iter().any(|c| c.seat == seat) || w.gov.formations.iter().any(|f| f.office == id) { continue; }
                // An office whose term ran with a body just returned: the seat is given up, so that whoever held it
                // may be chosen again with the rest.
                let with = w.polity.office(id).def.serves_with.trim().to_string();
                let invested = matches!(w.polity.office(id).def.selection, Selection::Investiture { .. });
                if !vacant && !with.is_empty() && !invested { super::seat(w, id, None, &format!("the {with} was returned anew")); }
                if fill_office(w, id) == Fill::Nobody { set_retry(w, seat, 0); }
                // Whoever holds it now (confirmed in place, or because nobody else could be found) begins a new term.
                let o = w.polity.office_mut(id);
                if o.holder.is_some() && o.term_ends.is_some_and(|t| t <= day) { o.term_ends = if term_days > 0 { Some(day + term_days as i32) } else { None }; }
            }
        }
    }
}

fn review_bodies(w: &mut World) {
    for i in 0..w.polity.bodies.len() {
        if w.polity.bodies[i].abolished { continue; }
        review_body(w, BodyId(i as u32));
    }
}

/// Look over a body: apportionment due, terms ending, seats empty. Called each morning and when it is made.
pub(super) fn review_body(w: &mut World, id: BodyId) {
    let day = w.day();
    let b = w.polity.body(id).clone();
    let groups = b.def.seat_groups();
    if groups.iter().any(|g| matches!(g.constituency, Constituency_::EachDistrict { .. } | Constituency_::Apportioned { .. })) {
        let stale = groups.iter().any(|g| matches!(g.constituency, Constituency_::Apportioned { .. }) && g.reapportion_days > 0 && day - b.apportioned_day >= g.reapportion_days as i32);
        if b.apportion.is_empty() || stale { reapportion(w, id); }
    }
    let seat = SeatRef::Body(id);
    let elective = |g: &SeatGroup| matches!(g.selection, Selection::Election { .. } | Selection::Indirect { college: College::Districts { .. } });
    // A general election: when any elective group's seats come up, every elective group whose seats come up then
    // goes to the polls together (so that compensatory seats are counted with the rest).
    let due_soon = |s: &Seat| s.term_ends.is_some_and(|t| t - day <= NOMINATION_DAYS);
    for (gi, group) in groups.iter().enumerate() {
        let g = gi as u8;
        if pending(w, seat, g) || retry_blocked(w, seat, g) { continue; }
        let mine: Vec<Seat> = w.polity.body(id).seats.iter().filter(|s| s.group == g).copied().collect();
        let size = group_size(w, id, g);
        if elective(group) {
            let due: Vec<&Seat> = mine.iter().filter(|s| due_soon(s)).collect();
            let classes = group.classes.max(1);
            if !due.is_empty() {
                let poll = due.iter().filter_map(|s| s.term_ends).max().unwrap_or(day).max(day + 1);
                let mut up: Vec<u8> = due.iter().map(|s| s.class).collect();
                up.sort_unstable();
                up.dedup();
                let all_up = classes <= 1 || up.len() >= classes as usize || due.len() == mine.len();
                if all_up || group.compensatory { call_group(w, id, g, None, true, poll); } else { for c in up { call_group(w, id, g, Some(c), true, poll); } }
            } else if mine.is_empty() && size > 0 {
                // Never filled (or emptied): everyone at once, the classes drawn at the count.
                let poll = groups.iter().enumerate().filter(|(x, _)| *x != gi).find_map(|(x, _)| w.gov.elections.iter().find(|e| e.seat == seat && e.group == x as u8).map(|e| e.poll_day)).unwrap_or(day + NOMINATION_DAYS);
                call_group(w, id, g, None, true, poll);
            } else if (mine.len() as u32) < size && !group.compensatory && !group.selection_is_list() {
                // A by-election for the empty places, unless the seats are all up soon anyway.
                let soon = mine.iter().filter_map(|s| s.term_ends).min().is_some_and(|t| t - day <= 14);
                if !soon { by_elections(w, id, g, day + NOMINATION_DAYS); }
            }
            continue;
        }
        // Seats filled otherwise. Terms that have run out end (a co-opting or hereditary body simply carries on).
        if group.selection != Selection::Fixed && !matches!(group.selection, Selection::Cooptation | Selection::Heredity) {
            let expired: Vec<Actor> = mine.iter().filter(|s| s.term_ends.is_some_and(|t| t <= day)).map(|s| s.member).collect();
            for m in expired { remove_seat(w, id, m, "their term has ended"); }
        } else {
            let term = b.def.term_days;
            for s in w.polity.body_mut(id).seats.iter_mut().filter(|s| s.group == g && s.term_ends.is_some_and(|t| t <= day)) { s.term_ends = if term > 0 { Some(day + term as i32) } else { None }; }
            refresh_term(w, id);
        }
        fill_group(w, id, g);
    }
}

trait ListSel { fn selection_is_list(&self) -> bool; }
impl ListSel for SeatGroup { fn selection_is_list(&self) -> bool { matches!(&self.selection, Selection::Election { method, .. } if method.is_list()) } }

// ------------------------------------------------------------ calling elections

fn base_election(w: &mut World, seat: SeatRef, group: u8, district: Option<JurId>, seats: u32, poll_day: i32) -> Election {
    let id = w.gov.next_election;
    w.gov.next_election += 1;
    Election {
        id, seat, group, district, class: None, seats, full: true, method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into(), roll: "true".into(),
        compensatory: false, by_body: None, college: None, called_day: w.day(), poll_day: poll_day.max(w.day() + 1), phase: Phase::Nominations, candidates: Vec::new(), lists: Vec::new(),
        electorate: Vec::new(), areas: Vec::new(), ballot_area: Vec::new(), ballots: Vec::new(), voted: Vec::new(), runoff: None, closes: 0,
    }
}

/// Call the election for an office (its people at large, a college of districts, or a body's members).
fn call_office(w: &mut World, id: OfficeId, poll_day: i32) {
    let o = w.polity.office(id).clone();
    let seat = SeatRef::Office(id);
    let mut e = base_election(w, seat, 0, None, 1, poll_day);
    match &o.def.selection {
        Selection::Election { method, franchise, weight, candidacy } => { e.method = *method; e.franchise = franchise.clone(); e.weight = weight.clone(); e.candidacy = candidacy.clone(); }
        Selection::Indirect { college: College::Body { name } } => {
            let Some(b) = w.polity.body_by_name(o.jur, name) else { return };
            e.by_body = Some(b);
            e.method = VoteMethod::Ranked;
            e.poll_day = super::procedure::next_sitting(w, b, w.day());
        }
        Selection::Indirect { college: College::Districts { under, electors, winner_take_all, method } } => {
            e.method = *method;
            e.areas = w.polity.children(under_of(w, o.jur, under));
            if e.areas.is_empty() { e.areas = vec![o.jur]; }
            e.college = Some(CollegeRule { electors: electors.clone(), winner_take_all: *winner_take_all });
        }
        _ => return,
    }
    nominate(w, &mut e);
    announce(w, &e);
    w.gov.elections.push(e);
}

/// Call the elections for a group: one for each constituency (with `class`, only that class's seats).
fn call_group(w: &mut World, body: BodyId, g: u8, class: Option<u8>, full: bool, poll_day: i32) {
    let Some(group) = group_of(w, body, g) else { return };
    let seat = SeatRef::Body(body);
    let classes = group.classes.max(1) as u32;
    let list = group.selection_is_list();
    let cons = constituencies(w, body, g);
    // A list vote over several districts is still one vote over the whole group (lists are town-wide).
    let cons = if list && cons.len() > 1 { vec![Constituency { district: None, seats: cons.iter().map(|c| c.seats).sum(), first: 0 }] } else { cons };
    for c in cons {
        let seats = match class { Some(k) => (c.first..c.first + c.seats).filter(|i| i % classes == k as u32).count() as u32, None => c.seats };
        if seats == 0 { continue; }
        let mut e = base_election(w, seat, g, c.district, seats, poll_day);
        e.class = class;
        e.full = full;
        e.roll = group.roll.clone();
        e.compensatory = group.compensatory;
        match &group.selection {
            Selection::Election { method, franchise, weight, candidacy } => { e.method = *method; e.franchise = franchise.clone(); e.weight = weight.clone(); e.candidacy = candidacy.clone(); }
            Selection::Indirect { college: College::Districts { method, .. } } => e.method = *method,
            _ => return,
        }
        nominate(w, &mut e);
        announce(w, &e);
        w.gov.elections.push(e);
    }
}

/// By-elections for the constituencies of a group short of their seats.
fn by_elections(w: &mut World, body: BodyId, g: u8, poll_day: i32) {
    let Some(group) = group_of(w, body, g) else { return };
    let seat = SeatRef::Body(body);
    let mine: Vec<Seat> = w.polity.body(body).seats.iter().filter(|s| s.group == g).copied().collect();
    let cons = constituencies(w, body, g);
    let districts: Vec<Option<JurId>> = cons.iter().map(|c| c.district).collect();
    for c in cons {
        // Seats held for a district no longer drawn count against no constituency: they are kept until the
        // general election, and the empty places they leave are not by-elections.
        let have = mine.iter().filter(|s| s.district == c.district).count() as u32;
        if have >= c.seats { continue; }
        let orphans = mine.iter().filter(|s| !districts.contains(&s.district)).count() as u32;
        let need = (c.seats - have).saturating_sub(orphans);
        if need == 0 { continue; }
        let mut e = base_election(w, seat, g, c.district, need, poll_day);
        e.full = false;
        e.roll = group.roll.clone();
        if let Selection::Election { method, franchise, weight, candidacy } = &group.selection { e.method = *method; e.franchise = franchise.clone(); e.weight = weight.clone(); e.candidacy = candidacy.clone(); }
        nominate(w, &mut e);
        announce(w, &e);
        w.gov.elections.push(e);
    }
}

/// May this person stand in this election (the law of candidacy and residence, not their wish)?
fn may_stand(w: &World, e: &Election, p: PersonId) -> bool {
    if !may_hold(w, e.seat, p) || !holds(w, &e.candidacy, p) { return false; }
    // A by-election is for newcomers: those sitting already keep their places.
    if !e.full && sits(w, e.seat, Actor::Person(p)) { return false; }
    match e.seat {
        SeatRef::Office(o) => e.by_body.is_some() || lives_in(w, p, w.polity.office(o).jur),
        SeatRef::Body(b) => in_constituency(w, p, b, e.group, e.district),
    }
}

/// Those willing to stand, found by asking the eligible one by one from a point drawn by lot, until `cap` are found.
/// They are asked across the town, not door to door: people are numbered household by household, so asking in
/// number order would fill the field from two or three families. The step through the roll is near the golden
/// share of it and shares no factor with its length, so every person is still asked once before anyone twice.
fn volunteers(w: &mut World, seat: SeatRef, cap: usize, ok: &dyn Fn(&World, PersonId) -> bool) -> Vec<PersonId> {
    let n = w.persons.len();
    let mut out = Vec::new();
    if n == 0 || cap == 0 { return out; }
    let start = w.rng.index(n);
    let step = across(n);
    // Bounded by the number of people: once, in the morning an election is called.
    let mut at = start;
    for _ in 0..n {
        let p = PersonId(at as u32);
        at = (at + step) % n;
        if !ok(w, p) { continue; }
        if super::stands(w, p, seat) { out.push(p); if out.len() >= cap { break; } }
    }
    out
}

/// A step through a roll of `n` that visits everyone once (it shares no factor with `n`) and lands far from where
/// it last stood: the first such step at or above 0.618 of `n`.
fn across(n: usize) -> usize {
    fn gcd(a: usize, b: usize) -> usize { if b == 0 { a } else { gcd(b, a % b) } }
    if n <= 2 { return 1; }
    let mut s = ((n as f64 * 0.618) as usize).max(1);
    // Bounded: among any n consecutive numbers one is coprime to n (n - 1 is, at worst).
    while gcd(s, n) != 1 { s += 1; }
    s
}

/// Gather those who stand: for a list vote, each registered party's willing members in its order (and, unless the
/// law admits only parties' nominees, a few alone); otherwise whoever is willing, up to the field's size - each
/// party putting up no more of its members than there are seats, those highest on its list - or, where the law
/// admits only parties' nominees, each registered party's willing members in its order, as many as there are seats.
/// Each must be allowed to stand by the law (`law::attempt`) and pass the vetting party, if the law names one.
fn nominate(w: &mut World, e: &mut Election) {
    // Those already standing in another contest for the same body (other than for its compensatory list) do not stand twice.
    let elsewhere: Vec<PersonId> = w.gov.elections.iter().filter(|x| x.seat == e.seat && !x.compensatory && !e.compensatory).flat_map(|x| x.candidates.iter().map(|c| c.person)).collect();
    let place = poll_place(w, seat_jur(w, e.seat).unwrap_or(w.polity.town));
    let lawful = |w: &mut World, p: PersonId| law::attempt(w, p, &Act::new(Action::StandForOffice, place, decide::daily_scale(w, p))).proceeds();
    let snapshot = e.clone();
    let rules = super::party_law(w);
    let parties: Vec<PartyId> = w.polity.parties.iter().filter(|p| !p.dissolved).map(|p| p.id).filter(|p| super::party_registered(w, &rules, *p)).collect();
    let mut struck: Vec<PersonId> = Vec::new();
    if e.method.is_list() || rules.stand == PartyStanding::Parties {
        let cap = if !e.method.is_list() { e.seats } else if e.compensatory { e.seat_body().map(|b| w.polity.body(b).def.total_seats()).unwrap_or(e.seats) } else { e.seats } as usize;
        for party in parties {
            let order = w.polity.party(party).map(|x| x.order.clone()).unwrap_or_default();
            let mut members = Vec::new();
            for c in order {
                if members.len() >= cap { break; }
                if is_played(w, c) && !played_stands(w, e.seat) { continue; }
                if elsewhere.contains(&c) && !e.method.is_list() { continue; }
                if !may_stand(w, &snapshot, c) || !super::stands(w, c, e.seat) || !lawful(w, c) { continue; }
                if !super::vetted(w, &rules, c) { struck.push(c); continue; }
                members.push(e.candidates.len() as u16);
                e.candidates.push(Candidate { person: c, party: Some(party) });
            }
            if !members.is_empty() && e.method.is_list() { e.lists.push(List { party: Some(party), members }); }
        }
        if e.method.is_list() && rules.stand == PartyStanding::Open {
            let lone = volunteers(w, e.seat, LONE_LISTS, &|w, p| w.person(p).civic.party.is_none() && may_stand(w, &snapshot, p));
            for p in lone {
                if !lawful(w, p) { continue; }
                if !super::vetted(w, &rules, p) { struck.push(p); continue; }
                e.lists.push(List { party: None, members: vec![e.candidates.len() as u16] });
                e.candidates.push(Candidate { person: p, party: None });
            }
        }
    } else {
        let cap = e.seats as usize + FIELD_BEYOND_SEATS;
        let pool = volunteers(w, e.seat, cap, &|w, p| !elsewhere.contains(&p) && may_stand(w, &snapshot, p) && (!is_played(w, p) || played_stands(w, snapshot.seat)));
        // A party puts up no more of its members than there are seats: those of its willing members highest on its list.
        let rank = |w: &World, p: PersonId| w.person(p).civic.party.and_then(|x| w.polity.party(x)).and_then(|x| x.order.iter().position(|m| *m == p)).unwrap_or(usize::MAX);
        let mut put_up: Vec<(PartyId, usize)> = Vec::new();
        let mut ordered = pool.clone();
        ordered.sort_by_key(|p| (rank(w, *p), p.0));
        let mut chosen: Vec<PersonId> = Vec::new();
        for p in ordered {
            let party = w.person(p).civic.party.filter(|x| parties.contains(x));
            if let Some(x) = party {
                let n = match put_up.iter_mut().find(|(y, _)| *y == x) { Some(e) => { e.1 += 1; e.1 } None => { put_up.push((x, 1)); 1 } };
                if n > e.seats as usize { continue; }
            }
            chosen.push(p);
        }
        for p in pool {
            if !chosen.contains(&p) || !lawful(w, p) { continue; }
            if !super::vetted(w, &rules, p) { struck.push(p); continue; }
            // A member of a party the law does not register stands alone.
            let party = w.person(p).civic.party.filter(|x| parties.contains(x));
            e.candidates.push(Candidate { person: p, party });
        }
    }
    if !struck.is_empty() {
        let t = seat_title(w, e.seat, e.district);
        let by = w.polity.party_by_name(&rules.vet).and_then(|v| w.polity.party(v)).map(|v| match v.charter.as_ref().map(|c| c.organ.trim()).filter(|o| !o.is_empty()) { Some(o) => format!("the {o} of the {}", v.name), None => format!("the {}", v.name) }).unwrap_or_default();
        let names: Vec<String> = struck.iter().map(|p| w.person(*p).full_name()).collect();
        w.chronicle_about("politics", format!("{} struck {} from the field for {t}.", capitalise(&by), names.join(", ")), struck.clone(), None);
        for p in struck { w.note(p, "politics", format!("I was not allowed to stand for {t}.")); }
    }
    for c in e.candidates.clone() { let t = seat_title(w, e.seat, e.district); w.note(c.person, "politics", format!("I put my name forward for {t}.")); }
}
fn capitalise(s: &str) -> String { let mut c = s.chars(); match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() } }
/// Whether the person the player lives as stands, when the player has said (otherwise they judge for themselves).
fn played_stands(w: &World, seat: SeatRef) -> bool {
    let name = match seat { SeatRef::Office(o) => w.polity.office(o).def.name.clone(), SeatRef::Body(b) => w.polity.body(b).def.name.clone() };
    w.polity.player.overrides.stand.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)).map(|(_, v)| *v).unwrap_or(true)
}
impl Election {
    fn seat_body(&self) -> Option<BodyId> { match self.seat { SeatRef::Body(b) => Some(b), _ => None } }
}

fn announce(w: &mut World, e: &Election) {
    let title = seat_title(w, e.seat, e.district);
    let names: Vec<String> = e.candidates.iter().map(|c| w.person(c.person).full_name()).collect();
    let standing = if names.is_empty() { "Nobody has yet put their name forward.".to_string() } else { format!("Standing: {}.", names.join(", ")) };
    let when = if e.poll_day == w.day() + 1 { "tomorrow".to_string() } else { format!("day {}", e.poll_day) };
    w.chronicle_about("politics", format!("An election for {title} is called for {when}. {standing}"), e.candidates.iter().map(|c| c.person).collect(), None);
}

// ------------------------------------------------------------ polling

/// On polling day nominations close and the polls open: the roll is fixed. An uncontested field is returned at once;
/// an empty one puts the election off (sitting members serve on meanwhile).
fn polls_morning(w: &mut World) {
    let day = w.day();
    let mut ix = 0;
    while ix < w.gov.elections.len() {
        let e = &w.gov.elections[ix];
        if e.phase == Phase::Polling || e.poll_day > day { ix += 1; continue; }
        let mut e = w.gov.elections.remove(ix);
        if !seat_exists(w, e.seat) { continue; }
        // Those who have died or gone are struck off; the lists' and the second round's numbers follow.
        let keep: Vec<bool> = e.candidates.iter().map(|c| alive_here(w, c.person)).collect();
        if keep.iter().any(|k| !k) {
            let mut new_ix = vec![u16::MAX; keep.len()];
            let mut k = 0u16;
            for (i, ok) in keep.iter().enumerate() { if *ok { new_ix[i] = k; k += 1; } }
            let mut i = 0;
            e.candidates.retain(|_| { i += 1; keep[i - 1] });
            for l in e.lists.iter_mut() { l.members = l.members.iter().map(|m| new_ix[*m as usize]).filter(|m| *m != u16::MAX).collect(); }
            e.lists.retain(|l| !l.members.is_empty());
            e.runoff = e.runoff.and_then(|(a, b)| { let (x, y) = (new_ix[a as usize], new_ix[b as usize]); if x == u16::MAX || y == u16::MAX { None } else { Some((x, y)) } });
            // A second round one of whose two has gone is won by the other.
            if e.phase == Phase::SecondRound && e.runoff.is_none() && e.candidates.len() <= 1 { e.phase = Phase::Polling; }
        }
        let title = seat_title(w, e.seat, e.district);
        if e.candidates.is_empty() {
            w.chronicle("politics", format!("Nobody stood for {title}. The election is put off."));
            set_retry(w, e.seat, e.group);
            postpone(w, &e);
            continue;
        }
        if !e.method.is_list() && e.by_body.is_none() && e.college.is_none() && e.candidates.len() <= e.seats as usize && e.phase != Phase::SecondRound {
            let winners: Vec<(PersonId, Option<PartyId>)> = e.candidates.iter().map(|c| (c.person, c.party)).collect();
            let names: Vec<String> = winners.iter().map(|(p, _)| w.person(*p).full_name()).collect();
            w.chronicle_about("politics", format!("{} stood unopposed for {title}.", names.join(" and ")), winners.iter().map(|x| x.0).collect(), None);
            seat_winners(w, &e, &winners);
            continue;
        }
        if e.phase == Phase::Nominations { e.phase = Phase::Polling; }
        e.electorate = roll_of(w, &e);
        e.closes = if e.by_body.is_some() { w.slot_at(super::procedure::SITTING_CLOSES) } else { w.slot_at(POLL_CLOSES) };
        w.gov.polls_today = true;
        w.gov.next_due = w.gov.next_due.min(e.closes);
        w.gov.elections.insert(ix, e);
        ix += 1;
    }
}
fn seat_exists(w: &World, seat: SeatRef) -> bool { seat_jur(w, seat).is_some() }

/// Who may vote in an election: everyone franchised, on the group's roll, living in the constituency (for a
/// college that is a body: its members). Sorted.
fn roll_of(w: &World, e: &Election) -> Vec<PersonId> {
    if let Some(b) = e.by_body { let mut v: Vec<PersonId> = w.polity.body(b).members().filter_map(|a| match a { Actor::Person(p) => Some(p), _ => None }).collect(); v.sort(); return v; }
    let jur = seat_jur(w, e.seat).unwrap_or(w.polity.town);
    // Bounded by the people: once, the morning the polls open.
    w.persons.iter().filter(|p| p.present && p.alive).map(|p| p.id).filter(|p| {
        let here = match e.seat { SeatRef::Office(_) => lives_in(w, *p, jur), SeatRef::Body(b) => in_constituency(w, *p, b, e.group, e.district) };
        here && holds(w, &e.franchise, *p) && holds(w, &e.roll, *p)
    }).collect()
}

/// An election that could not be held: those sitting serve on a little longer.
fn postpone(w: &mut World, e: &Election) {
    let until = w.day() + RETRY_DAYS;
    match e.seat {
        SeatRef::Office(o) => { let o = w.polity.office_mut(o); if o.term_ends.is_some_and(|t| t < until) { o.term_ends = Some(until); } }
        SeatRef::Body(b) => {
            for s in w.polity.body_mut(b).seats.iter_mut().filter(|s| s.group == e.group && (e.district.is_none() || s.district == e.district) && e.class.is_none_or(|c| s.class == c)) {
                if s.term_ends.is_some_and(|t| t < until) { s.term_ends = Some(until); }
            }
            refresh_term(w, b);
        }
    }
}

fn polls_open(w: &World) -> bool { w.gov.polls_today && (POLL_OPENS..POLL_CLOSES).contains(&w.hour()) }
fn open_for(w: &World, e: &Election, p: PersonId) -> bool {
    e.phase != Phase::Nominations && e.poll_day == w.day() && e.by_body.is_none() && w.slot < e.closes && e.electorate.binary_search(&p).is_ok() && e.voted.binary_search(&p).is_err()
}
pub(super) fn has_ballot(w: &World, p: PersonId) -> bool { polls_open(w) && w.gov.elections.iter().any(|e| open_for(w, e, p)) }

/// A voter's ballot: the field ranked by how they rate each candidate; for approval, those they rate above the
/// mean of the field; for a list vote, the list they rate best, and (for an open list) its candidate they rate best.
fn ballot_of(w: &mut World, ix: usize, p: PersonId) -> Ballot {
    let e = &w.gov.elections[ix];
    let (seat, method) = (e.seat, e.method);
    let field: Vec<(u16, PersonId)> = e.candidates.iter().enumerate().filter(|(c, _)| e.runoff.is_none_or(|(a, b)| *c as u16 == a || *c as u16 == b)).map(|(c, x)| (c as u16, x.person)).collect();
    let weight = weight_of(w, &e.weight.clone(), p);
    // integration: the player marks the ballot of the person they live as, where they have said how.
    if w.polity.player.possessing == Some(p) {
        let name = match seat { SeatRef::Office(o) => w.polity.office(o).def.name.clone(), SeatRef::Body(b) => w.polity.body(b).def.name.clone() };
        let chosen: Vec<u16> = w.polity.player.overrides.ballots.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)).map(|(_, order)| order.iter().filter_map(|q| field.iter().find(|(_, x)| x == q).map(|(c, _)| *c)).collect()).unwrap_or_default();
        if let Some(&first) = chosen.first() {
            if method.is_list() {
                let lists = &w.gov.elections[ix].lists;
                let li = lists.iter().position(|l| l.members.contains(&first));
                if let Some(li) = li { return Ballot { voter: p, ranking: vec![first], list: Some(li as u16), weight }; }
            } else {
                return Ballot { voter: p, ranking: chosen, list: None, weight };
            }
        }
    }
    if method.is_list() {
        let lists = w.gov.elections[ix].lists.clone();
        let mut best: Option<(u16, f32)> = None;
        for (li, l) in lists.iter().enumerate() {
            let r = match l.party { Some(party) => super::rates_list(w, p, party), None => { let c = w.gov.elections[ix].candidates[l.members[0] as usize].person; let sitting = sits(w, seat, Actor::Person(c)); super::rates(w, p, c, sitting) } };
            if best.is_none_or(|(_, b)| r > b) { best = Some((li as u16, r)); }
        }
        let open = tally::ListRules::of(&method).is_some_and(|r| r.open);
        let mut ranking = Vec::new();
        if let (true, Some((li, _))) = (open, best) {
            let mut top: Option<(u16, f32)> = None;
            for c in lists[li as usize].members.iter().take(SHORTLIST * 2) {
                let cand = w.gov.elections[ix].candidates[*c as usize].person;
                let sitting = sits(w, seat, Actor::Person(cand));
                let r = super::rates(w, p, cand, sitting);
                if top.is_none_or(|(_, b)| r > b) { top = Some((*c, r)); }
            }
            ranking.extend(top.map(|(c, _)| c));
        }
        return Ballot { voter: p, ranking, list: best.map(|(l, _)| l), weight };
    }
    let mut scored: Vec<(u16, f32)> = Vec::with_capacity(field.len());
    for (c, cand) in field {
        let sitting = sits(w, seat, Actor::Person(cand));
        scored.push((c, super::rates(w, p, cand, sitting)));
    }
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    let ranking: Vec<u16> = if method == VoteMethod::Approval {
        let mean = scored.iter().map(|(_, s)| *s).sum::<f32>() / scored.len().max(1) as f32;
        let n = scored.iter().filter(|(_, s)| *s > mean).count().max(1);
        scored.iter().take(n).map(|(c, _)| *c).collect()
    } else { scored.iter().map(|(c, _)| *c).collect() };
    Ballot { voter: p, ranking, list: None, weight }
}

/// The ballots `p` may cast in elections now open, cast in person.
pub(super) fn cast(w: &mut World, p: PersonId) {
    if !polls_open(w) { return; }
    for ix in 0..w.gov.elections.len() {
        if !open_for(w, &w.gov.elections[ix], p) { continue; }
        let ballot = ballot_of(w, ix, p);
        let area = {
            let e = &w.gov.elections[ix];
            if e.college.is_some() { let h = home_jur(w, p); e.areas.iter().position(|d| w.polity.within(h, *d)).unwrap_or(0) as u16 } else { 0 }
        };
        let seat = w.gov.elections[ix].seat;
        super::note_act(w, p, super::ActKind::Elected, StatuteId(0), false, true, Some(seat));
        let e = &mut w.gov.elections[ix];
        if let Err(i) = e.voted.binary_search(&p) { e.voted.insert(i, p); }
        if e.college.is_some() { e.ballot_area.push(area); }
        e.ballots.push(ballot);
    }
}

/// Polls whose time has come are counted (compensatory seats after the rest of their body's, so the whole body can
/// be matched to the list vote).
pub(super) fn close_due(w: &mut World) {
    let now = w.slot;
    let mut due: Vec<u32> = w.gov.elections.iter().filter(|e| e.phase != Phase::Nominations && e.closes > 0 && e.closes <= now).map(|e| e.id).collect();
    if due.is_empty() { return; }
    due.sort_by_key(|id| w.gov.elections.iter().find(|e| e.id == *id).map(|e| (e.compensatory, e.id)).unwrap_or((true, *id)));
    for id in due {
        let Some(ix) = w.gov.elections.iter().position(|e| e.id == id) else { continue };
        let e = w.gov.elections.remove(ix);
        count_election(w, e);
    }
    if !w.gov.elections.iter().any(|e| e.phase != Phase::Nominations && e.poll_day == w.day()) { w.gov.polls_today = false; }
}

fn num(x: f32) -> String { if (x - x.round()).abs() < 0.005 { format!("{x:.0}") } else { format!("{x:.1}") } }

fn count_election(w: &mut World, mut e: Election) {
    if !seat_exists(w, e.seat) { return; }
    let title = seat_title(w, e.seat, e.district);
    let n = e.candidates.len();
    // A college that is a body votes at its sitting.
    if let Some(b) = e.by_body {
        let members: Vec<PersonId> = w.polity.body(b).members().filter_map(|a| match a { Actor::Person(p) if alive_here(w, p) => Some(p), _ => None }).collect();
        e.ballots.clear();
        for m in members {
            let mut scored: Vec<(u16, f32)> = Vec::new();
            for (c, cand) in e.candidates.iter().enumerate() { let s = super::rates(w, m, cand.person, sits(w, e.seat, Actor::Person(cand.person))); scored.push((c as u16, s)); }
            scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
            e.ballots.push(Ballot { voter: m, ranking: scored.into_iter().map(|(c, _)| c).collect(), list: None, weight: 1.0 });
        }
    }
    if e.ballots.is_empty() {
        w.chronicle("politics", format!("Nobody came to vote for {title}. The election is put off."));
        set_retry(w, e.seat, e.group);
        postpone(w, &e);
        return;
    }
    let lots = lot(w, n.max(e.lists.len()));
    let winners: Vec<(PersonId, Option<PartyId>)> = if let Some(rule) = e.college.clone() {
        college_count(w, &e, &rule, &lots).into_iter().map(|c| (e.candidates[c].person, e.candidates[c].party)).collect()
    } else if let Some(rules) = ListRules::of(&e.method) {
        list_count(w, &e, &rules, &lots)
    } else if e.method == VoteMethod::Runoff && e.seats == 1 && e.phase != Phase::SecondRound && e.by_body.is_none() {
        let all = vec![true; n];
        match tally::runoff_first_round(&e.ballots, n, &all, &lots) {
            Some(tally::FirstRound::Winner(a)) => vec![(e.candidates[a].person, e.candidates[a].party)],
            Some(tally::FirstRound::SecondRound(a, b)) => {
                let (na, nb) = (w.person(e.candidates[a].person).full_name(), w.person(e.candidates[b].person).full_name());
                e.phase = Phase::SecondRound;
                e.runoff = Some((a as u16, b as u16));
                e.ballots.clear();
                e.voted.clear();
                e.electorate.clear();
                e.poll_day = w.day() + SECOND_ROUND_DAYS;
                e.closes = 0;
                let persons = vec![e.candidates[a].person, e.candidates[b].person];
                w.chronicle_about("politics", format!("Nobody won more than half the votes for {title}. {na} and {nb} meet in a second round on day {}.", e.poll_day), persons, None);
                w.gov.elections.push(e);
                return;
            }
            None => Vec::new(),
        }
    } else if let Some((a, b)) = e.runoff {
        tally::second_round(&e.ballots, a as usize, b as usize, &lots).into_iter().map(|c| (e.candidates[c].person, e.candidates[c].party)).collect()
    } else {
        tally::count(&e.method, &e.ballots, n, e.seats as usize, &lots).into_iter().map(|c| (e.candidates[c].person, e.candidates[c].party)).collect()
    };
    let winners: Vec<(PersonId, Option<PartyId>)> = winners.into_iter().filter(|(p, _)| alive_here(w, *p)).collect();
    if winners.is_empty() && !e.compensatory {
        w.chronicle("politics", format!("The election for {title} chose nobody. It is put off."));
        set_retry(w, e.seat, e.group);
        postpone(w, &e);
        return;
    }
    let cast: f32 = e.ballots.iter().map(|b| b.weight).sum();
    let names: Vec<String> = winners.iter().map(|(p, _)| w.person(*p).full_name()).collect();
    let line = format!("The count for {title}: {} elected, of {} votes cast; {} of {} who could vote did.", if names.is_empty() { "nobody".to_string() } else { names.join(", ") }, num(cast), e.voted.len().max(e.ballots.len()), e.electorate.len());
    w.chronicle_about("politics", line, winners.iter().map(|x| x.0).collect(), None);
    seat_winners(w, &e, &winners);
}

/// An office chosen by electors returned by districts: each district's people choose by the method; its electors
/// go all to its winner or are shared by its vote; most electors wins.
fn college_count(w: &World, e: &Election, rule: &CollegeRule, lots: &[u32]) -> Vec<usize> {
    let n = e.candidates.len();
    let mut electors = vec![0.0f32; n];
    for (ai, d) in e.areas.iter().enumerate() {
        let ballots: Vec<Ballot> = e.ballots.iter().zip(&e.ballot_area).filter(|(_, a)| **a as usize == ai).map(|(b, _)| b.clone()).collect();
        if ballots.is_empty() { continue; }
        let k = scope::district_num(w, &rule.electors, *d, 1.0).round().max(0.0) as u32;
        if rule.winner_take_all {
            if let Some(c) = tally::count(&e.method, &ballots, n, 1, lots).first() { electors[*c] += k as f32; }
        } else {
            let first = tally::plurality_scores(&ballots, n, &vec![true; n]);
            for (c, s) in tally::largest_remainder(&first, k, &[], lots).into_iter().enumerate() { electors[c] += s as f32; }
        }
    }
    tally::top(&electors, 1, lots)
}

/// A list vote: plain (seats shared among the lists that clear the bar) or compensatory (the whole body matched to
/// the list vote, given the seats already won in its other groups).
fn list_count(w: &World, e: &Election, rules: &ListRules, lots: &[u32]) -> Vec<(PersonId, Option<PartyId>)> {
    let votes = tally::list_votes(&e.ballots, e.lists.len());
    let body = e.seat_body();
    let sitting = |p: PersonId| body.is_some_and(|b| w.polity.body(b).has_member(Actor::Person(p)));
    // In each list's order (by personal votes, if open), skipping any of its candidates already seated elsewhere in the body.
    let orders: Vec<Vec<u16>> = e.lists.iter().enumerate().map(|(li, l)| tally::list_order(&e.ballots, li as u16, &l.members, rules.open)).collect();
    let avail: Vec<Vec<u16>> = orders.iter().map(|o| o.iter().copied().filter(|c| !(e.compensatory && sitting(e.candidates[*c as usize].person))).collect()).collect();
    let caps: Vec<u32> = avail.iter().map(|a| a.len() as u32).collect();
    let seats: Vec<u32> = if e.compensatory {
        let Some(b) = body else { return Vec::new() };
        let others: Vec<Seat> = w.polity.body(b).seats.iter().filter(|s| s.group != e.group).copied().collect();
        let won: Vec<u32> = e.lists.iter().map(|l| match l.party { Some(p) => others.iter().filter(|s| s.party == Some(p)).count() as u32, None => others.iter().filter(|s| s.member == Actor::Person(e.candidates[l.members[0] as usize].person)).count() as u32 }).collect();
        let listed = won.iter().sum::<u32>();
        let unlisted = (others.len() as u32).saturating_sub(listed);
        let groups = w.polity.body(b).def.seat_groups().len() as u8;
        let total: u32 = (0..groups).filter(|g| *g != e.group).map(|g| group_size(w, b, g)).sum::<u32>() + e.seats;
        tally::top_up(&votes, &won, unlisted, total, rules, &caps, lots).list_seats
    } else {
        tally::proportional(&votes, e.seats, rules, &caps, lots)
    };
    let mut out = Vec::new();
    for (li, k) in seats.iter().enumerate() {
        for c in avail[li].iter().take(*k as usize) { out.push((e.candidates[*c as usize].person, e.lists[li].party)); }
    }
    out
}

/// Put the winners in: an office is filled; a body's seats in the constituency (and class) that were up are
/// emptied and the winners take them, each with its class and term.
fn seat_winners(w: &mut World, e: &Election, winners: &[(PersonId, Option<PartyId>)]) {
    let day = w.day();
    match e.seat {
        SeatRef::Office(o) => { if let Some((p, _)) = winners.first() { super::seat(w, o, Some(Actor::Person(*p)), "elected"); } }
        SeatRef::Body(b) => {
            let Some(group) = group_of(w, b, e.group) else { return };
            let term = w.polity.body(b).def.term_days;
            let classes = group.classes.max(1) as u32;
            let cons = constituencies(w, b, e.group);
            let first = cons.iter().find(|c| c.district == e.district).map(|c| c.first).unwrap_or(0);
            let drawn: Vec<Option<JurId>> = cons.iter().map(|c| c.district).collect();
            let mut freed: Vec<u8> = Vec::new();
            if e.full {
                let leaving: Vec<Seat> = w.polity.body(b).seats.iter().filter(|s| s.group == e.group && (e.compensatory || s.district == e.district || (e.class.is_none() && !drawn.contains(&s.district)) || (e.district.is_none() && e.method.is_list())) && e.class.is_none_or(|c| s.class == c)).copied().collect();
                for s in leaving {
                    let back = winners.iter().any(|(p, _)| Actor::Person(*p) == s.member);
                    remove_seat(w, b, s.member, if back { "" } else { "not returned at the election" });
                }
            } else {
                // The classes the empty places belong to.
                let have: Vec<u8> = w.polity.body(b).seats.iter().filter(|s| s.group == e.group && s.district == e.district).map(|s| s.class).collect();
                let c_seats = cons.iter().find(|c| c.district == e.district).map(|c| c.seats).unwrap_or(e.seats);
                let mut want: Vec<u8> = (first..first + c_seats).map(|k| (k % classes) as u8).collect();
                for h in have { if let Some(i) = want.iter().position(|x| *x == h) { want.remove(i); } }
                freed = want;
            }
            for (j, (p, party)) in winners.iter().enumerate() {
                let class = match (e.class, e.full) {
                    (Some(c), _) => c,
                    (None, true) => ((first + j as u32) % classes) as u8,
                    (None, false) => freed.get(j).copied().unwrap_or(0),
                };
                // A seat of a class takes that class's turn; a class drawn at a first election serves a share of a term.
                let peer = w.polity.body(b).seats.iter().find(|s| s.group == e.group && s.class == class && s.term_ends.is_some()).and_then(|s| s.term_ends);
                let term_ends = if term == 0 { None } else if e.class.is_some() || classes <= 1 { Some(day + term as i32) } else if !e.full { peer.or(Some(day + term as i32)) } else { Some(day + (term * (class as u32 + 1) / classes).max(1) as i32) };
                let s = Seat { member: Actor::Person(*p), group: e.group, district: e.district, class, party: *party, since_day: day, term_ends };
                // One who sits for another of its seats (lines redrawn under them, and they stood where they now
                // live) takes this one and leaves that: it is filled at its own count, or falls empty to be filled
                // as any empty seat is. (Kept, the new seat would not be taken, and the old would go at its count.)
                if w.polity.body(b).has_member(s.member) { remove_seat(w, b, s.member, "elected for another seat"); }
                add_seat(w, b, s, "elected");
            }
            if e.full && e.class.is_none() { renew_with(w, b); }
        }
    }
    for (p, _) in winners { law::emit(w, EventKind::Election, *p); }
}

// ------------------------------------------------------------ the other ways of filling a seat

#[derive(PartialEq)]
pub(super) enum Fill { Done, Wait, Nobody }

/// Whom a chooser would put in a seat: the one they rate highest of those willing to serve.
fn choose(w: &mut World, chooser: PersonId, pool: &[PersonId], seat: SeatRef) -> Option<PersonId> {
    let mut best: Option<(PersonId, f32)> = None;
    for c in pool.iter().copied().filter(|c| *c != chooser) {
        let s = super::rates(w, chooser, c, sits(w, seat, Actor::Person(c)));
        if best.is_none_or(|(_, b)| s > b) { best = Some((c, s)); }
    }
    best.map(|(c, _)| c)
}
/// The choice of a body: each member names their favourite; most names wins (ties to the lower id).
fn body_choice(w: &mut World, body: BodyId, pool: &[PersonId], seat: SeatRef) -> Option<PersonId> {
    let members: Vec<PersonId> = w.polity.body(body).members().filter_map(|a| match a { Actor::Person(p) => Some(p), _ => None }).collect();
    let mut counts: Vec<(PersonId, u32)> = Vec::new();
    for m in members {
        if let Some(c) = choose(w, m, pool, seat) { match counts.iter_mut().find(|(p, _)| *p == c) { Some(e) => e.1 += 1, None => counts.push((c, 1)) } }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    counts.first().map(|(p, _)| *p)
}
/// Those willing to serve in a seat (for a body group, in its constituency), up to the shortlist's length.
fn willing(w: &mut World, seat: SeatRef, g: u8, district: Option<JurId>) -> Vec<PersonId> {
    let rejected: Vec<PersonId> = w.gov.rejected.iter().filter(|(s, _, _)| *s == seat).map(|(_, p, _)| *p).collect();
    let pending: Vec<PersonId> = w.gov.confirmations.iter().filter(|c| c.seat == seat).map(|c| c.nominee).collect();
    volunteers(w, seat, SHORTLIST, &|w, p| {
        !rejected.contains(&p) && !pending.contains(&p) && !is_played(w, p) && !sits(w, seat, Actor::Person(p)) && may_hold(w, seat, p)
            && match seat { SeatRef::Body(b) => in_constituency(w, p, b, g, district), SeatRef::Office(_) => true }
    })
}

/// Install someone chosen otherwise than by election, into an office or one place of a body group.
/// Whoever scores best of those who may hold a seat and do not sit in it, with their score.
fn best_on_merit(w: &World, seat: SeatRef, g: u8, district: Option<JurId>, score: &str) -> Option<(PersonId, f32)> {
    let mut best: Option<(PersonId, f32)> = None;
    for p in w.persons.iter().map(|p| p.id) {
        if !may_hold(w, seat, p) || sits(w, seat, Actor::Person(p)) { continue; }
        if let SeatRef::Body(b) = seat { if !in_constituency(w, p, b, g, district) { continue; } }
        let s = scope::person_num(w, score, p, f32::NEG_INFINITY);
        if s.is_finite() && best.is_none_or(|(_, b)| s > b) { best = Some((p, s)); }
    }
    best
}

fn install(w: &mut World, seat: SeatRef, g: u8, district: Option<JurId>, p: PersonId, how: &str) {
    match seat {
        SeatRef::Office(o) => super::seat(w, o, Some(Actor::Person(p)), how),
        SeatRef::Body(b) => {
            let term = w.polity.body(b).def.term_days;
            let day = w.day();
            let s = Seat { member: Actor::Person(p), group: g, district, class: 0, party: w.person(p).civic.party, since_day: day, term_ends: if term > 0 { Some(day + term as i32) } else { None } };
            if add_seat(w, b, s, how) {
                let (who, title) = (w.person(p).full_name(), seat_title(w, seat, district));
                w.chronicle_about("politics", format!("{who} took a seat on {title} ({how})."), vec![p], None);
            }
        }
    }
}

/// A nominee is put in, or (with consent required) put before the consenting body at its next sitting.
fn nominate_for(w: &mut World, seat: SeatRef, g: u8, district: Option<JurId>, p: PersonId, by: &str, consent: &Option<(String, f32)>) -> Fill {
    let jur = seat_jur(w, seat).unwrap_or(w.polity.town);
    match consent {
        Some((name, share)) => {
            let Some(body) = w.polity.body_by_name(jur, name) else { install(w, seat, g, district, p, &format!("appointed by the {by}")); return Fill::Done };
            let day = super::procedure::next_sitting(w, body, w.day());
            let title = seat_title(w, seat, district);
            let bname = w.polity.body(body).def.name.clone();
            w.chronicle_about("politics", format!("The {by} names {} for {title}; the {bname} takes it up on day {day}.", w.person(p).full_name()), vec![p], None);
            w.gov.confirmations.push(Confirmation { seat, group: g, nominee: p, body, share: *share, by: by.to_string(), day });
            Fill::Wait
        }
        None => { install(w, seat, g, district, p, &format!("appointed by the {by}")); Fill::Done }
    }
}

/// Fill by appointment: the holder of an office with the appoint power names someone (the player is asked), or a
/// body votes on whom to name. With consent, the choice waits on the consenting body.
fn appoint(w: &mut World, seat: SeatRef, g: u8, district: Option<JurId>, appointer: &str, consent: &Option<(String, f32)>) -> Fill {
    let jur = seat_jur(w, seat).unwrap_or(w.polity.town);
    if w.gov.confirmations.iter().any(|c| c.seat == seat) || w.gov.appointments.iter().any(|a| a.seat == seat) { return Fill::Wait; }
    if let Some(aid) = w.polity.office_by_name(jur, appointer) {
        let o = w.polity.office(aid).clone();
        if !o.def.powers.contains(&Power::Appoint) { return Fill::Wait; }
        match o.holder {
            None => Fill::Wait,
            Some(a) if a == w.polity.player_actor() || a == Actor::Player => {
                let day = w.day();
                w.gov.appointments.push(PendingAppointment { seat, by: o.def.name.clone(), since_day: day });
                Fill::Wait
            }
            Some(Actor::Person(ch)) => {
                // A post a coalition has shared out is filled from the bloc it fell to.
                let pool = match super::coalition::post_pool(w, seat) {
                    Some(p) => {
                        // (Not the one who has just given it up; and only those willing to serve.)
                        let last = w.gov.last_holders.iter().rev().find(|(s, _)| SeatRef::Office(*s) == seat).map(|(_, a)| *a);
                        let mut out = Vec::new();
                        for c in p { if Some(Actor::Person(c)) != last && super::stands(w, c, seat) { out.push(c); if out.len() >= SHORTLIST { break; } } }
                        out
                    }
                    None => willing(w, seat, g, district),
                };
                match choose(w, ch, &pool, seat) { Some(pick) => nominate_for(w, seat, g, district, pick, &o.def.name, consent), None => Fill::Nobody }
            }
            Some(Actor::Player) => Fill::Wait,
        }
    } else if let Some(bid) = w.polity.body_by_name(jur, appointer) {
        if w.polity.body(bid).seats.is_empty() { return Fill::Wait; }
        let pool = willing(w, seat, g, district);
        let name = w.polity.body(bid).def.name.clone();
        match body_choice(w, bid, &pool, seat) { Some(pick) => nominate_for(w, seat, g, district, pick, &name, consent), None => Fill::Nobody }
    } else {
        Fill::Wait
    }
}

/// The eldest living child of `p`, failing that a grandchild, a sibling or their child, a spouse or parent, who may hold the seat.
pub(super) fn heir(w: &World, p: PersonId, seat: SeatRef) -> Option<PersonId> {
    line(w, p, &|c| may_hold(w, seat, c) && !sits(w, seat, Actor::Person(c)))
}

/// The first in the line of `p` (as `heir`) for whom `fits` holds.
fn line(w: &World, p: PersonId, fits: &dyn Fn(PersonId) -> bool) -> Option<PersonId> {
    let per = w.person(p);
    let ok = |c: &PersonId| *c != p && fits(*c);
    let by_age = |v: &mut Vec<PersonId>| { v.sort_by_key(|c| (w.person(*c).birth_day, c.0)); v.dedup(); };
    let mut kids = per.children.clone();
    by_age(&mut kids);
    if let Some(c) = kids.iter().copied().find(ok) { return Some(c); }
    for k in &kids { let mut g = w.person(*k).children.clone(); by_age(&mut g); if let Some(c) = g.into_iter().find(ok) { return Some(c); } }
    let mut sibs: Vec<PersonId> = [per.mother, per.father].iter().flatten().flat_map(|par| w.person(*par).children.clone()).collect();
    by_age(&mut sibs);
    if let Some(c) = sibs.iter().copied().find(ok) { return Some(c); }
    for s in &sibs { let mut g = w.person(*s).children.clone(); by_age(&mut g); if let Some(c) = g.into_iter().find(ok) { return Some(c); } }
    [per.spouse, per.mother, per.father].into_iter().flatten().find(ok)
}

/// Sell the seat: those for whom it is worth having (`politics::office_worth`) bid what it is worth to them over a
/// while, as far as their purse allows; the highest bidder pays just over the runner-up, into the treasury.
fn auction(w: &mut World, seat: SeatRef, g: u8, district: Option<JurId>) -> Fill {
    let jur = seat_jur(w, seat).unwrap_or(w.polity.town);
    let pool = willing(w, seat, g, district);
    let mut bids: Vec<(PersonId, f32)> = pool.into_iter().filter_map(|p| {
        let value = super::worth(w, p, seat).max(0.0) * decide::daily_scale(w, p) * 28.0;
        let bid = value.min(w.hh_of(p).money.max(0.0) * 0.8);
        (bid >= 1.0).then_some((p, bid))
    }).collect();
    bids.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    let Some((winner, top)) = bids.first().copied() else { return Fill::Nobody };
    let price = bids.get(1).map(|(_, b)| b + 1.0).unwrap_or(1.0).min(top).max(1.0);
    let hh = w.person(winner).household;
    let paid = law::treasury_collect(w, jur, Owner::Household(hh), price, None);
    install(w, seat, g, district, winner, &format!("bought at auction for {}", num(paid)));
    Fill::Done
}

/// One way of filling a seat (an office, or one place in a body group), other than by election.
fn fill_one(w: &mut World, seat: SeatRef, g: u8, district: Option<JurId>, sel: &Selection, prev: Option<Actor>) -> Fill {
    match sel {
        Selection::Lottery { pool } => {
            // Bounded by the people: once, when a seat falls to be filled.
            let c: Vec<PersonId> = w.persons.iter().map(|p| p.id).filter(|p| may_hold(w, seat, *p) && !sits(w, seat, Actor::Person(*p)) && holds(w, pool, *p) && match seat { SeatRef::Body(b) => in_constituency(w, *p, b, g, district), _ => true }).collect();
            if c.is_empty() { return Fill::Nobody; }
            let pick = c[w.rng.index(c.len())];
            install(w, seat, g, district, pick, "drawn by lot");
            Fill::Done
        }
        Selection::Heredity => match seat {
            SeatRef::Office(o) if !w.polity.office(o).def.regent.trim().is_empty() || w.gov.regencies.iter().any(|(x, _)| *x == o) => succeed(w, o, prev),
            _ => match prev {
                Some(Actor::Person(p)) => match heir(w, p, seat) { Some(h) => { install(w, seat, g, district, h, "by inheritance"); Fill::Done } None => Fill::Nobody },
                _ => Fill::Nobody,
            },
        },
        Selection::Merit { score } => match best_on_merit(w, seat, g, district, score) { Some((p, _)) => { install(w, seat, g, district, p, "on merit"); Fill::Done } None => Fill::Nobody },
        Selection::Appointment { appointer, consent } => appoint(w, seat, g, district, appointer, consent),
        Selection::Indirect { college: College::Body { name } } => appoint(w, seat, g, district, name, &None),
        Selection::Cooptation => {
            let pool = willing(w, seat, g, district);
            match seat {
                SeatRef::Office(_) => match prev {
                    Some(Actor::Person(p)) if alive_here(w, p) && !is_played(w, p) => match choose(w, p, &pool, seat) { Some(pick) => { install(w, seat, g, district, pick, "named by their predecessor"); Fill::Done } None => Fill::Nobody },
                    Some(a) if a == w.polity.player_actor() => { let day = w.day(); w.gov.appointments.push(PendingAppointment { seat, by: "outgoing holder".into(), since_day: day }); Fill::Wait }
                    _ => Fill::Nobody,
                },
                SeatRef::Body(b) => {
                    if w.polity.body(b).seats.is_empty() {
                        // Nobody sits yet to do the choosing: the first is drawn by lot from the willing.
                        if pool.is_empty() { return Fill::Nobody; }
                        let pick = pool[w.rng.index(pool.len())];
                        install(w, seat, g, district, pick, "drawn by lot to begin it");
                        Fill::Done
                    } else {
                        match body_choice(w, b, &pool, seat) { Some(pick) => { install(w, seat, g, district, pick, "chosen by the sitting members"); Fill::Done } None => Fill::Nobody }
                    }
                }
            }
        }
        Selection::Auction => auction(w, seat, g, district),
        // A government is formed: the holder (if any) governs on meanwhile.
        Selection::Investiture { .. } => match seat { SeatRef::Office(o) => { super::coalition::begin(w, o); Fill::Wait } SeatRef::Body(_) => Fill::Nobody },
        Selection::Fixed | Selection::Force | Selection::Election { .. } | Selection::Indirect { .. } => Fill::Wait,
    }
}

// ------------------------------------------------------------ regency

/// May `c` be heir to a hereditary office, though a child? As `may_hold`, age apart: a child heir must meet the
/// office's eligibility as a child can (the default `is_adult` is read as met).
fn heir_eligible(w: &World, seat: SeatRef, c: PersonId) -> bool {
    if !alive_here(w, c) || sits(w, seat, Actor::Person(c)) { return false; }
    if w.is_adult(c) { return may_hold(w, seat, c); }
    let e = eligibility(w, seat);
    e.trim() == "is_adult" || holds(w, &e, c)
}

/// Who acts for a child heir: their nearest grown kin, or the holder of the office the rule names.
/// `left`: the holder whose leaving opened the succession (an abdicated or deposed monarch does not rule on as
/// regent).
fn regent_for(w: &World, rule: &str, heir: PersonId, seat: SeatRef, left: Option<PersonId>) -> Option<PersonId> {
    // (A regent already in the seat may go on as regent.)
    let grown = |c: &PersonId| adult_here(w, *c) && Some(*c) != left;
    if rule.eq_ignore_ascii_case("kin") {
        let h = w.person(heir);
        let parents: Vec<PersonId> = [h.mother, h.father].into_iter().flatten().collect();
        let mut sibs: Vec<PersonId> = parents.iter().flat_map(|par| w.person(*par).children.clone()).filter(|c| *c != heir).collect();
        sibs.sort_by_key(|c| (w.person(*c).birth_day, c.0));
        sibs.dedup();
        let grand: Vec<PersonId> = parents.iter().flat_map(|par| { let x = w.person(*par); [x.mother, x.father] }).flatten().collect();
        return parents.into_iter().chain(sibs).chain(grand).find(grown);
    }
    let jur = seat_jur(w, seat).unwrap_or(w.polity.town);
    match w.polity.office_by_name(jur, rule).and_then(|o| w.polity.office(o).holder) { Some(Actor::Person(p)) if grown(&p) => Some(p), _ => None }
}

/// A hereditary office with a regency rule falls to be filled: the heir takes it if grown; a child heir has it held
/// for them by a regent until they come of age.
fn succeed(w: &mut World, o: OfficeId, prev: Option<Actor>) -> Fill {
    let seat = SeatRef::Office(o);
    let rule = w.polity.office(o).def.regent.trim().to_string();
    // The line runs from the heir a regency waits for (if they have died, from them to the next), else from the
    // last holder.
    let waited = w.gov.regencies.iter().find(|(x, _)| *x == o).map(|(_, h)| *h);
    let heir = match waited {
        Some(h) if heir_eligible(w, seat, h) => Some(h),
        Some(h) => line(w, h, &|c| heir_eligible(w, seat, c)),
        None => match prev { Some(Actor::Person(p)) => line(w, p, &|c| heir_eligible(w, seat, c)), _ => None },
    };
    w.gov.regencies.retain(|(x, _)| *x != o);
    let Some(h) = heir else { return Fill::Nobody };
    if w.is_adult(h) {
        install(w, seat, 0, None, h, if waited == Some(h) { "on coming of age" } else { "by inheritance" });
        return Fill::Done;
    }
    let left = match (waited, prev) { (None, Some(Actor::Person(p))) => Some(p), _ => None };
    let Some(r) = regent_for(w, &rule, h, seat, left) else { return Fill::Nobody };
    w.gov.regencies.push((o, h));
    let child = w.person(h).full_name();
    install(w, seat, 0, None, r, &format!("as regent for {child}, the heir"));
    Fill::Done
}

/// Each morning: a child heir who has come of age takes the office from their regent; one who has died or left
/// passes the line on (the regent stays while the next heir is a child too).
fn regencies(w: &mut World) {
    let due: Vec<(OfficeId, PersonId)> = w.gov.regencies.clone();
    for (o, h) in due {
        let seat = SeatRef::Office(o);
        if w.polity.offices.get(o.ix()).is_none_or(|x| x.abolished || !matches!(x.def.selection, Selection::Heredity)) { w.gov.regencies.retain(|(x, _)| *x != o); continue; }
        if heir_eligible(w, seat, h) && !w.is_adult(h) { continue; }
        // Grown (or gone): the line is settled again.
        let held = w.polity.office(o).holder;
        match held {
            Some(Actor::Person(_)) => { if succeed(w, o, held) == Fill::Nobody { w.gov.regencies.retain(|(x, _)| *x != o); } }
            _ => {}
        }
    }
}

/// A body has been returned whole at an election: the offices whose term runs with it (`OfficeDef::serves_with`)
/// fall to be filled afresh at the next morning's review.
fn renew_with(w: &mut World, b: BodyId) {
    let name = w.polity.body(b).def.name.clone();
    let day = w.day();
    for i in 0..w.polity.offices.len() {
        let o = &w.polity.offices[i];
        // (An office filled by investiture serves with the body that invests it.)
        let with = match &o.def.selection { Selection::Investiture { body, .. } => body.trim().to_string(), _ => o.def.serves_with.trim().to_string() };
        if o.abolished || with.is_empty() || !with.eq_ignore_ascii_case(name.trim()) { continue; }
        if w.polity.body_by_name(o.jur, &with) != Some(b) { continue; }
        w.polity.offices[i].term_ends = Some(day);
    }
}

/// Fill a vacant office (or one whose term is up) by its rule. The holder stays unless someone is put in their place.
fn fill_office(w: &mut World, id: OfficeId) -> Fill {
    let seat = SeatRef::Office(id);
    let sel = w.polity.office(id).def.selection.clone();
    let prev = w.polity.office(id).holder.or(w.gov.last_holders.iter().rev().find(|(o, _)| *o == id).map(|(_, a)| *a));
    fill_one(w, seat, 0, None, &sel, prev)
}

/// Fill the empty places of a body group chosen otherwise than by election.
fn fill_group(w: &mut World, body: BodyId, g: u8) {
    let seat = SeatRef::Body(body);
    let Some(group) = group_of(w, body, g) else { return };
    if matches!(group.selection, Selection::Fixed | Selection::Force | Selection::Heredity) { return; }
    for c in constituencies(w, body, g) {
        // Bounded by the constituency's seats.
        for _ in 0..c.seats {
            let have = w.polity.body(body).seats.iter().filter(|s| s.group == g && s.district == c.district).count() as u32;
            if have >= c.seats { break; }
            match fill_one(w, seat, g, c.district, &group.selection, None) {
                Fill::Done => continue,
                Fill::Wait => return,
                Fill::Nobody => { set_retry(w, seat, g); return; }
            }
        }
    }
}

/// Fill a new or vacant office by its rule at once, or set the filling in motion.
pub(super) fn fill_office_now(w: &mut World, id: OfficeId) {
    let o = w.polity.office(id);
    if o.abolished || o.holder.is_some() { return; }
    let seat = SeatRef::Office(id);
    match o.def.selection {
        Selection::Fixed | Selection::Force => {}
        Selection::Election { .. } | Selection::Indirect { .. } => { if !pending(w, seat, 0) { let d = w.day() + NOMINATION_DAYS; call_office(w, id, d); } }
        _ => { if fill_office(w, id) == Fill::Nobody { set_retry(w, seat, 0); let t = seat_title(w, seat, None); w.chronicle("politics", format!("Nobody could be found to be {t}; the place stands empty.")); } }
    }
}

// ------------------------------------------------------------ consent

/// Nominees whose consenting body sits today are voted on: each member for, against, or (indifferent) neither, by
/// their rating of the nominee.
fn confirmations(w: &mut World) {
    let day = w.day();
    let due: Vec<Confirmation> = w.gov.confirmations.iter().filter(|c| c.day <= day).cloned().collect();
    for c in due {
        if !seat_exists(w, c.seat) || w.polity.bodies.get(c.body.ix()).is_none_or(|b| b.abolished) { w.gov.confirmations.retain(|x| x != &c); continue; }
        if !super::procedure::sits_today(w, c.body) {
            let next = super::procedure::next_sitting(w, c.body, day);
            if let Some(x) = w.gov.confirmations.iter_mut().find(|x| **x == c) { x.day = next; }
            continue;
        }
        w.gov.confirmations.retain(|x| x != &c);
        let (mut yes, mut no) = (0.0, 0.0);
        let members: Vec<PersonId> = w.polity.body(c.body).members().filter_map(|a| match a { Actor::Person(p) if alive_here(w, p) => Some(p), _ => None }).collect();
        for m in members {
            let r = super::rates(w, m, c.nominee, false);
            if r > INDIFFERENT { yes += 1.0; } else if r < -INDIFFERENT { no += 1.0; }
        }
        let bname = w.polity.body(c.body).def.name.clone();
        let who = w.person(c.nominee).full_name();
        let title = seat_title(w, c.seat, None);
        if yes + no > 0.0 && super::procedure::carries(yes, no, c.share) && may_hold(w, c.seat, c.nominee) {
            w.chronicle_about("politics", format!("The {bname} consents, {} to {}, to {who} for {title}.", num(yes), num(no)), vec![c.nominee], None);
            install(w, c.seat, c.group, None, c.nominee, &format!("appointed by the {} with the consent of the {bname}", c.by));
        } else {
            w.chronicle_about("politics", format!("The {bname} refuses its consent, {} to {}, to {who} for {title}.", num(yes), num(no)), vec![c.nominee], None);
            w.gov.rejected.push((c.seat, c.nominee, day));
        }
    }
}

// ------------------------------------------------------------ the player

pub(super) fn player_appoint(w: &mut World, seat: SeatRef, whom: PersonId) -> Result<(), String> {
    let Some(ix) = w.gov.appointments.iter().position(|a| a.seat == seat) else { return Err("that seat is not waiting on you".into()) };
    if !seat_exists(w, seat) { w.gov.appointments.remove(ix); return Err("that seat no longer exists".into()); }
    if whom.ix() >= w.persons.len() { return Err("there is no such person".into()); }
    if !may_hold(w, seat, whom) { return Err(format!("{} may not hold that seat", w.person(whom).full_name())); }
    if sits(w, seat, Actor::Person(whom)) { return Err("they already sit there".into()); }
    let by = w.gov.appointments[ix].by.clone();
    w.gov.appointments.remove(ix);
    let (g, district, consent) = match seat {
        SeatRef::Office(o) => (0, None, match &w.polity.office(o).def.selection { Selection::Appointment { consent, .. } => consent.clone(), _ => None }),
        SeatRef::Body(b) => {
            let groups = w.polity.body(b).def.seat_groups();
            let mut found = (0u8, None, None);
            for (gi, gr) in groups.iter().enumerate() {
                let g = gi as u8;
                if let Some(c) = constituencies(w, b, g).into_iter().find(|c| w.polity.body(b).seats.iter().filter(|s| s.group == g && s.district == c.district).count() < c.seats as usize) {
                    let consent = match &gr.selection { Selection::Appointment { consent, .. } => consent.clone(), _ => None };
                    found = (g, c.district, consent);
                    break;
                }
            }
            found
        }
    };
    nominate_for(w, seat, g, district, whom, &by, &consent);
    Ok(())
}

// ------------------------------------------------------------ force

/// Each commander of armed hands (the holder of the office a watch answers to), with the hands.
fn followings(w: &World) -> Vec<(Actor, Vec<PersonId>)> {
    let mut out: Vec<(Actor, Vec<PersonId>)> = Vec::new();
    for s in w.polity.squads.iter().filter(|s| !s.disbanded && !s.def.commander.trim().is_empty()) {
        let Some(oid) = w.polity.office_by_name(s.jur, &s.def.commander) else { continue };
        let Some(holder) = w.polity.office(oid).holder else { continue };
        let Some(firm) = w.firms.get(s.firm.ix()) else { continue };
        let men: Vec<PersonId> = firm.staff.iter().copied().filter(|p| alive_here(w, *p) && w.person(*p).jailed_until.is_none()).collect();
        match out.iter_mut().find(|(a, _)| *a == holder) {
            Some(e) => { for m in men { if !e.1.contains(&m) { e.1.push(m); } } }
            None => out.push((holder, men)),
        }
    }
    out
}

/// Offices held by force change hands when the commander of the strongest armed following finds the office worth
/// taking (`politics::office_worth` against the danger) and enough of their hands would follow them against
/// whoever holds it (`follows`).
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
        let mut best: Option<(PersonId, Vec<PersonId>, f32)> = None;
        for (a, men) in &groups {
            let Actor::Person(c) = a else { continue };
            if Some(*a) == o.holder || !may_hold(w, SeatRef::Office(id), *c) { continue; }
            let f = force(w, men);
            if f > 0.0 && best.as_ref().is_none_or(|(_, _, b)| f > *b) { best = Some((*c, men.clone(), f)); }
        }
        let Some((chief, men, all)) = best else { continue };
        if is_played(w, chief) && w.polity.player.overrides.rebel != Some(true) { continue; }
        let with: Vec<PersonId> = men.iter().copied().filter(|m| super::follows(w, *m, chief)).collect();
        let mine = force(w, &with);
        if mine < 0.5 * all { continue; }
        let defenders: Vec<PersonId> = match o.holder {
            Some(h) => groups.iter().filter(|(a, _)| *a == h).flat_map(|(_, m)| m.iter().copied()).filter(|m| !men.contains(m)).filter(|m| match h { Actor::Person(hp) => super::follows(w, *m, hp), Actor::Player => true }).collect(),
            None => Vec::new(),
        };
        if mine <= force(w, &defenders) * 1.2 { continue; }
        let worth = super::worth(w, chief, SeatRef::Office(id));
        let danger = 0.1 + 0.3 * (1.0 - w.person(chief).prefs[Pref::Risk]);
        if !is_played(w, chief) && worth <= if o.holder.is_some() { danger } else { 0.0 } { continue; }
        let against = o.holder.map(|h| format!(" from {}", actor_name(w, h))).unwrap_or_default();
        let mut persons = vec![chief];
        if let Some(h) = o.holder { persons.extend(actor_persons(h)); }
        let who = w.person(chief).full_name();
        w.chronicle_about("unrest", format!("{who} marched with {} armed followers and took the office of {}{against}.", with.len(), o.def.name), persons, None);
        super::seat(w, id, Some(Actor::Person(chief)), "seized by force");
    }
}
