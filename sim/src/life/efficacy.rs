//! Efficacy: trust in the government grows when something a person did helped bring about a change in the law
//! that they find good, and as far as they find it good. Not for voting as such, nor for any manner of making law
//! (decree, council, vote of the people): what counts is that their own part - a ballot, a vote in a body or an
//! assent, a signature, a bill they drafted, a day in the square, a rising, a vote that seated those who made it -
//! went toward a change that came about and that they think well of. Their part is what `gov` remembered of it
//! (`gov::Civic::acts`); their view is their own opinion of the change as it takes effect (for a repeal, the
//! reverse of their view of what was struck).
//!
//! The other way about is felt too, but less: having worked for a change that turns out badly, or against one
//! that came about anyway and that they still think ill of, lowers trust a little (`LET_DOWN` of the full weight).
use crate::gov::{ActKind, SeatRef};
use crate::polity::Actor;
use crate::types::*;

/// What one part in a change that a person finds wholly good adds to their trust.
fn weight(kind: ActKind) -> f32 {
    match kind {
        ActKind::Drafted => 0.08,
        ActKind::Member => 0.06,
        ActKind::Rose => 0.06,
        ActKind::Ballot => 0.04,
        ActKind::Protested => 0.04,
        ActKind::Signed => 0.03,
        // One ballot among many, for those who then made the law.
        ActKind::Elected => 0.015,
    }
}
/// How much of a part's weight a disappointment, or a defeat, carries.
const LET_DOWN: f32 = 0.3;
/// The most one change can move one person's trust.
const MOST: f32 = 0.1;

/// What a part in a change that came about does to trust, by whether they were for it and their view of it now.
fn effect(for_it: bool, view: f32) -> f32 {
    let v = view.clamp(-1.0, 1.0);
    if for_it { if v >= 0.0 { v } else { LET_DOWN * v } } else { -LET_DOWN * (-v).max(0.0) }
}

/// The seats whose holders made a change: offices and bodies with someone now in them who drafted it, voted for it
/// or assented to it.
fn makers(w: &World, sid: StatuteId, repeal: bool) -> Vec<SeatRef> {
    let made = |a: Actor| match a {
        Actor::Person(p) => w.persons.get(p.ix()).is_some_and(|x| x.civic.acts.iter().any(|c| c.for_it && c.sid == sid && c.repeal == repeal && matches!(c.kind, ActKind::Member | ActKind::Drafted))),
        Actor::Player => false,
    };
    let mut seats: Vec<SeatRef> = w.polity.offices.iter().filter(|o| !o.abolished && o.holder.is_some_and(made)).map(|o| SeatRef::Office(o.id)).collect();
    seats.extend(w.polity.bodies.iter().filter(|b| !b.abolished && b.members().any(made)).map(|b| SeatRef::Body(b.id)));
    seats
}

/// How long a seat filled at an election is held (a term of none: for as long as it is held).
fn term(w: &World, seat: SeatRef) -> i32 {
    let days = match seat {
        SeatRef::Office(o) => w.polity.offices.get(o.ix()).map(|x| x.def.term_days).unwrap_or(0),
        SeatRef::Body(b) => w.polity.bodies.get(b.ix()).map(|x| x.def.term_days).unwrap_or(0),
    };
    if days == 0 { i32::MAX } else { days as i32 }
}

