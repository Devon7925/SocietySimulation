//! Judicial review: a person burdened by a statute that offends a right or exceeds a competence takes it to a
//! court that may review; the court sits on its next working day and its judges decide, each for themselves,
//! whether to strike what offends.
use super::*;
use crate::{decide, enforce, scope};

/// The fee for lodging a challenge, in days of the challenger's means.
const FEE_DAYS: f32 = 0.5;
/// When a hearing sits, and when the court rises and its ruling is given.
const HEARING_OPENS: f32 = 10.0;
const HEARING_CLOSES: f32 = 13.0;
/// How many weeks of what a ruling is worth to a party they would think it worth paying a judge for.
const BRIBE_WEEKS: f32 = 2.0;
/// Most judges a jury of review may have.
const MAX_JURY: usize = 25;

/// A challenge waiting to be heard.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Challenge {
    /// The jurisdiction whose court hears it.
    pub court: JurId,
    pub statute: StatuteId,
    pub challenger: PersonId,
    pub filed_day: i32,
    pub hearing_day: i32,
}

/// A court sitting today: who sits, where, until when, and on what.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hearing {
    pub court: JurId,
    pub statute: StatuteId,
    pub judges: Vec<PersonId>,
    pub place: PlaceId,
    pub closes: u32,
}

/// The court that may hear a challenge to a statute of `jur`: its own, or the nearest above that may review.
pub(super) fn reviewing_court(w: &World, jur: JurId) -> Option<JurId> {
    w.polity.chain(jur).into_iter().find(|j| w.polity.jurisdictions.get(j.ix()).is_some_and(|x| !x.dissolved && x.court.review && !matches!(x.court.mode, CourtMode::Summary)))
}

/// What a statute costs a person a day: what they have lived under it, or failing a record, its first-order effect.
fn burden(w: &World, p: PersonId, s: &Statute) -> f32 {
    let lived = -crate::law::lived_impact(w, p, s.id);
    if lived.abs() > 1e-4 { lived } else { -crate::law::direct_impact(w, p, s) }
}

/// The court's next working day after today.
fn next_court_day(w: &World, court: JurId) -> i32 {
    let day = w.day();
    if let CourtMode::Bench { body } = &w.polity.jur(court).court.mode {
        if let Some(b) = w.polity.body_by_name(court, body) { return super::procedure::next_sitting(w, b, day); }
    }
    (day + 1..day + 8).find(|d| !w.is_rest_weekday(d.rem_euclid(DAYS_PER_WEEK as i32) as u32)).unwrap_or(day + 1)
}

pub(super) fn bring_challenge(w: &mut World, challenger: PersonId, sid: StatuteId) -> bool {
    if w.is_fork() || challenger.ix() >= w.persons.len() { return false; }
    let Some(s) = w.statute(sid).filter(|s| s.is_active()).cloned() else { return false };
    if !w.persons[challenger.ix()].present || !w.persons[challenger.ix()].alive || !w.is_adult(challenger) { return false; }
    let Some(court) = reviewing_court(w, s.jur) else { return false };
    if w.gov.challenges.iter().any(|c| c.statute == sid) { return false; }
    let cost = FEE_DAYS * decide::daily_scale(w, challenger);
    let load = burden(w, challenger, &s);
    if !decide::would_challenge(w, challenger, sid, load, cost) { return false; }
    // A suit on no ground is thrown out at once.
    if crate::law::offends(w, &s).is_empty() {
        w.note(challenger, "law", format!("Went to law against \"{}\"; the court would not hear it, finding no ground.", s.title));
        return false;
    }
    let household = w.persons[challenger.ix()].household;
    let paid = crate::law::treasury_collect(w, court, Owner::Household(household), cost, None);
    if paid + 1e-3 < cost {
        // A fee only partly paid is not paid; what was taken is given back.
        if paid > 0.0 { w.transfer(Owner::State(court), Owner::Household(household), paid); }
        return false;
    }
    let hearing_day = next_court_day(w, court);
    w.gov.challenges.push(Challenge { court, statute: sid, challenger, filed_day: w.day(), hearing_day });
    let name = w.person(challenger).full_name();
    w.chronicle_about("law", format!("{name} challenged \"{}\" before the court of {}; it will be heard on day {hearing_day}.", s.title, w.polity.jur_name(court)), vec![challenger], Some(sid));
    true
}

