//! What each person takes the town to think of the statutes it lives under (`Mind::sense`), how far they take
//! those around them to keep each, and how those around them fare (`Mind::fellows`). Nobody reads the town's mind
//! or its books: they hear what the people they deal with think (`decide::circle`: household, kin, friends, those
//! they work beside), what those people have done and seen, and how they are; and they keep it, refreshing it every
//! few nights. `decide::perceived_approval` and `decide::perceived_flout` put it together with their own view and
//! their own record whenever a decision needs it. A statute they have not yet heard anyone on (one enacted today)
//! they take the town to see as they do, until the night.
use super::{Fellows, Sensed, Witnessed};
use crate::decide;
use crate::types::*;

/// Nights between one person's catching up with what those around them think (staggered over people).
const REFRESH: u32 = 3;
/// Days after a statute is struck that what was thought of it at the end is still remembered (the span a drafter
/// looks back over for what was tried).
const REMEMBERED: i32 = 168;
/// Nightly fading of what someone did, saw or suffered under a statute (half gone in about ten days).
const FADE: f32 = 0.93;
/// What is left of a breach once it is forgotten.
const FORGOTTEN: f32 = 0.02;
/// Statutes whose breaches one person keeps track of.
const KEPT: usize = 16;
/// How much an offence someone tells of counts beside one of them breaking the rule themselves.
const HEARD: f32 = 0.5;
/// How much a neighbour under the same roof counts beside a friend of the closest kind, and how many are known.
const NEIGHBOUR: f32 = 0.3;
const NEIGHBOURS: usize = 6;
/// The most trouble one acquaintance's tales count for.
const TALES: f32 = 3.0;

/// The statutes in force, sorted, and each one's place among them by its id (ids are small: they count up).
struct InForce { active: Vec<StatuteId>, at: Vec<u32> }
impl InForce {
    fn ix(&self, sid: StatuteId) -> Option<usize> { self.at.get(sid.ix()).filter(|j| **j != u32::MAX).map(|j| *j as usize) }
}
fn in_force(w: &World) -> InForce {
    let mut active: Vec<StatuteId> = w.statutes.iter().filter(|s| s.is_active()).map(|s| s.id).collect();
    active.sort();
    let mut at = vec![u32::MAX; active.last().map(|s| s.ix() + 1).unwrap_or(0)];
    for (j, sid) in active.iter().enumerate() { at[sid.ix()] = j as u32; }
    InForce { active, at }
}

fn note(w: &mut World, pid: PersonId, sid: StatuteId, broke: f32, seen: f32) {
    let Some(p) = w.persons.get_mut(pid.ix()) else { return };
    let rec = &mut p.mind.witnessed;
    if let Some(e) = rec.iter_mut().find(|e| e.sid == sid) {
        e.broke += broke;
        e.seen += seen;
    } else if rec.len() < KEPT {
        rec.push(Witnessed { sid, broke, seen });
    }
}
/// This person broke a statute (the chain of enforcement tells, whether or not anyone saw).
pub fn broke(w: &mut World, pid: PersonId, sid: StatuteId) { note(w, pid, sid, 1.0, 0.0) }
/// This person saw a statute broken, or suffered by its breach.
pub fn saw(w: &mut World, pid: PersonId, sid: StatuteId) { note(w, pid, sid, 0.0, 1.0) }

/// What `hear_with` gathers for each statute in force: views heard (sum, weight), and breaches heard of (counted,
/// extra weight of tales).
type Acc = [f32; 4];

/// One person catches up with what those they deal with think of each statute in force, how far they keep each,
/// and how they fare. `acc` is scratch, as long as the statutes in force.
fn hear_with(w: &mut World, pid: PersonId, f: &InForce, acc: &mut [Acc]) {
    let day = w.day();
    for a in acc.iter_mut() { *a = [0.0; 4]; }
    let me = &w.persons[pid.ix()];
    let hh = me.household;
    let kin = |q: PersonId| me.spouse == Some(q) || me.mother == Some(q) || me.father == Some(q) || me.children.contains(&q);
    let (mut adults, mut fellows, mut fellows_w, mut trouble, mut trouble_w) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let tales = |q: &Person| (q.mind.witnessed.iter().map(|e| e.seen).sum::<f32>() + q.mind.robbed).min(TALES);
    decide::circle(w, pid, |q, k| {
        let o = &w.persons[q.ix()];
        for (sid, v) in &o.opinions {
            if let Some(j) = f.ix(*sid) { acc[j][0] += k * v; acc[j][1] += k; }
        }
        if o.age_on(day) >= ADULT_AGE {
            adults += k;
            for e in &o.mind.witnessed {
                let Some(j) = f.ix(e.sid) else { continue };
                let told = HEARD * e.seen.min(1.0);
                acc[j][2] += k * (e.broke.min(1.0) + told);
                acc[j][3] += k * told;
            }
        }
        if o.household != hh && !kin(q) { fellows += k * o.wellbeing.own; fellows_w += k; }
        trouble += k * tales(o);
        trouble_w += k;
    });
    // The neighbours under the same roof: seen on the stair, if not dealt with.
    if let Some(u) = w.home_unit_of(hh) {
        if let Some(b) = w.units.get(u.ix()).map(|x| x.building) {
            let mut n = 0;
            for &v in &w.buildings[b.ix()].units {
                if n >= NEIGHBOURS { break; }
                let Some(nh) = crate::housing::occupant(w, v).filter(|x| *x != hh) else { continue };
                let Some(o) = w.head_of(nh).map(|x| &w.persons[x.ix()]) else { continue };
                if kin(o.id) { continue; }
                fellows += NEIGHBOUR * o.wellbeing.own;
                fellows_w += NEIGHBOUR;
                trouble += NEIGHBOUR * tales(o);
                trouble_w += NEIGHBOUR;
                n += 1;
            }
        }
    }
    let remembered = |w: &World, sid: StatuteId| w.statute(sid).is_some_and(|s| !s.is_active() && s.repealed_day.is_some_and(|d| day - d < REMEMBERED));
    let p = &w.persons[pid.ix()];
    let mut sense: Vec<Sensed> = Vec::with_capacity(f.active.len());
    for (j, sid) in f.active.iter().enumerate() {
        let [sum, weight, broke, told] = acc[j];
        sense.push(Sensed { sid: *sid, heard: if weight > 0.0 { sum / weight } else { 0.0 }, weight, own: p.opinion(*sid).unwrap_or(0.0), ring_broke: broke, ring: adults + told });
    }
    // What was thought of statutes struck lately, as it was last heard.
    sense.extend(p.mind.sense.iter().filter(|s| f.active.binary_search(&s.sid).is_err() && remembered(w, s.sid)).copied());
    let fl = Fellows { wellbeing: if fellows_w > 0.0 { fellows / fellows_w } else { 0.0 }, weight: fellows_w, trouble: if trouble_w > 0.0 { trouble / trouble_w } else { 0.0 } };
    let m = &mut w.persons[pid.ix()].mind;
    m.sense = sense;
    m.fellows = fl;
}

