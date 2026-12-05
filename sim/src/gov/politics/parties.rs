//! Parties: founded, joined, left, split, merged and ordered by self-interest - and within the law of parties.
//!
//! A party has no creed in code. It is its members, and what a person makes of it is what they make of them: how
//! closely the members see the statutes as they do (`alignment`), how they regard its leader, and what it does for
//! their chances of a seat - where seats are filled by lists, a place high on a list that wins seats is a seat - less
//! the bother of belonging. Someone who would like a seat, finds no party worth joining and sees others who think as
//! they do may found one. Lists are ordered by the regard of the members (or of the party's organ) for one another.
//! Members to whom their party has become worth less than nothing, and who think alike, may leave together and found
//! another (a split); a small party's leader who would be better placed in a larger one whose leader thinks well of
//! them may take it in (a merger).
//!
//! The law may make a party, or charter one (`Clause::Party`: whom it admits, the office that leads it, the body
//! that is its organ), and lay down the law of parties (`Clause::Parties`): registration, bans, a closed list of
//! lawful parties, whether only parties' nominees may stand, and a party whose organ vets every candidate.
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
/// The fewest members a party may split from, the fewest disaffected to leave together, and how alike in mind the
/// followers must be to the one who leads them out.
const SPLIT_FROM: usize = 6;
const SPLIT_BAND: usize = 3;
const SPLIT_KIN: f32 = 0.2;
/// How well the leader of the larger party must think of the smaller's to take their party in (regard, 0..=1).
const MERGE_REGARD: f32 = 0.25;
/// Those who judge for a party (the first of its list, or of its organ).
const JUDGES: usize = 12;

// ------------------------------------------------------------ the law of parties

/// The law of parties in force: every `Clause::Parties` that binds, combined (bans and lists add up, the strictest
/// registration and standing rule hold, the first vetting party named vets).
pub fn party_law(w: &World) -> PartyLaw {
    let mut l = PartyLaw::default();
    let add = |v: &mut Vec<String>, n: &String| if !v.iter().any(|x| x.eq_ignore_ascii_case(n.trim())) { v.push(n.trim().to_string()); };
    for s in w.statutes.iter().filter(|s| s.is_active()) {
        for (i, c) in s.clauses.iter().enumerate() {
            let Clause::Parties(x) = c else { continue };
            if !s.clause_binds(i) { continue; }
            l.min_members = l.min_members.max(x.min_members);
            l.min_days = l.min_days.max(x.min_days);
            for n in &x.ban { add(&mut l.ban, n); }
            for n in &x.only { add(&mut l.only, n); }
            if x.stand == PartyStanding::Parties { l.stand = PartyStanding::Parties; }
            if l.vet.trim().is_empty() { l.vet = x.vet.trim().to_string(); }
        }
    }
    l
}

/// May a party of this name exist?
pub fn lawful(l: &PartyLaw, name: &str) -> bool {
    let n = name.trim();
    !l.ban.iter().any(|b| b.eq_ignore_ascii_case(n)) && (l.only.is_empty() || l.only.iter().any(|o| o.eq_ignore_ascii_case(n)))
}

/// May this party put up candidates and lists? Lawful, and either chartered by law or of the members and age the
/// law asks.
pub fn registered(w: &World, l: &PartyLaw, id: PartyId) -> bool {
    let Some(p) = w.polity.party(id).filter(|p| !p.dissolved) else { return false };
    lawful(l, &p.name) && (p.charter.is_some() || (p.members.len() as u32 >= l.min_members && w.day() - p.founded_day >= l.min_days as i32))
}

/// Does the party's charter admit this person?
pub fn admits(w: &World, id: PartyId, p: PersonId) -> bool {
    match w.polity.party(id).and_then(|x| x.charter.as_ref()) {
        Some(c) if !c.admits.trim().is_empty() => crate::scope::person_bool(w, &c.admits, p, false),
        _ => true,
    }
}