/// Who sits in judgment: the judge, a jury drawn by lot, or the bench in turn.
fn judges(w: &mut World, court: JurId, exclude: &[PersonId]) -> Vec<PersonId> {
    let def = w.polity.jur(court).court.clone();
    let usable = |w: &World, p: PersonId| w.persons.get(p.ix()).is_some_and(|x| x.present && x.alive && x.jailed_until.is_none()) && !exclude.contains(&p);
    match def.mode {
        CourtMode::Summary => Vec::new(),
        CourtMode::Judge { office } => match w.polity.office_by_name(court, &office).and_then(|o| w.polity.office(o).holder) {
            Some(Actor::Person(p)) if usable(w, p) => vec![p],
            _ => Vec::new(),
        },
        CourtMode::Jury { size, pool } => {
            let size = (size.max(1) as usize).min(MAX_JURY);
            let n = w.persons.len();
            let mut out = Vec::new();
            // Rejection sampling: bounded by twenty tries a seat.
            for _ in 0..size * 20 {
                if out.len() >= size || n == 0 { break; }
                let q = PersonId(w.rng.index(n) as u32);
                if out.contains(&q) || !usable(w, q) || !w.is_adult(q) { continue; }
                if !super::select::lives_in(w, q, court) || !scope::person_bool(w, &pool, q, true) { continue; }
                out.push(q);
            }
            out
        }
        CourtMode::Bench { body } => {
            let Some(b) = w.polity.body_by_name(court, &body) else { return Vec::new() };
            let members: Vec<PersonId> = w.polity.body(b).members().filter_map(|m| match m { Actor::Person(p) => Some(p), _ => None }).filter(|p| usable(w, *p)).collect();
            let n = if def.seats == 0 { members.len() } else { (def.seats as usize).min(members.len()) };
            members.into_iter().take(n).collect()
        }
    }
}

