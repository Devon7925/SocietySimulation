//! Opinions: what each adult makes of each statute in force and each bill pending, -1..=1 (as v1). A bill is
//! judged by foresight - the forecast as that person reads it. A statute in force is judged, more and more, by
//! what it has actually been like to live under: what it has in fact cost or paid them (a payment promised and not
//! made counts for nothing; a ban they have slipped past counts for a quarter), and how their life has gone since
//! it came in - for some months a change is held to account for the life that followed it, so that slow harms are
//! laid at the door of the change they followed. Statutes the town was founded with are no change: there is no
//! time before them to set life against, and they are judged by their plain effect alone. So too, for each person,
//! a statute already in force on their first night here (whenever it was made): their first night is where their
//! life here begins, not a standard it has since fallen from.
use super::Lived;
use crate::polity::BillState;
use crate::statute::{Clause, Mode, Statute};
use crate::types::*;
use crate::{decide, forecast, law};

/// How far a forecast change in wellbeing moves an opinion.
const FORESIGHT: f32 = 8.0;
/// How far a direct cost of one day's income per day moves an opinion.
const DIRECT: f32 = 2.5;
/// Nightly step of an opinion toward lived experience.
const DRIFT: f32 = 0.12;
/// Days over which what has happened to someone since a statute came in is still half laid at its door.
const BLAMED: f32 = 56.0;
/// Days in force after which a statute is judged by what it has done to them rather than what it says.
const SETTLED: i32 = 7;
/// How much of a burden still weighs on someone who has slipped out from under it.
const EVADED: f32 = 0.25;
/// Nights between one person's re-reckonings of what a statute plainly costs them (staggered over people and
/// statutes). `law::direct_impact` walks the whole town for some clauses (a ban on theft weighs everyone's wishes),
/// so this is what bounds the nightly cost of opinions.
const RECKON: u32 = 10;

fn find(w: &World, sid: StatuteId) -> Option<&Statute> {
    w.statute(sid).or_else(|| w.polity.bills.iter().find(|b| b.statute.id == sid).map(|b| &b.statute))
}

/// The first-order view: what the rule plainly costs or pays them (`known`: everyone's, already reckoned).
fn first_order(w: &World, pid: PersonId, sid: StatuteId, known: Option<&[f32]>) -> Option<f32> {
    let s = find(w, sid)?;
    let d = match known.and_then(|k| k.get(pid.ix())) { Some(x) => *x, None => law::direct_impact(w, pid, s) };
    Some((DIRECT * d / decide::daily_scale(w, pid)).tanh())
}

/// One person's view of a statute or bill they have not (yet) lived under.
fn foresee(w: &mut World, pid: PersonId, sid: StatuteId, known: Option<&[f32]>) -> Option<f32> {
    let first_order = |w: &World, pid, sid| first_order(w, pid, sid, known);
    let delta = forecast::stored(w, sid).map(|f| f.of(pid));
    match (delta, w.settings.forecast) {
        (None, _) => first_order(w, pid, sid),
        (Some(d), ForecastMode::Experience) => first_order(w, pid, sid).or_else(|| Some((FORESIGHT * decide::perceive(w, pid, d)).tanh())),
        (Some(d), mode) => {
            let fore = (FORESIGHT * decide::perceive(w, pid, d)).tanh();
            match mode {
                // They trust the forecast as far as their schooling lets them follow it.
                ForecastMode::Blend { .. } => {
                    let k = 0.3 + 0.7 * w.persons[pid.ix()].education.clamp(0.0, 1.0);
                    Some(match first_order(w, pid, sid) { Some(x) => k * fore + (1.0 - k) * x, None => fore })
                }
                _ => Some(fore),
            }
        }
    }
}

/// Recompute every adult's opinion of one statute or bill.
pub fn form(w: &mut World, sid: StatuteId) {
    let day = w.day();
    let (mut sum, mut cnt) = (0.0f32, 0u32);
    // integration: what it plainly does to everyone, reckoned at once (`law::direct_impacts`).
    let known = find(w, sid).map(|s| law::direct_impacts(w, s));
    for i in 0..w.persons.len() {
        { let p = &w.persons[i]; if !p.present || p.age_on(day) < ADULT_AGE { continue; } }
        let Some(v) = foresee(w, PersonId(i as u32), sid, known.as_deref()) else { continue };
        let v = v.clamp(-1.0, 1.0);
        w.persons[i].set_opinion(sid, v);
        sum += v;
        cnt += 1;
    }
    if cnt > 0 { if let Some(s) = w.statute_mut(sid) { s.stats.approval = sum / cnt as f32; } }
}

