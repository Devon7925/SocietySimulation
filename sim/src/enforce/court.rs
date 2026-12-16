//! How guilt is decided: by the arresting enforcer, by a judge, by a jury drawn by lot from the district where it
//! happened, or by a bench of a body's members. Judges and jurors are townspeople, and decide as such; a judge
//! may be offered a bribe like any official. What a court may give is bound by the process rights in force.
//!
//! Where what is said is truer than usual (`public::effect_at(.., Candour)` below 1 where the court sits), a
//! charge with nothing behind it is likelier seen through at once, and a true one likelier proved: the error a
//! court makes is multiplied by the candour factor.
use super::chain::Case;
use crate::polity::Actor;
use crate::public::PlaceEffect;
use crate::statute::*;
use crate::types::*;
use crate::{decide, scope};

/// A judge lets the accused go only if they reject the statute strongly or care for the accused.
pub(super) const JUDGE_BAR: f32 = 0.5;
/// A juror needs less: any real dislike of the statute, or fellow-feeling for the accused.
pub(super) const JUROR_BAR: f32 = 0.25;
/// The chance that a true charge before a judge, a jury or a bench fails for want of proof, where nothing makes
/// the truth plainer than usual.
const DOUBT: f32 = 0.08;
/// How many people may be looked at to fill a jury of one: drawing by lot from the district, not scanning the town.
const DRAWS_PER_SEAT: usize = 40;

fn seated(w: &World, jur: JurId, office: &str) -> Option<Actor> { w.polity.office_by_name(jur, office).and_then(|o| w.polity.office(o).holder) }

/// Where a jurisdiction's court sits: its hall (the landmark hall type, owned by it or above), else the town's heart.
pub(super) fn seat_of(w: &World, jur: JurId) -> PlaceId {
    let kind = w.codex.landmarks.hall;
    w.polity.chain(jur).into_iter().find_map(|j| w.polity.jurisdictions.get(j.ix())?.holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).find(|b| b.standing && b.kind == kind).map(|b| b.place)).unwrap_or(w.map.heart)
}
/// How much a court errs here, as a multiple of the usual (1 = as usual; 0 = never).
fn candour(w: &World, jur: JurId) -> f32 { crate::public::effect_at(w, seat_of(w, jur), PlaceEffect::Candour).clamp(0.0, 2.0) }

/// The members of the bench that would hear the next case, in turn (`CourtDef::seats` of them; 0 = all).
fn bench(w: &World, jur: JurId, body: &str, seats: u32) -> Vec<PersonId> {
    let Some(b) = w.polity.body_by_name(jur, body) else { return Vec::new() };
    let members: Vec<PersonId> = w.polity.body(b).members().filter_map(|a| match a { Actor::Person(p) if w.get_person(p).is_some_and(|q| q.present) => Some(p), _ => None }).collect();
    if members.is_empty() { return members; }
    let n = if seats == 0 { members.len() } else { (seats as usize).min(members.len()) };
    let turn = w.enforce.bench_turn.iter().find(|(x, _)| *x == b).map(|(_, t)| *t as usize).unwrap_or(0);
    (0..n).map(|k| members[(turn + k) % members.len()]).collect()
}

/// Can the court of `jur` sit to hear a charge against `accused` now? Not while the office whose holder judges is
/// empty (as when a charter creates it and its holder is yet to be appointed) or held by the accused, nor while the
/// body whose members sit on the bench has none present. A summary court and a jury (drawn on the day) always can.
pub(super) fn can_sit(w: &World, jur: JurId, accused: PersonId) -> bool {
    let Some(j) = w.polity.jurisdictions.get(jur.ix()) else { return false };
    match &j.court.mode {
        CourtMode::Summary | CourtMode::Jury { .. } => true,
        CourtMode::Judge { office } => match seated(w, jur, office) {
            Some(Actor::Player) => true,
            Some(Actor::Person(jd)) => jd != accused && w.get_person(jd).is_some_and(|p| p.present),
            None => false,
        },
        CourtMode::Bench { body } => bench(w, jur, body, j.court.seats).iter().any(|x| *x != accused),
    }
}