pub(super) fn hear_challenge(w: &mut World, jur: JurId, sid: StatuteId) -> Option<Ruling> {
    let court = w.polity.jurisdictions.get(jur.ix()).filter(|j| !j.dissolved && j.court.review && !matches!(j.court.mode, CourtMode::Summary)).map(|j| j.id)?;
    let ch = w.gov.challenges.iter().position(|c| c.court == court && c.statute == sid).map(|i| w.gov.challenges.remove(i));
    let sitting = w.gov.hearings.iter().position(|h| h.court == court && h.statute == sid).map(|i| w.gov.hearings.remove(i));
    let Some(s) = w.statute(sid).filter(|s| s.is_active()).cloned() else { return Some(Ruling::Upheld) };
    let cname = format!("The court of {}", w.polity.jur_name(court));
    let challenger = ch.as_ref().map(|c| c.challenger);
    let sponsor = match s.sponsor { Some(Actor::Person(p)) => Some(p), _ => None };
    let exclude: Vec<PersonId> = challenger.into_iter().chain(sponsor).collect();
    let bench = match sitting { Some(h) if !h.judges.is_empty() => h.judges, _ => judges(w, court, &exclude) };
    let bench: Vec<PersonId> = bench.into_iter().filter(|p| w.persons.get(p.ix()).is_some_and(|x| x.present && x.alive)).collect();
    if bench.is_empty() {
        // integration: a court whose judge is the player waits on the player's ruling (`player_rule`).
        if player_judges(w, court) {
            if let Some(c) = ch {
                if c.hearing_day == w.day() { w.chronicle_about("law", format!("The challenge to \"{}\" before the court of {} awaits the judgment of the player.", s.title, w.polity.jur_name(court)), vec![c.challenger], Some(sid)); }
                w.gov.challenges.push(c);
            }
            return None;
        }
        w.chronicle_about("law", format!("There was nobody to sit in the court of {}; the challenge to \"{}\" lapsed.", w.polity.jur_name(court), s.title), challenger.into_iter().collect(), Some(sid));
        return Some(Ruling::Upheld);
    }
    // One ruling for each offending clause (the first ground found for it).
    let mut seen: Vec<usize> = Vec::new();
    let offences: Vec<crate::law::Offends> = crate::law::offends(w, &s).into_iter().filter(|o| if seen.contains(&o.clause_ix) { false } else { seen.push(o.clause_ix); true }).collect();
    let mut struck = Vec::new();
    for o in &offences {
        let mut votes: Vec<(PersonId, bool)> = bench.iter().map(|j| (*j, false)).collect();
        for v in votes.iter_mut() { v.1 = decide::would_strike(w, v.0, &s, o); }
        // Whoever stands to lose by the ruling going the way it is going may try to buy a judge, one at a time,
        // until it would go their way.
        let majority = |v: &[(PersonId, bool)]| v.iter().filter(|x| x.1).count() * 2 > v.len();
        let party = if majority(&votes) { sponsor.filter(|p| burden(w, *p, &s) < 0.0).map(|p| (p, false)) } else { challenger.map(|p| (p, true)) };
        if let Some((payer, want)) = party {
            if w.persons.get(payer.ix()).is_some_and(|x| x.present && x.alive) {
                let stake = burden(w, payer, &s).abs() * BRIBE_WEEKS * DAYS_PER_WEEK as f32;
                if stake > 0.0 {
                    for i in 0..votes.len() {
                        if majority(&votes) == want { break; }
                        if votes[i].1 == want { continue; }
                        if enforce::offer_bribe(w, payer, votes[i].0, stake, Some(sid), "a ruling").bought() { votes[i].1 = want; }
                    }
                }
            }
        }
        let ayes = votes.iter().filter(|x| x.1).count();
        let ground = ground_of(o);
        if majority(&votes) {
            struck.push(o.clause_ix);
            w.chronicle_about("law", format!("{cname} held, {ayes} of {}, that clause {} of \"{}\" must fall: {ground}.", votes.len(), o.clause_ix + 1, s.title), challenger.into_iter().collect(), Some(sid));
        } else {
            w.chronicle_about("law", format!("{cname} let clause {} of \"{}\" stand ({ayes} of {} would have struck it).", o.clause_ix + 1, s.title, votes.len()), challenger.into_iter().collect(), Some(sid));
        }
    }
    for c in &struck { crate::law::strike(w, sid, Some(*c), &cname); }
    if let Some(p) = challenger {
        let t = s.title.clone();
        w.note(p, "law", if struck.is_empty() { format!("Lost my challenge to \"{t}\".") } else { format!("Won my challenge to \"{t}\".") });
    }
    Some(if struck.is_empty() { Ruling::Upheld } else { Ruling::Struck(struck) })
}

fn ground_of(o: &crate::law::Offends) -> String {
    match &o.ground { crate::law::Ground::Right { name, .. } => format!("it offends the right of {name}"), crate::law::Ground::Competence { .. } => "it is not a matter for this level".to_string() }
}

// integration:
/// True if the court of `court` is a court of one judge, and the player holds that judge's office.
pub(super) fn player_judges(w: &World, court: JurId) -> bool {
    let Some(j) = w.polity.jurisdictions.get(court.ix()).filter(|j| !j.dissolved && j.court.review) else { return false };
    match &j.court.mode {
        CourtMode::Judge { office } => w.polity.office_by_name(court, office).is_some_and(|o| w.polity.office(o).holder == Some(Actor::Player)),
        _ => false,
    }
}

