//! Parties: founded, joined, left and ordered by self-interest.
//!
//! A party has no creed in code. It is its members, and what a person makes of it is what they make of them: how
//! closely the members see the statutes as they do (`alignment`), how they regard its leader, and what it does for
//! their chances of a seat - where seats are filled by lists, a place high on a list that wins seats is a seat - less
//! the bother of belonging. Someone who would like a seat, finds no party worth joining and sees others who think as
//! they do may found one. Lists are ordered by the regard of the members for one another.
use super::voters::hash2;
use super::*;
use crate::decide;
use crate::polity::Actor;
use crate::statute::*;
use std::cmp::Ordering;

/// People who reconsider their party in a week.
const ASKED: u64 = 24;
/// What a party must be worth to someone beyond the one they are in before they change.
const STICK: f32 = 0.08;
/// Members looked at when judging a party.
const LOOKED_AT: usize = 6;

/// Bodies whose seats are filled by party lists.
fn list_bodies(w: &World) -> Vec<BodyId> {
    w.polity.bodies.iter().filter(|b| !b.abolished && b.def.seat_groups().iter().any(|g| matches!(&g.selection, Selection::Election { method, .. } if method.is_list()))).map(|b| b.id).collect()
}
/// Are any seats filled by election at all?
fn elections(w: &World) -> bool {
    w.polity.bodies.iter().any(|b| !b.abolished && b.def.seat_groups().iter().any(|g| matches!(g.selection, Selection::Election { .. })))
        || w.polity.offices.iter().any(|o| !o.abolished && matches!(o.def.selection, Selection::Election { .. }))
}

/// What belonging to a party is worth to a person (0 = as good as belonging to none).
pub fn party_worth(w: &World, p: PersonId, id: PartyId) -> f32 {
    let Some(party) = w.polity.party(id).filter(|x| !x.dissolved && !x.members.is_empty()) else { return f32::NEG_INFINITY };
    let pr = w.person(p).prefs;
    let others: Vec<PersonId> = party.order.iter().chain(party.members.iter()).copied().filter(|m| *m != p).take(LOOKED_AT).collect();
    let kin = if others.is_empty() { 0.0 } else { others.iter().map(|m| super::voters::alignment(w, p, *m)).sum::<f32>() / others.len() as f32 };
    let leader = party.leader.filter(|l| *l != p).map(|l| decide::regard(w, p, l)).unwrap_or(0.0);
    // A place on a list: the seats the party holds, against how far down they would stand.
    let mut seat = 0.0;
    for b in list_bodies(w) {
        let body = w.polity.body(b);
        let won = (body.share_of(id) * body.def.total_seats() as f32).round();
        let place = party.order.iter().position(|m| *m == p).unwrap_or(party.order.len()) as f32;
        let chance = if place < won { 0.9 } else { (won + 1.0 - place).clamp(0.0, 1.0) * 0.4 };
        seat += chance * (pr[Pref::Esteem] * 0.35 + 0.1);
    }
    let crowd = (party.members.len() as f32).ln_1p() * 0.02 * pr[Pref::Sociability];
    0.3 * kin + 0.3 * leader + seat + crowd - 0.05 - 0.1 * pr[Pref::Leisure]
}

/// What founding a party would be worth to a person: a seat to lead a list toward, if seats are elected; nothing if
/// they would lead it alone.
fn founding_worth(w: &World, p: PersonId) -> f32 {
    if !elections(w) { return f32::NEG_INFINITY; }
    let pr = w.person(p).prefs;
    let friends = w.person(p).friends.iter().filter(|f| f.affinity > 0.3 && w.persons.get(f.id.ix()).is_some_and(|x| x.present && x.civic.party.is_none())).count() as f32;
    if friends < 2.0 { return f32::NEG_INFINITY; }
    pr[Pref::Esteem] * 0.4 + 0.1 * pr[Pref::Autonomy] + 0.03 * friends.min(6.0) - 0.3 - 0.2 * pr[Pref::Leisure]
}