/// Who judges for a party - orders its list, chooses its nominees, vets for it: the members of its organ, if its
/// charter names a body that sits; else its members, the first of its list.
pub fn judges(w: &World, id: PartyId) -> Vec<PersonId> {
    let Some(party) = w.polity.party(id) else { return Vec::new() };
    if let Some(organ) = party.charter.as_ref().map(|c| c.organ.trim()).filter(|o| !o.is_empty()) {
        if let Some(b) = w.polity.body_by_name(w.polity.town, organ) {
            let ms: Vec<PersonId> = w.polity.body(b).members().filter_map(|a| match a { Actor::Person(p) => Some(p), _ => None }).filter(|p| w.persons[p.ix()].present).collect();
            if !ms.is_empty() { return ms; }
        }
    }
    party.order.iter().chain(party.members.iter()).copied().filter(|p| w.persons[p.ix()].present).fold(Vec::new(), |mut v, p| { if !v.contains(&p) { v.push(p); } v }).into_iter().take(JUDGES).collect()
}

/// Does the vetting party (`PartyLaw::vet`) pass this would-be candidate? Its own members pass; anyone else, if its
/// judges on the whole find them of like mind. With no vetting party (or none of that name yet), everyone passes.
pub fn vetted(w: &World, l: &PartyLaw, p: PersonId) -> bool {
    if l.vet.trim().is_empty() { return true; }
    let Some(v) = w.polity.party_by_name(&l.vet) else { return true };
    if w.person(p).civic.party == Some(v) { return true; }
    let js: Vec<PersonId> = judges(w, v).into_iter().filter(|j| *j != p).collect();
    if js.is_empty() { return true; }
    js.iter().map(|j| super::voters::alignment(w, *j, p)).sum::<f32>() / js.len() as f32 > 0.0
}

/// Whose platform a candidate runs on: their party's - that of the member highest on its list who has one - else
/// their own.
pub fn platform_author(w: &World, cand: PersonId) -> PersonId {
    let Some(party) = w.person(cand).civic.party.and_then(|id| w.polity.party(id)).filter(|x| !x.dissolved) else { return cand };
    party.order.iter().copied().find(|m| w.politics.platforms.iter().any(|x| x.person == *m && x.proposal.is_some())).unwrap_or(cand)
}

/// The law makes a party, or charters the party of that name (`Clause::Party`).
pub(crate) fn charter(w: &mut World, sid: StatuteId, def: &PartyDef) {
    let name = def.name.trim().to_string();
    match w.polity.party_by_name(&name) {
        Some(id) => {
            w.polity.parties[id.ix()].charter = Some(def.clone());
            w.chronicle_about("politics", format!("The law gives the {name} a charter."), Vec::new(), Some(sid));
        }
        None => {
            let id = PartyId(w.polity.parties.len() as u32);
            let day = w.day();
            w.polity.parties.push(crate::polity::Party { id, name: name.clone(), founded_day: day, leader: None, members: Vec::new(), order: Vec::new(), dissolved: false, charter: Some(def.clone()), created_by: Some(sid) });
            w.chronicle_about("politics", format!("The {name} is founded by law."), Vec::new(), Some(sid));
        }
    }
    enforce(w);
}

/// A party's charter is struck (its statute repealed): a party the law made is dissolved; one it only chartered
/// goes on without the charter.
pub(crate) fn unchartered(w: &mut World, sid: StatuteId, def: &PartyDef) {
    let Some(id) = w.polity.party_by_name(&def.name) else { return };
    if w.polity.parties[id.ix()].created_by == Some(sid) {
        super::super::dissolve_party(w, id);
        w.chronicle_about("politics", format!("The {}, made by law, is dissolved with its statute.", def.name.trim()), Vec::new(), Some(sid));
    } else if w.polity.parties[id.ix()].charter.as_ref() == Some(def) {
        w.polity.parties[id.ix()].charter = None;
    }
}