/// Night: settle the changes to the law made today and last night (a rising strikes statutes after `life`'s
/// night): with `repeals`, statutes struck (before views of them are let go); otherwise statutes enacted (after
/// first views of them are formed). Each change once. Cheap unless the law changed: then walks those with
/// something on record.
pub fn settle(w: &mut World, repeals: bool) {
    if w.is_fork() { return; }
    let day = w.day();
    w.life.settled.retain(|(_, _, d)| day - *d <= 2);
    let changes: Vec<StatuteId> = w.statutes.iter().filter(|s| {
        let when = if repeals { if s.status == crate::statute::StatuteStatus::Repealed { s.repealed_day } else { None } } else if s.is_active() { s.enacted_day } else { None };
        when.is_some_and(|d| d >= day - 1 && d <= day) && !s.passed_by.contains("founding")
    }).map(|s| s.id).filter(|sid| !w.life.settled.iter().any(|(x, r, _)| x == sid && *r == repeals)).collect();
    for sid in changes {
        w.life.settled.push((sid, repeals, day));
        let seats = makers(w, sid, repeals);
        let made = w.statute(sid).and_then(|s| if repeals { s.repealed_day } else { s.enacted_day }).unwrap_or(day);
        for i in 0..w.persons.len() {
            let p = &w.persons[i];
            if !p.present || p.civic.acts.is_empty() { continue; }
            let Some(op) = p.opinion(sid) else { continue };
            let view = if repeals { -op } else { op };
            let mut delta = 0.0f32;
            // Standing in the square, or rising, for a change that came about and that they think well of: it was
            // not for nothing.
            let mut answered = false;
            for a in &p.civic.acts {
                if a.kind == ActKind::Elected {
                    if a.seat.is_some_and(|s| seats.contains(&s) && a.day <= made && made - a.day < term(w, s).min(crate::gov::ACT_DAYS + 1)) { delta += weight(a.kind) * effect(true, view); }
                } else if a.sid == sid && a.repeal == repeals {
                    delta += weight(a.kind) * effect(a.for_it, view);
                    answered |= matches!(a.kind, ActKind::Protested | ActKind::Rose) && a.for_it && view > 0.0;
                }
            }
            let p = &mut w.persons[i];
            if answered { p.civic.vain = 0.0; }
            // What has been settled is let go; elections stand for the rest of the term.
            p.civic.acts.retain(|a| a.kind == ActKind::Elected || !(a.sid == sid && a.repeal == repeals));
            if delta != 0.0 { p.trust = (p.trust + delta.clamp(-MOST, MOST)).clamp(0.0, 1.0); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gov::note_act;
    use crate::statute::Action;
    use crate::testkit::*;

    fn trust_of(w: &World, p: PersonId) -> f32 { w.person(p).trust }

    #[test]
    fn a_part_in_a_change_one_likes_builds_trust_and_doing_nothing_does_not() {
        let (mut w, t) = tiny_world();
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "a vote of the people");
        for p in [t.tenant, t.idle, t.keeper, t.official, t.owner] { w.person_mut(p).set_opinion(sid, 0.8); w.person_mut(p).trust = 0.5; }
        // The tenant voted for it in a vote of the people; the keeper sits on a body and voted it through; the
        // official voted the keeper in; the owner voted against it (and has come round); the idle did nothing.
        note_act(&mut w, t.tenant, ActKind::Ballot, sid, false, true, None);
        let def = serde_json::from_value(serde_json::json!({"name": "Council", "seats": 3, "selection": {"by": "fixed"}, "term_days": 28})).expect("a body");
        let town = w.polity.town;
        let council = crate::gov::apply_body(&mut w, town, &def, None);
        w.polity.bodies[council.ix()].seats.push(crate::polity::Seat { member: Actor::Person(t.keeper), group: 0, district: None, class: 0, party: None, since_day: 0, term_ends: None });
        note_act(&mut w, t.keeper, ActKind::Member, sid, false, true, None);
        note_act(&mut w, t.official, ActKind::Elected, StatuteId(0), false, true, Some(SeatRef::Body(council)));
        note_act(&mut w, t.owner, ActKind::Ballot, sid, false, false, None);
        settle(&mut w, false);
        assert!((trust_of(&w, t.tenant) - (0.5 + 0.04 * 0.8)).abs() < 1e-5, "{}", trust_of(&w, t.tenant));
        assert!((trust_of(&w, t.keeper) - (0.5 + 0.06 * 0.8)).abs() < 1e-5);
        assert!((trust_of(&w, t.official) - (0.5 + 0.015 * 0.8)).abs() < 1e-5);
        assert_eq!(trust_of(&w, t.owner), 0.5);
        assert_eq!(trust_of(&w, t.idle), 0.5);
        // Settled once: another night over the same change moves nobody, and the parts taken are let go.
        settle(&mut w, false);
        assert!((trust_of(&w, t.tenant) - (0.5 + 0.04 * 0.8)).abs() < 1e-5);
        assert!(w.person(t.tenant).civic.acts.is_empty());
        assert_eq!(w.person(t.official).civic.acts.len(), 1, "an election stands for its term");
    }

    #[test]
    fn a_change_one_worked_for_that_disappoints_or_one_fought_that_came_anyway_costs_a_little() {
        let (mut w, t) = tiny_world();
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "decree");
        for p in [t.tenant, t.idle] { w.person_mut(p).set_opinion(sid, -0.5); w.person_mut(p).trust = 0.5; }
        note_act(&mut w, t.tenant, ActKind::Drafted, sid, false, true, None);
        note_act(&mut w, t.idle, ActKind::Ballot, sid, false, false, None);
        settle(&mut w, false);
        let (drafted, fought) = (0.5 - trust_of(&w, t.tenant), 0.5 - trust_of(&w, t.idle));
        assert!(drafted > 0.0 && drafted < 0.5 * 0.08 * 0.5, "{drafted}");
        assert!(fought > 0.0 && fought < 0.5 * 0.04 * 0.5, "{fought}");
    }

    #[test]
    fn a_protest_whose_statute_is_struck_counts_by_how_much_it_was_hated() {
        let (mut w, t) = tiny_world();
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "decree");
        settle(&mut w, false);
        for p in [t.tenant, t.idle] { w.person_mut(p).set_opinion(sid, -0.9); w.person_mut(p).trust = 0.3; }
        note_act(&mut w, t.tenant, ActKind::Protested, sid, true, true, None);
        crate::law::repeal(&mut w, sid, "uprising");
        settle(&mut w, true);
        assert!((trust_of(&w, t.tenant) - (0.3 + 0.04 * 0.9)).abs() < 1e-5);
        assert_eq!(trust_of(&w, t.idle), 0.3);
    }
}