/// The chance, as an offender would reckon it, that the court of `jur` convicts on a true charge. A court that
/// cannot sit just now will (a case waits for it: `chain`); who will sit then is unknown, and is reckoned as a jury
/// is - by what they take the town to think of the statute.
pub(super) fn estimate(w: &World, jur: JurId, accused: PersonId, sid: StatuteId, severity: f32) -> f32 {
    let Some(j) = w.polity.jurisdictions.get(jur.ix()) else { return 0.0 };
    let proof = 1.0 - DOUBT * candour(w, jur);
    if !can_sit(w, jur, accused) { return proof * (0.75 + decide::perceived_approval(w, accused, sid)).clamp(0.03, 0.97); }
    match &j.court.mode {
        CourtMode::Summary => 1.0,
        CourtMode::Judge { office } => match seated(w, jur, office) {
            Some(Actor::Player) => proof,
            Some(Actor::Person(jd)) if jd != accused && w.get_person(jd).is_some_and(|p| p.present) => proof * decide::convict_propensity(w, jd, accused, sid, severity, JUDGE_BAR),
            _ => 0.0,
        },
        // Who will be drawn is unknown: the one reckoning takes a jury to be the town as they see it - what they
        // take its people to think of the statute (`decide::perceived_approval`), not what the town in fact thinks.
        CourtMode::Jury { .. } => proof * (0.75 + decide::perceived_approval(w, accused, sid)).clamp(0.03, 0.97),
        CourtMode::Bench { body } => {
            let judges = bench(w, jur, body, j.court.seats);
            if judges.is_empty() { return 0.0; }
            let mean = judges.iter().filter(|x| **x != accused).take(9).map(|x| decide::convict_propensity(w, *x, accused, sid, severity, JUDGE_BAR)).sum::<f32>() / judges.len().min(9) as f32;
            proof * mean
        }
    }
}

/// Draw a jury of `size` by lot from those living in `district` whom `pool` admits, leaving out the accused and
/// the enforcer. Rejection sampling over the town's people: bounded by `DRAWS_PER_SEAT` tries a seat.
fn draw_jury(w: &mut World, district: JurId, size: u32, pool: &str, accused: PersonId, enforcer: PersonId) -> Vec<PersonId> {
    let size = (size.max(1) as usize).min(25);
    let n = w.persons.len();
    let mut out: Vec<PersonId> = Vec::new();
    if n == 0 { return out; }
    let mut dice = w.dice(crate::rng::key("court.jury"), (accused, enforcer));
    for _ in 0..size * DRAWS_PER_SEAT {
        if out.len() >= size { break; }
        let q = PersonId(dice.index(n) as u32);
        if q == accused || q == enforcer || out.contains(&q) { continue; }
        let per = w.person(q);
        if !per.present || per.jailed_until.is_some() || per.age_on(w.day()) < ADULT_AGE { continue; }
        let lives = w.home_jur_of(per.household).unwrap_or(w.polity.town);
        if !w.polity.within(lives, district) { continue; }
        if !scope::person_bool(w, pool, q, true) { continue; }
        out.push(q);
    }
    out
}