/// Hold the parties to the law: dissolve those it does not allow, and put the holder of each party's leading office
/// at its head (enrolling them: the office carries the leadership).
pub(crate) fn enforce(w: &mut World) {
    let l = party_law(w);
    for i in 0..w.polity.parties.len() {
        let x = &w.polity.parties[i];
        if x.dissolved || lawful(&l, &x.name) { continue; }
        let (id, name) = (x.id, x.name.clone());
        super::super::dissolve_party(w, id);
        w.chronicle_about("politics", format!("The {name} is dissolved: the law does not allow it."), Vec::new(), None);
    }
    for i in 0..w.polity.parties.len() {
        let x = &w.polity.parties[i];
        if x.dissolved { continue; }
        let Some(office) = x.charter.as_ref().map(|c| c.leader.trim().to_string()).filter(|o| !o.is_empty()) else { continue };
        let id = x.id;
        let Some(Actor::Person(h)) = w.polity.office_by_name(w.polity.town, &office).and_then(|o| w.polity.office(o).holder) else { continue };
        if !w.persons[h.ix()].present || !w.is_adult(h) { continue; }
        if w.person(h).civic.party != Some(id) {
            if !admits(w, id, h) { continue; }
            super::super::join_party(w, h, Some(id));
        }
        let x = &mut w.polity.parties[i];
        x.leader = Some(h);
        x.order.retain(|m| *m != h);
        x.order.insert(0, h);
    }
}

// ------------------------------------------------------------ belonging

/// Bodies whose seats are filled by party lists.
fn list_bodies(w: &World) -> Vec<BodyId> {
    w.polity.bodies.iter().filter(|b| !b.abolished && b.def.seat_groups().iter().any(|g| matches!(&g.selection, Selection::Election { method, .. } if method.is_list()))).map(|b| b.id).collect()
}
/// Are any seats filled by election at all?
fn elections(w: &World) -> bool {
    w.polity.bodies.iter().any(|b| !b.abolished && b.def.seat_groups().iter().any(|g| matches!(g.selection, Selection::Election { .. })))
        || w.polity.offices.iter().any(|o| !o.abolished && matches!(o.def.selection, Selection::Election { .. }))
}
/// A party one may join: not dissolved, and with members or made by law.
fn open(x: &crate::polity::Party) -> bool { !x.dissolved && (!x.members.is_empty() || x.created_by.is_some()) }