/// The player, sitting as the judge of `court`, rules on the challenge to `sid` before it: strike every clause
/// that offends, or let the statute stand.
pub(super) fn player_rule(w: &mut World, court: JurId, sid: StatuteId, strike: bool) -> Result<(), String> {
    if court.ix() >= w.polity.jurisdictions.len() { return Err("there is no such court".into()); }
    let cname = format!("The court of {}", w.polity.jur_name(court));
    if !player_judges(w, court) { return Err(format!("you are not the judge of the court of {}", w.polity.jur_name(court))); }
    let Some(ix) = w.gov.challenges.iter().position(|c| c.court == court && c.statute == sid) else { return Err("no challenge to that statute is before your court".into()) };
    let Some(s) = w.statute(sid).filter(|s| s.is_active()).cloned() else {
        w.gov.challenges.remove(ix);
        return Err("that statute is no longer in force".into());
    };
    let mut seen: Vec<usize> = Vec::new();
    let offences: Vec<crate::law::Offends> = crate::law::offends(w, &s).into_iter().filter(|o| if seen.contains(&o.clause_ix) { false } else { seen.push(o.clause_ix); true }).collect();
    if strike && offences.is_empty() { return Err(format!("nothing in \"{}\" offends: there is no ground to strike it", s.title)); }
    let challenger = w.gov.challenges.remove(ix).challenger;
    w.gov.hearings.retain(|h| !(h.court == court && h.statute == sid));
    if strike {
        for o in &offences {
            w.chronicle_about("law", format!("{cname}, the player sitting as judge, held that clause {} of \"{}\" must fall: {}.", o.clause_ix + 1, s.title, ground_of(o)), vec![challenger], Some(sid));
        }
        for o in &offences { crate::law::strike(w, sid, Some(o.clause_ix), &cname); }
    } else {
        w.chronicle_about("law", format!("{cname}, the player sitting as judge, let \"{}\" stand.", s.title), vec![challenger], Some(sid));
    }
    if w.persons.get(challenger.ix()).is_some_and(|p| p.alive) {
        let t = s.title.clone();
        w.note(challenger, "law", if strike { format!("Won my challenge to \"{t}\".") } else { format!("Lost my challenge to \"{t}\".") });
    }
    Ok(())
}

/// Morning: courts with a challenge due today sit (and rule when they rise, in `close_due`).
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    w.gov.hearings.clear();
    let today: Vec<Challenge> = w.gov.challenges.iter().filter(|c| c.hearing_day <= day).cloned().collect();
    for c in today {
        if reviewing_court(w, c.court) != Some(c.court) || !w.statute(c.statute).is_some_and(|s| s.is_active()) { w.gov.challenges.retain(|x| x.statute != c.statute); continue; }
        let sponsor = w.statute(c.statute).and_then(|s| match s.sponsor { Some(Actor::Person(p)) => Some(p), _ => None });
        let exclude: Vec<PersonId> = std::iter::once(c.challenger).chain(sponsor).collect();
        let js = judges(w, c.court, &exclude);
        let closes = w.slot_at(HEARING_CLOSES);
        let place = poll_place(w, c.court);
        w.gov.hearings.push(Hearing { court: c.court, statute: c.statute, judges: js, place, closes });
        w.gov.next_due = w.gov.next_due.min(closes);
    }
    // Who goes to law, and when, is a person's decision: `politics` brings challenges through `bring_challenge`.
}

/// Courts that rise now give their rulings.
pub(super) fn close_due(w: &mut World) {
    let now = w.slot;
    let due: Vec<(JurId, StatuteId)> = w.gov.hearings.iter().filter(|h| h.closes <= now).map(|h| (h.court, h.statute)).collect();
    for (court, sid) in due { let _ = hear_challenge(w, court, sid); }
}

/// When a court sitting today opens: the judges are summoned from a little before.
pub(super) fn summons(w: &World, p: PersonId) -> Option<(PlaceId, u32)> {
    if w.hour() < HEARING_OPENS - 1.0 { return None; }
    let now = w.slot;
    w.gov.hearings.iter().find(|h| h.closes > now && h.judges.contains(&p)).map(|h| (h.place, h.closes))
}