/// This person catches up now with what those they deal with think of each statute in force (as each night does
/// for those due).
pub fn hear(w: &mut World, pid: PersonId) {
    if pid.ix() >= w.persons.len() { return; }
    let f = in_force(w);
    let mut acc = vec![[0.0; 4]; f.active.len()];
    hear_with(w, pid, &f, &mut acc);
}

/// Night: what everyone did and saw under each statute fades (and is let go once the statute is struck); those due
/// (every few nights, staggered) and anyone with a statute in force they have not yet heard about catch up with
/// what the people they deal with think of each statute in force, how they keep it and how they fare. Inside a
/// forecast only the second (a statute the fork brought in is heard about on its first night; nothing else is
/// refreshed there). Walks everyone's few breaches, and the people due, each over their circle.
pub fn nightly(w: &mut World) {
    let day = w.day();
    let fork = w.is_fork();
    let f = in_force(w);
    for p in w.persons.iter_mut() {
        if p.mind.witnessed.is_empty() { continue; }
        p.mind.witnessed.retain_mut(|e| {
            e.broke *= FADE;
            e.seen *= FADE;
            e.broke + e.seen > FORGOTTEN && f.ix(e.sid).is_some()
        });
    }
    let mut acc: Vec<Acc> = vec![[0.0; 4]; f.active.len()];
    for i in 0..w.persons.len() {
        let pid = PersonId(i as u32);
        {
            let p = &w.persons[i];
            if !p.present { continue; }
            let due = !fork && (day as u32).wrapping_add(pid.0) % REFRESH == 0;
            if !due && p.mind.sense.iter().filter(|s| f.ix(s.sid).is_some()).count() >= f.active.len() { continue; }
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
    fn how_others_fare_and_what_trouble_there_is_is_heard_from_those_one_deals_with() {
        let (mut w, t) = tiny_world();
        let me = t.tenant;
        let hh = w.person(me).household;
        let mut fellows = Vec::new();
        decide::circle(&w, me, |q, _| fellows.push(q));
        fellows.retain(|q| w.person(*q).household != hh);
        assert!(!fellows.is_empty());
        let strangers: Vec<PersonId> = w.persons.iter().map(|p| p.id).filter(|q| *q != me && w.person(*q).household != hh && !fellows.contains(q)).collect();
        assert!(!strangers.is_empty());
        for p in w.persons.iter_mut() { p.wellbeing.own = 0.5; }
        w.person_mut(me).wellbeing.own = 0.0;
        hear(&mut w, me);
        let community = |w: &World| crate::life::parts_now(w, me)[Pref::Community as usize];
        let security = |w: &World| crate::life::parts_now(w, me)[Pref::Security as usize];
        let (fare, safe) = (community(&w), security(&w));
        assert!(fare > 0.2, "{fare}");
        // Strangers faring badly, and the town's books full of offences: nothing they hear of.
        for q in &strangers { w.person_mut(*q).wellbeing.own = -1.0; }
        w.stats.offences = 10_000;
        w.stats.thefts = 10_000;
        hear(&mut w, me);
        assert_eq!(community(&w), fare);
        assert_eq!(security(&w), safe);
        // Those they deal with faring badly, and telling of offences they saw: they hear of both.
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "decree");
        for q in &fellows { w.person_mut(*q).wellbeing.own = -1.0; for _ in 0..3 { saw(&mut w, *q, sid); } }
        assert_eq!(community(&w), fare);
        hear(&mut w, me);
        assert!(community(&w) < fare - 0.3, "{} vs {fare}", community(&w));
        assert!(security(&w) < safe - 0.05, "{} vs {safe}", security(&w));
        // What they saw fades night by night, and is let go with the statute.
        let before = w.person(fellows[0]).mind.witnessed[0].seen;
        nightly(&mut w);
        assert!(w.person(fellows[0]).mind.witnessed[0].seen < before);
        crate::law::repeal(&mut w, sid, "decree");
        nightly(&mut w);
        assert!(w.person(fellows[0]).mind.witnessed.is_empty());
    }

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