/// What belonging to a party is worth to a person (0 = as good as belonging to none; -inf if it would not have them).
pub fn party_worth(w: &World, p: PersonId, id: PartyId) -> f32 {
    let Some(party) = w.polity.party(id).filter(|x| open(x)) else { return f32::NEG_INFINITY };
    if !admits(w, id, p) { return f32::NEG_INFINITY; }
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

/// One who decides for themselves about parties this week.
fn free(w: &World, p: PersonId) -> bool {
    let per = w.person(p);
    per.present && w.is_adult(p) && per.jailed_until.is_none() && w.polity.player.possessing != Some(p)
}

/// Weekly: the law is enforced, a few people reconsider their party, parties may split or merge, and the lists are
/// ordered.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    if day - w.politics.party_day < DAYS_PER_WEEK as i32 && w.politics.party_day != 0 { return; }
    w.politics.party_day = day.max(1);
    let n = w.persons.len();
    if n == 0 { return; }
    enforce(w);
    let law = party_law(w);
    let live: Vec<PartyId> = w.polity.parties.iter().filter(|x| open(x)).map(|x| x.id).collect();
    let adults = w.stats.adults.max(1) as usize;
    for i in 0..ASKED {
        let p = PersonId((hash2(day as u64 ^ 0x9A27, i) % n as u64) as u32);
        if !free(w, p) { continue; }
        let current = w.person(p).civic.party;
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
        if current.is_none() && law.only.is_empty() && live.len() < (adults / 25).max(2) && founding_worth(w, p) > best.map(|b| b.1).unwrap_or(0.0).max(0.0) && lawful(&law, &name_for(w, p)) && may(w, p, Action::FoundParty) {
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
    split(w, &law);
    merge(w, &law);
    order_lists(w);
}

/// At most one split a week: in a party large enough, the members to whom it is now worth less than nothing, if
/// enough of them think like the one among them the rest regard most, leave with them and found a party of their
/// own. (Where the law allows only named parties, nobody founds one.)
fn split(w: &mut World, law: &PartyLaw) {
    if !law.only.is_empty() { return; }
    for i in 0..w.polity.parties.len() {
        let x = &w.polity.parties[i];
        if x.dissolved || x.members.len() < SPLIT_FROM { continue; }
        let (id, old) = (x.id, x.name.clone());
        let members = x.members.clone();
        let sore: Vec<PersonId> = members.into_iter().filter(|m| free(w, *m) && party_worth(w, *m, id) < 0.0).collect();
        if sore.len() < SPLIT_BAND { continue; }
        // Their head: the one of them the others regard most.
        let head = sore.iter().copied().map(|h| (h, sore.iter().filter(|o| **o != h).map(|o| decide::regard(w, *o, h)).sum::<f32>())).max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map(|(h, _)| h).expect("several");
        let band: Vec<PersonId> = sore.iter().copied().filter(|o| *o != head && super::voters::alignment(w, head, *o) > SPLIT_KIN).collect();
        if band.len() + 1 < SPLIT_BAND { continue; }
        let name = name_for(w, head);
        if !lawful(law, &name) || !may(w, head, Action::FoundParty) { continue; }
        let new = super::super::found_party(w, head, &name);
        w.politics.tally.parties_founded += 1;
        let mut went = 1;
        for b in band { if may(w, b, Action::JoinParty) { super::super::join_party(w, b, Some(new)); w.politics.tally.joined += 1; went += 1; } }
        w.chronicle_about("politics", format!("{} leads {went} members out of the {old} to found the {name}.", w.person(head).full_name()), vec![head], None);
        return;
    }
}

/// At most one merger a week: a party's leader who would be better placed in a larger party, whose leader regards
/// them well, takes their party into it. Members who would not belong to the larger party leave instead. (A party
/// chartered by law is not merged away.)
fn merge(w: &mut World, law: &PartyLaw) {
    let mut live: Vec<(PartyId, usize)> = w.polity.parties.iter().filter(|x| !x.dissolved && !x.members.is_empty()).map(|x| (x.id, x.members.len())).collect();
    live.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    for (k, &(small, size)) in live.iter().enumerate() {
        let s = &w.polity.parties[small.ix()];
        if s.charter.is_some() { continue; }
        let Some(ls) = s.leader.filter(|l| free(w, *l)) else { continue };
        let own = party_worth(w, ls, small);
        for &(big, bsize) in live.iter().skip(k + 1) {
            if bsize <= size || !lawful(law, &w.polity.parties[big.ix()].name) { continue; }
            let Some(lb) = w.polity.parties[big.ix()].leader else { continue };
            if party_worth(w, ls, big) <= own + STICK || decide::regard(w, lb, ls) <= MERGE_REGARD { continue; }
            let (sname, bname) = (w.polity.parties[small.ix()].name.clone(), w.polity.parties[big.ix()].name.clone());
            let members = w.polity.parties[small.ix()].members.clone();
            for m in members {
                if m == ls || (free(w, m) && party_worth(w, m, big) > 0.0) {
                    if may(w, m, Action::JoinParty) { super::super::join_party(w, m, Some(big)); continue; }
                }
                super::super::join_party(w, m, None);
            }
            super::super::dissolve_party(w, small);
            w.chronicle_about("politics", format!("The {sname} merges into the {bname}."), vec![ls], None);
            return;
        }
    }
}

/// Each party's list: the members in the order of the regard its judges (its organ, or the members themselves)
/// hold them in, the leader first - the holder of its leading office, if its charter names one.
fn order_lists(w: &mut World) {
    for i in 0..w.polity.parties.len() {
        let party = &w.polity.parties[i];
        if party.dissolved || party.members.len() < 2 { continue; }
        let id = party.id;
        let members = party.members.clone();
        let led = party.charter.as_ref().is_some_and(|c| !c.leader.trim().is_empty());
        let judges = judges(w, id);
        let mut scored: Vec<(PersonId, f32)> = members.iter().map(|m| (*m, judges.iter().filter(|j| *j != m).map(|j| decide::regard(w, *j, *m)).sum::<f32>())).collect();
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
        let x = &mut w.polity.parties[i];
        if led {
            // The office leads: it keeps the head of the list.
            let head = x.leader;
            x.order = head.into_iter().chain(scored.into_iter().map(|(p, _)| p).filter(|p| Some(*p) != head)).collect();
        } else {
            let leader = scored.first().map(|(p, _)| *p);
            x.order = scored.into_iter().map(|(p, _)| p).collect();
            if leader.is_some() { x.leader = leader; }
        }
    }
    let _ = Actor::Player;
}
