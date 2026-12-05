//! What each person takes the town to think of the statutes it lives under (`Mind::sense`). Nobody reads the
//! town's mind: they hear what the people they deal with think (`decide::circle`: household, kin, friends, those
//! they work beside) and keep it, refreshing it every few nights as views move. `decide::perceived_approval` puts
//! it together with their own view whenever a decision needs it. A statute they have not yet heard anyone on (one
//! enacted today) they take the town to see as they do, until the night.
use super::Sensed;
use crate::decide;
use crate::types::*;

/// Nights between one person's catching up with what those around them think (staggered over people).
const REFRESH: u32 = 3;
/// Days after a statute is struck that what was thought of it at the end is still remembered (the span a drafter
/// looks back over for what was tried).
const REMEMBERED: i32 = 168;

/// The statutes in force, sorted, and each one's place among them by its id (ids are small: they count up).
struct InForce { active: Vec<StatuteId>, at: Vec<u32> }
fn in_force(w: &World) -> InForce {
    let mut active: Vec<StatuteId> = w.statutes.iter().filter(|s| s.is_active()).map(|s| s.id).collect();
    active.sort();
    let mut at = vec![u32::MAX; active.last().map(|s| s.ix() + 1).unwrap_or(0)];
    for (j, sid) in active.iter().enumerate() { at[sid.ix()] = j as u32; }
    InForce { active, at }
}

/// One person catches up with what those they deal with think of each statute in force. `acc` is scratch, as long
/// as the statutes in force.
fn hear_with(w: &mut World, pid: PersonId, f: &InForce, acc: &mut [(f32, f32)]) {
    let day = w.day();
    for a in acc.iter_mut() { *a = (0.0, 0.0); }
    decide::circle(w, pid, |q, k| {
        for (sid, v) in &w.persons[q.ix()].opinions {
            if let Some(&j) = f.at.get(sid.ix()).filter(|j| **j != u32::MAX) { acc[j as usize].0 += k * v; acc[j as usize].1 += k; }
        }
    });
    let remembered = |w: &World, sid: StatuteId| w.statute(sid).is_some_and(|s| !s.is_active() && s.repealed_day.is_some_and(|d| day - d < REMEMBERED));
    let p = &w.persons[pid.ix()];
    let mut sense: Vec<Sensed> = Vec::with_capacity(f.active.len());
    for (j, sid) in f.active.iter().enumerate() {
        let (sum, weight) = acc[j];
        sense.push(Sensed { sid: *sid, heard: if weight > 0.0 { sum / weight } else { 0.0 }, weight, own: p.opinion(*sid).unwrap_or(0.0) });
    }
    // What was thought of statutes struck lately, as it was last heard.
    sense.extend(p.mind.sense.iter().filter(|s| f.active.binary_search(&s.sid).is_err() && remembered(w, s.sid)).copied());
    w.persons[pid.ix()].mind.sense = sense;
}

/// This person catches up now with what those they deal with think of each statute in force (as each night does
/// for those due).
pub fn hear(w: &mut World, pid: PersonId) {
    if pid.ix() >= w.persons.len() { return; }
    let f = in_force(w);
    let mut acc = vec![(0.0, 0.0); f.active.len()];
    hear_with(w, pid, &f, &mut acc);
}

/// Night: those due (every few nights, staggered) and anyone with a statute in force they have not yet heard
/// about catch up with what the people they deal with think of each statute in force. Inside a forecast only the
/// second (a statute the fork brought in is heard about on its first night; nothing else is refreshed there).
/// Walks the people due, each over their circle's views.
pub fn nightly(w: &mut World) {
    let day = w.day();
    let fork = w.is_fork();
    let f = in_force(w);
    let mut acc: Vec<(f32, f32)> = vec![(0.0, 0.0); f.active.len()];
    for i in 0..w.persons.len() {
        let pid = PersonId(i as u32);
        {
            let p = &w.persons[i];
            if !p.present { continue; }
            let due = !fork && (day as u32).wrapping_add(pid.0) % REFRESH == 0;
            if !due && p.mind.sense.iter().filter(|s| f.at.get(s.sid.ix()).is_some_and(|j| *j != u32::MAX)).count() >= f.active.len() { continue; }
        }
        hear_with(w, pid, &f, &mut acc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statute::Action;
    use crate::testkit::*;

    #[test]
    fn what_was_heard_is_kept_and_read_as_it_would_be_worked_out() {
        let (mut w, t) = tiny_world();
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "decree");
        for i in 0..w.persons.len() { let v = if i % 2 == 0 { 0.7 } else { -0.4 }; w.persons[i].set_opinion(sid, v); }
        // Before anyone has heard a word on it, each takes the town to see it as they do.
        for p in &w.persons { assert_eq!(decide::perceived_approval(&w, p.id, sid), p.opinion(sid).unwrap()); }
        let live: Vec<f32> = w.persons.iter().map(|p| { let (h, k) = decide::heard(&w, p.id, sid); decide::blend(p.opinion(sid).unwrap(), h, k) }).collect();
        // A statute new to them: everyone hears about it the first night, whoever's turn it is.
        nightly(&mut w);
        for p in w.persons.iter() {
            assert!(p.mind.sense.iter().any(|s| s.sid == sid), "{} has not heard", p.full_name());
            assert!((decide::perceived_approval(&w, p.id, sid) - live[p.id.ix()]).abs() < 1e-5);
        }
        // Views move; what was heard stands until the next hearing; their own view is always their own.
        let me = t.tenant;
        let before = decide::perceived_approval(&w, me, sid);
        w.person_mut(t.two_jobs).set_opinion(sid, -1.0);
        assert_eq!(decide::perceived_approval(&w, me, sid), before);
        // Struck: what was heard of it is remembered (a drafter looks back on it), though views of it are let go.
        crate::law::repeal(&mut w, sid, "decree");
        for p in w.persons.iter_mut() { p.opinions.clear(); }
        nightly(&mut w);
        assert!(w.person(me).mind.sense.iter().any(|s| s.sid == sid));
        assert!((decide::perceived_approval(&w, me, sid) - before).abs() < 1e-5);
    }
}