/// Night: opinions of statutes in force drift toward lived experience; views of things that no longer exist are
/// dropped; each statute's approval is the mean adult opinion. Walks adults x statutes in force.
pub fn nightly(w: &mut World) {
    let day = w.day();
    let fork = w.is_fork();
    let active: Vec<(StatuteId, usize)> = w.statutes.iter().enumerate().filter(|(_, s)| s.is_active()).map(|(k, s)| (s.id, k)).collect();
    let pending: Vec<StatuteId> = w.polity.bills.iter().filter(|b| matches!(b.state, BillState::Queued | BillState::Voting { .. } | BillState::Assent { .. })).map(|b| b.statute.id).collect();
    let mut tally = vec![(0.0f32, 0u32); active.len()];
    let pays: Vec<bool> = active.iter().map(|&(_, ix)| w.statutes[ix].clauses.iter().any(|c| matches!(c, Clause::Transfer(_)))).collect();
    let bans: Vec<bool> = active.iter().map(|&(_, ix)| {
        let c = &w.statutes[ix].clauses;
        c.iter().any(|c| matches!(c, Clause::Conduct(k) if k.mode == Mode::Forbid)) && !c.iter().any(|c| matches!(c, Clause::Levy(_) | Clause::Transfer(_) | Clause::Subsidy(_) | Clause::Price(_)))
    }).collect();
    let founding: Vec<bool> = active.iter().map(|&(_, ix)| w.statutes[ix].passed_by.contains("founding")).collect();
    // integration: who re-reckons what each statute plainly does to them tonight, reckoned for them together
    // (`law::direct_impacts_of`: what is town-wide in the reckoning is worked out once, not once a person).
    let reckons = |p: &Person, sid: StatuteId| !p.mind.lived.iter().any(|l| l.sid == sid && l.known) || (!fork && (day as u32).wrapping_add(p.id.0).wrapping_add(sid.0) % RECKON == 0);
    let due: Vec<Vec<PersonId>> = active.iter().map(|&(sid, _)| w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE && reckons(p, sid)).map(|p| p.id).collect()).collect();
    let reckoned: Vec<Vec<f32>> = active.iter().zip(&due).map(|(&(_, ix), who)| if who.is_empty() { Vec::new() } else { law::direct_impacts_of(w, &w.statutes[ix], who) }).collect();
    for i in 0..w.persons.len() {
        let pid = PersonId(i as u32);
        let (adult, total) = {
            let p = &mut w.persons[i];
            if !p.present { continue; }
            if !p.opinions.is_empty() { p.opinions.retain(|(id, _)| active.iter().any(|a| a.0 == *id) || pending.contains(id)); }
            if !p.mind.lived.is_empty() { p.mind.lived.retain(|l| active.iter().any(|a| a.0 == l.sid)); }
            (p.age_on(day) >= ADULT_AGE, p.wellbeing.total)
        };
        if !adult { continue; }
        let daily = decide::daily_scale(w, pid);
        for (k, &(sid, ix)) in active.iter().enumerate() {
            let li = match w.persons[i].mind.lived.iter().position(|l| l.sid == sid) {
                Some(li) => li,
                None => {
                    let before = w.persons[i].mind.nights <= 1;
                    let l = &mut w.persons[i].mind.lived;
                    l.push(Lived { sid, since: day, wb_at: total, direct: 0.0, hit: 0.0, known: false, before });
                    l.len() - 1
                }
            };
            // What it plainly costs or pays them, re-reckoned every few days (the reckoning is not cheap).
            let known = w.persons[i].mind.lived[li].known;
            if !known || (!fork && (day as u32).wrapping_add(pid.0).wrapping_add(sid.0) % RECKON == 0) {
                let s = &w.statutes[ix];
                let plain = match due[k].binary_search(&pid) { Ok(j) => reckoned[k][j], Err(_) => law::direct_impact(w, pid, s) };
                let mut d = plain / daily;
                if day - s.enacted_day.unwrap_or(day) >= SETTLED && (pays[k] || bans[k]) {
                    let got = law::lived_impact(w, pid, sid) / daily;
                    if pays[k] && got < d { d = got; } else if bans[k] && got > d { d = got + EVADED * (d - got); }
                }
                let l = &mut w.persons[i].mind.lived[li];
                l.direct = d;
                l.known = true;
            }
            // Things it stopped them doing lately: the statute that barred them today weighs a little more.
            if let Some((bsid, at)) = w.persons[i].mind.barred { if bsid == sid && w.slot.saturating_sub(at) < SLOTS_PER_DAY { w.persons[i].mind.lived[li].hit -= 0.15; } }
            let l = w.persons[i].mind.lived[li];
            let fresh = if founding[k] || l.before { 0.0 } else { 1.0 / (1.0 + (day - l.since.min(w.statutes[ix].enacted_day.unwrap_or(l.since))).max(0) as f32 / BLAMED) };
            let lived = (DIRECT * l.direct + l.hit + 6.0 * (total - l.wb_at) * fresh).tanh();
            let op = match w.persons[i].opinion(sid) {
                Some(o) => o + DRIFT * (lived - o),
                // A first view: with no forecast to read, what it plainly does to them (just reckoned above).
                None if forecast::stored(w, sid).is_none() => (DIRECT * l.direct).tanh(),
                None => foresee(w, pid, sid, None).unwrap_or(lived),
            }.clamp(-1.0, 1.0);
            let p = &mut w.persons[i];
            p.set_opinion(sid, op);
            p.mind.lived[li].hit *= 0.9;
            tally[k].0 += op;
            tally[k].1 += 1;
        }
    }
    for (k, &(_, ix)) in active.iter().enumerate() {
        if tally[k].1 > 0 { w.statutes[ix].stats.approval = tally[k].0 / tally[k].1 as f32; }
    }
}