/// Hear a case. True if the accused is found guilty.
pub(super) fn hear(w: &mut World, case: &Case, enforcer: PersonId, severity: f32) -> bool {
    let o = &case.offence;
    let accused = o.offender;
    let Some(jur) = w.statute(o.statute).map(|s| s.jur).filter(|j| j.ix() < w.polity.jurisdictions.len()) else { return false };
    let court = w.polity.jur(jur).court.clone();
    if matches!(court.mode, CourtMode::Summary) { return true; }
    let name = w.person(accused).full_name();
    let err = candour(w, jur);
    let mut dice = w.dice(crate::rng::key("court.hear"), (accused, o.statute));
    // Where nobody can lie, a charge with nothing in it falls at once.
    if case.baseless && dice.chance((1.0 - err).clamp(0.0, 1.0)) {
        w.note(accused, "law", format!("Charged with {}; the court saw at once there was nothing in it.", o.what));
        return false;
    }
    if !case.baseless && dice.chance(DOUBT * err) {
        w.note(accused, "law", format!("Charged with {}; it could not be proved.", o.what));
        return false;
    }
    match court.mode {
        CourtMode::Summary => true,
        CourtMode::Judge { office } => match seated(w, jur, &office) {
            // The judge's bench is the player's: the charge, being proved, stands.
            Some(Actor::Player) => true,
            Some(Actor::Person(j)) if j != accused && w.get_person(j).is_some_and(|p| p.present) => {
                // The accused may try to buy the verdict.
                if super::bribe::offer(w, accused, j, severity, Some(o.statute), "a verdict").bought() { return false; }
                let guilty = decide::would_convict(w, j, accused, o.statute, severity, case.baseless, JUDGE_BAR);
                w.note(j, "law", format!("Heard the case of {name}, charged with {}. I found the charge {}.", o.what, if guilty { "proved" } else { "not proved" }));
                guilty
            }
            // An empty bench hears nothing, and nobody is judge in their own cause.
            _ => false,
        },
        CourtMode::Jury { size, pool } => {
            let district = w.jur_of_place(o.place);
            let jury = draw_jury(w, district, size, &pool, accused, enforcer);
            if jury.is_empty() { return false; }
            let guilty = jury.iter().filter(|j| decide::would_convict(w, **j, accused, o.statute, severity, case.baseless, JUROR_BAR)).count();
            let convicted = guilty * 2 > jury.len();
            for &j in &jury { w.note(j, "law", format!("Sat on the jury for {name}, charged with {}. We found the charge {}.", o.what, if convicted { "proved" } else { "not proved" })); }
            convicted
        }
        CourtMode::Bench { body } => {
            let judges: Vec<PersonId> = bench(w, jur, &body, court.seats).into_iter().filter(|j| *j != accused).collect();
            if let Some(b) = w.polity.body_by_name(jur, &body) {
                let step = judges.len().max(1) as u32;
                match w.enforce.bench_turn.iter_mut().find(|(x, _)| *x == b) { Some(t) => t.1 = t.1.wrapping_add(step), None => w.enforce.bench_turn.push((b, step)) }
            }
            if judges.is_empty() { return false; }
            // The presiding judge may be offered the verdict's price.
            if super::bribe::offer(w, accused, judges[0], severity, Some(o.statute), "a verdict").bought() { return false; }
            let guilty = judges.iter().filter(|j| decide::would_convict(w, **j, accused, o.statute, severity, case.baseless, JUDGE_BAR)).count();
            let convicted = guilty * 2 > judges.len();
            for &j in &judges { w.note(j, "law", format!("Sat on the bench for {name}, charged with {}. We found the charge {}.", o.what, if convicted { "proved" } else { "not proved" })); }
            convicted
        }
    }
}

// ------------------------------------------------------------ process rights

/// Does a court of this kind satisfy a right that asks for one of `required` ("judge", "jury", "bench")? A jury or
/// a bench is a court of judgment too; a summary court satisfies nothing but "summary".
fn satisfies(mode: &CourtMode, required: &str) -> bool {
    match required {
        "" | "summary" => true,
        "judge" => !matches!(mode, CourtMode::Summary),
        other => mode.name() == other,
    }
}

/// The sanction as a court of this kind in `jur` may give it: where a `Process` right in force (declared by `jur` or
/// a jurisdiction above it) asks for another kind of court, nothing beyond a fine of its `max_fine` may be given -
/// no jail, confiscation, exile, death, mark or sterilisation. Returns the sanction and the fine as they may stand.
pub(super) fn within_rights(w: &World, jur: JurId, mode: &CourtMode, s: &Sanction, fine: f32) -> (Sanction, f32) {
    let mut cap: Option<f32> = None;
    for (rj, court, max_fine) in &w.enforce.cache.process {
        if !w.polity.within(jur, *rj) || satisfies(mode, court) { continue; }
        let m = scope::town_num(w, max_fine, None, 0.0).max(0.0);
        cap = Some(cap.map_or(m, |c: f32| c.min(m)));
    }
    match cap {
        None => (s.clone(), fine),
        Some(c) => (Sanction { fine: s.fine.clone(), collective: s.collective, ..Default::default() }, fine.min(c)),
    }
}
