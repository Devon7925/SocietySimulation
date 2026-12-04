//! Official assessments: the one way the state can learn anything about what
//! people are like inside, and never more than roughly.
//!
//! A statute may establish a test of one disposition. Clerks examine those it
//! covers; each examination costs the treasury clerk-time, intrudes on the
//! person examined, and records a score that is the truth blurred by error.
//! Later statutes read the score as `score("name")`. The error shrinks with
//! what is spent on each examination, with the town's record-keeping
//! (`Capability::Records`, in `error_sd`), and where the examination is held
//! under something that makes people speak true (`Effect::Candour`, read
//! through `public::effect_at`). Nothing else in the law sees preferences.
use super::ctx::*;
use super::*;
use crate::enforce::{self, Offence, Trail};
use crate::public::{self, PlaceEffect};
use crate::{decide, scope};

/// Examinations one clerk can conduct in a day.
const TESTS_PER_CLERK: u32 = 6;
/// How much plainer than an ordinary paper offence a refused examination is (`Offence::exposure`).
const MISSED_EXPOSURE: f32 = 6.0;

fn name_ix(w: &mut World, name: &str) -> usize {
    if let Some(i) = w.assessment_names.iter().position(|n| n.eq_ignore_ascii_case(name)) { return i; }
    w.assessment_names.push(name.trim().to_string());
    w.assessment_names.len() - 1
}

/// Where the clerks of a jurisdiction examine people: the premises of its (or a higher one's) clerking agency.
fn office_of(w: &World, jur: JurId) -> Option<PlaceId> {
    w.polity.agencies.iter().filter(|a| !a.dissolved && within(w, jur, a.jur) && a.def.has_task(|t| matches!(t, Task::Clerk)))
        .find_map(|a| w.firms.get(a.firm.ix()).and_then(|f| f.sites.first()).and_then(|b| w.buildings.get(b.ix())).map(|b| b.place))
}

/// The error an examination held at `place` would have: `error_sd` scaled by what makes people speak true there.
pub fn examination_sd(w: &World, cost: f32, place: Option<PlaceId>) -> f32 {
    let candour = place.map(|p| public::effect_at(w, p, PlaceEffect::Candour)).unwrap_or(1.0).clamp(0.05, 4.0);
    super::error_sd(w, cost) * candour
}

/// Morning: clerks work through whoever is due an examination. Walks the people once per assessment in force.
pub(crate) fn daily(w: &mut World) {
    let due: Vec<(StatuteId, usize, JurId, AssessmentDef)> = w.law.index.assessments.iter().filter_map(|r| r.assessment(w).map(|a| (r.statute, r.clause as usize, r.jur, a.clone()))).collect();
    if due.is_empty() { return; }
    let day = w.day();
    for (sid, clause, jur, def) in due {
        let ix = name_ix(w, &def.name);
        let clerks = enforce::clerks_of(w, jur).len() as u32;
        let mut capacity = clerks * TESTS_PER_CLERK;
        if capacity == 0 { continue; }
        let office = office_of(w, jur);
        let interval = match def.period { Period::Once => i32::MAX, Period::Day => 1, Period::Week => DAYS_PER_WEEK as i32, Period::Year => DAYS_PER_YEAR as i32 };
        let people: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.jailed_until.is_none()).map(|p| p.id).collect();
        for pid in people {
            if capacity == 0 { break; }
            let last = w.person(pid).scores.iter().find(|(i, _, _)| *i as usize == ix).map(|(_, _, d)| *d);
            if let Some(d) = last { if interval == i32::MAX || day - d < interval { continue; } }
            if !subject(w, pid, jur) || !scope::person_bool(w, &def.who, pid, false) { continue; }
            // Being examined is an intrusion; those who mind enough, and dare, refuse.
            let daily = decide::daily_scale(w, pid);
            let mind = w.person(pid).prefs[Pref::Autonomy] * daily * 0.6;
            let fine = scope::person_num(w, &def.sanction.fine, pid, 0.0).max(0.0);
            let cost = decide::sanction_cost(w, pid, &def.sanction, fine);
            let place = w.person(pid).loc;
            // A missed appointment stands on the clerks' own list: far plainer than most holes in the books.
            let p_caught = (enforce::detection_chance(w, pid, sid, place, Trail::Paper) * MISSED_EXPOSURE).min(0.95);
            if decide::would_break(w, pid, sid, mind, p_caught, cost) {
                if let Some(s) = w.statute_mut(sid) { s.stats.offences += 1; s.stats.today_offences += 1; }
                enforce::report_offence(w, Offence { offender: pid, statute: sid, clause, place, trail: Trail::Paper, gain: mind, stake: 0.0, what: format!("refusing the {} examination", def.name.replace('_', " ")), sanction: def.sanction.clone(), fine, victim: None, exposure: MISSED_EXPOSURE });
                continue;
            }
            // No coin, no clerks' time. The time is paid to the clerks' agency (clerks are only ever an agency's staff).
            if w.purse(Owner::State(jur)) + 1e-3 < def.cost { break; }
            let agency = w.polity.agencies.iter().find(|a| !a.dissolved && within(w, jur, a.jur) && a.def.has_task(|t| matches!(t, Task::Clerk))).map(|a| a.firm);
            if let Some(f) = agency { super::treasury_pay(w, jur, Owner::Firm(f), def.cost, Some(sid)); }
            capacity -= 1;
            let sd = examination_sd(w, def.cost, office);
            let truth = w.person(pid).prefs[def.measures];
            let score = (truth + w.rng.gauss(0.0, sd)).clamp(0.0, 1.0);
            let p = w.person_mut(pid);
            p.scores.retain(|(i, _, _)| *i as usize != ix);
            p.scores.push((ix as u16, score, day));
            p.felt.watched += 1.5;
            if let Some(s) = w.statute_mut(sid) { s.stats.today_refrained += 1; }
            w.note(pid, "law", format!("Examined by the clerks for the {} register.", def.name.replace('_', " ")));
        }
    }
}

/// One plain sentence saying what an assessment clause does.
pub(crate) fn describe(w: &World, def: &AssessmentDef, jur: JurId) -> String {
    let often = match def.period { Period::Once => "once", Period::Day => "every day", Period::Week => "every week", Period::Year => "every year" };
    let clerks = enforce::clerks_of(w, jur).len();
    let staffed = if clerks == 0 { " There are no clerks here at present, so nobody will be examined until there are.".to_string() } else { format!(" The {clerks} clerk{} here can examine about {} people a day.", if clerks == 1 { "" } else { "s" }, clerks as u32 * TESTS_PER_CLERK) };
    let who = if is_everyone(&def.who) { "everyone".to_string() } else { format!("everyone for whom [{}]", def.who.trim()) };
    format!("Clerks examine {who} {often}, at {} coins of clerk-time each from the treasury, and record a score from 0 to 1 of how much they care for {} as score(\"{}\"); the score is typically off by about {:.2}.{staffed}", coins(def.cost), def.measures.name(), def.name, examination_sd(w, def.cost, office_of(w, jur)))
}