fn name_for(w: &World, founder: PersonId) -> String {
    let base = format!("{} League", w.person(founder).surname);
    if w.polity.party_by_name(&base).is_none() { return base; }
    (2..100).map(|n| format!("{base} {n}")).find(|n| w.polity.party_by_name(n).is_none()).unwrap_or(base)
}

fn may(w: &mut World, p: PersonId, action: Action) -> bool {
    let place = w.person(p).loc;
    crate::law::attempt(w, p, &Act::new(action, place, 0.0)).proceeds()
}

/// Weekly: a few people reconsider their party, and the lists are ordered.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    if day - w.politics.party_day < DAYS_PER_WEEK as i32 && w.politics.party_day != 0 { return; }
    w.politics.party_day = day.max(1);
    let n = w.persons.len();
    if n == 0 { return; }
    let live: Vec<PartyId> = w.polity.parties.iter().filter(|x| !x.dissolved && !x.members.is_empty()).map(|x| x.id).collect();
    let adults = w.stats.adults.max(1) as usize;
    for i in 0..ASKED {
        let p = PersonId((hash2(day as u64 ^ 0x9A27, i) % n as u64) as u32);
        let per = w.person(p);
        if !per.present || !w.is_adult(p) || per.jailed_until.is_some() || w.polity.player.possessing == Some(p) { continue; }
        let current = per.civic.party;
        let now = current.map(|c| party_worth(w, p, c)).unwrap_or(0.0);
        let best = live.iter().copied().filter(|x| Some(*x) != current).map(|x| (x, party_worth(w, p, x))).max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal));
        if let Some((x, v)) = best.filter(|(_, v)| *v > now.max(0.0) + STICK) {
            if may(w, p, Action::JoinParty) {
                super::super::join_party(w, p, Some(x));
                w.politics.tally.joined += 1;
                let name = w.polity.party(x).map(|x| x.name.clone()).unwrap_or_default();
                w.note(p, "politics", format!("I joined the {name}."));
            }
            let _ = v;
            continue;
        }
        if current.is_some() && now < -STICK {
            super::super::join_party(w, p, None);
            w.politics.tally.left += 1;
            continue;
        }
        if current.is_none() && live.len() < (adults / 25).max(2) && founding_worth(w, p) > best.map(|b| b.1).unwrap_or(0.0).max(0.0) && may(w, p, Action::FoundParty) {
            let name = name_for(w, p);
            let id = super::super::found_party(w, p, &name);
            w.politics.tally.parties_founded += 1;
            w.chronicle_about("politics", format!("{} has founded the {name}.", w.person(p).full_name()), vec![p], None);
            // Their friends hear of it first.
            let friends: Vec<PersonId> = w.person(p).friends.iter().filter(|f| f.affinity > 0.3).map(|f| f.id).take(8).collect();
            for f in friends {
                let ok = w.persons.get(f.ix()).is_some_and(|x| x.present && x.civic.party.is_none() && x.jailed_until.is_none()) && w.is_adult(f) && w.polity.player.possessing != Some(f);
                if ok && party_worth(w, f, id) > STICK && may(w, f, Action::JoinParty) {
                    super::super::join_party(w, f, Some(id));
                    w.politics.tally.joined += 1;
                }
            }
        }
    }
    order_lists(w);
}

/// Each party's list: the members in the order of the regard the others hold them in, the leader first.
fn order_lists(w: &mut World) {
    for i in 0..w.polity.parties.len() {
        let party = &w.polity.parties[i];
        if party.dissolved || party.members.len() < 2 { continue; }
        let members = party.members.clone();
        let judges: Vec<PersonId> = members.iter().copied().take(12).collect();
        let mut scored: Vec<(PersonId, f32)> = members.iter().map(|m| (*m, judges.iter().filter(|j| *j != m).map(|j| decide::regard(w, *j, *m)).sum::<f32>())).collect();
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
        let leader = scored.first().map(|(p, _)| *p);
        let x = &mut w.polity.parties[i];
        x.order = scored.into_iter().map(|(p, _)| p).collect();
        if leader.is_some() { x.leader = leader; }
    }
    let _ = Actor::Player;
}
