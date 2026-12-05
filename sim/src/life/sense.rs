//! What each person takes the town to think of the statutes it lives under (`Mind::sense`). Nobody reads the
//! town's mind: they hear what the people they deal with think (`decide::circle`: household, kin, friends, those
//! they work beside) and keep it, refreshing it every few nights as views move. `decide::perceived_approval` puts
//! it together with their own view whenever a decision needs it.
use super::Sensed;
use crate::decide;
use crate::types::*;

/// Nights between one person's catching up with what those around them think (staggered over people).
const REFRESH: u32 = 3;
/// Days after a statute is struck that what was thought of it at the end is still remembered (the span a drafter
/// looks back over for what was tried).
const REMEMBERED: i32 = 168;

/// Night: those due (every few nights, and anyone with a statute in force they have not yet heard about) catch up
/// with what the people they deal with think of each statute in force. Not inside a forecast (there the last
/// hearing stands, and a statute new to the fork is heard about when asked: `decide::perceived_approval`). Walks
/// the adults due, each over their circle's views.
pub fn nightly(w: &mut World) {
    if w.is_fork() { return; }
    let day = w.day();
    let mut active: Vec<StatuteId> = w.statutes.iter().filter(|s| s.is_active()).map(|s| s.id).collect();
    active.sort();
    let remembered = |w: &World, sid: StatuteId| w.statute(sid).is_some_and(|s| !s.is_active() && s.repealed_day.is_some_and(|d| day - d < REMEMBERED));
    let mut acc: Vec<(f32, f32)> = vec![(0.0, 0.0); active.len()];
    for i in 0..w.persons.len() {
        let pid = PersonId(i as u32);
        {
            let p = &w.persons[i];
            if !p.present || p.age_on(day) < ADULT_AGE { continue; }
            let known = p.mind.sense.iter().filter(|s| active.binary_search(&s.sid).is_ok()).count();
            let due = (day as u32).wrapping_add(pid.0) % REFRESH == 0;
            if !due && known >= active.len() { continue; }
        }
        for a in acc.iter_mut() { *a = (0.0, 0.0); }
        decide::circle(w, pid, |q, k| {
            for (sid, v) in &w.persons[q.ix()].opinions {
                if let Ok(j) = active.binary_search(sid) { acc[j].0 += k * v; acc[j].1 += k; }
            }
        });
        let mut sense: Vec<Sensed> = Vec::with_capacity(active.len());
        {
            let p = &w.persons[i];
            for (j, sid) in active.iter().enumerate() {
                let (sum, weight) = acc[j];
                sense.push(Sensed { sid: *sid, heard: if weight > 0.0 { sum / weight } else { 0.0 }, weight, own: p.opinion(*sid).unwrap_or(0.0) });
            }
            // What was thought of statutes struck lately, as it was last heard.
            sense.extend(p.mind.sense.iter().filter(|s| active.binary_search(&s.sid).is_err() && remembered(w, s.sid)).copied());
        }
        w.persons[i].mind.sense = sense;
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
        let live: Vec<f32> = w.persons.iter().map(|p| decide::perceived_approval(&w, p.id, sid)).collect();
        // A statute new to them: everyone grown hears about it the first night, whoever's turn it is.
        nightly(&mut w);
        for p in w.persons.iter().filter(|p| p.age_on(w.day()) >= ADULT_AGE) {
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
