//! What is left of the old shared psychology.
//!
//! Every decision is the chooser's expected net present utility (`npu`): what an option does to the parts of their
//! wellbeing, weighed by their own preferences, held as long as they look ahead. The hand-set weighings that once
//! lived here (coin's dearness against a cushion, conscience and fear weights, sanctions as so many days' income,
//! venture horizons, the bars and wobbles of reporting, enforcing, convicting, framing, bribing, challenging,
//! striking and protesting) are gone. What stays:
//!
//!  * **care for others** (`regard`): a person's own preferences, read off how they stand to the other - kin and
//!    household by their weight on family, anyone else by their weight on community times how they like them;
//!  * **what people take the town to think** of a statute and how far they take it to be kept (`circle`,
//!    `perceived_approval`, `perceived_flout`): beliefs, each voice heard counting as much as they care for whoever
//!    says it, their own view counting as they care for themselves;
//!  * **the decisions of systems not yet rebuilt** (law, enforcement, courts, politics, banks, ventures): nobody
//!    takes them until their step brings them back. Each is a one-line "no" kept so its callers and their old
//!    tests still build: nobody breaks a rule, reports, enforces, convicts, frames, bribes or takes a bribe,
//!    challenges or strikes down a statute, joins a coalition or a protest, moves the money, lends, or ventures.
use crate::statute::{Sanction, Statute};
use crate::types::*;

/// A person's measured income a day, from every source (`Income::avg`), in coins; a fact about them, no rule. What
/// the systems not yet rebuilt read a coin amount against. Guarded only against a zero divisor.
pub fn daily_scale(w: &World, pid: PersonId) -> f32 { w.person(pid).income.avg.max(f32::MIN_POSITIVE) }

/// Coin weighs with a person only as `npu` measures it (`npu::mv`); there is no second scale. Kept so the old
/// tests of the cushion build: always 1.
pub fn dearness(_: &World, _: PersonId) -> f32 { 1.0 }

/// A person's standing view of a statute, -1..=1 (0 if they have none).
pub fn opinion(w: &World, pid: PersonId, sid: StatuteId) -> f32 {
    w.person(pid).opinion(sid).unwrap_or(0.0)
}

// ------------------------------------------------------------ what the town is taken to think

/// The people a person hears from, each with how much their voice counts to them: as much as they care for them
/// (`regard`) - their household, close kin living elsewhere, friends. Each is named once, never themselves, and
/// only those they care for at all. Bounded by the household, a handful of kin and the friends list.
pub fn circle(w: &World, pid: PersonId, mut f: impl FnMut(PersonId, f32)) {
    let Some(me) = w.persons.get(pid.ix()) else { return };
    let mut said: Vec<PersonId> = Vec::new();
    let mut hear = |q: PersonId, said: &mut Vec<PersonId>| {
        if q == pid || said.contains(&q) || !w.persons.get(q.ix()).is_some_and(|x| x.present) { return; }
        let k = regard(w, pid, q);
        if k > 0.0 { said.push(q); f(q, k); }
    };
    if let Some(h) = w.households.get(me.household.ix()) { for &m in &h.members { hear(m, &mut said); } }
    for q in [me.spouse, me.mother, me.father].into_iter().flatten() { hear(q, &mut said); }
    for &q in &me.children { hear(q, &mut said); }
    for fr in &me.friends { hear(fr.id, &mut said); }
}

/// What the people a person hears from think of a statute: the weighted mean of their views, and the weight of
/// those voices together (0 when none of them has a view). Walks `circle`.
pub fn heard(w: &World, pid: PersonId, sid: StatuteId) -> (f32, f32) {
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    circle(w, pid, |q, k| if let Some(v) = w.persons[q.ix()].opinion(sid) { sum += k * v; weight += k; });
    (if weight > 0.0 { sum / weight } else { 0.0 }, weight)
}

/// Their own view (weighed as they weigh themselves, `regard` of 1) and what they have heard, put together.
pub fn blend(own: f32, heard: f32, weight: f32) -> f32 {
    ((own + weight.max(0.0) * heard) / (1.0 + weight.max(0.0))).clamp(-1.0, 1.0)
}

/// What this person takes the town at large to think of a statute, -1..=1: their own view and what they last heard
/// (`life::Mind::sense`); a statute they have heard nothing of, they take the town to see as they do.
pub fn perceived_approval(w: &World, pid: PersonId, sid: StatuteId) -> f32 {
    let Some(p) = w.persons.get(pid.ix()) else { return 0.0 };
    match p.mind.sense.iter().find(|s| s.sid == sid) {
        Some(s) => blend(p.opinion(sid).unwrap_or(s.own), s.heard, s.weight),
        None => opinion(w, pid, sid).clamp(-1.0, 1.0),
    }
}

/// How far this person takes a statute to be broken around them, 0..=1: the share of what they know of - their own
/// recent conduct, those they hear from (as last heard), the breaches they have seen - that is breaking it.
pub fn perceived_flout(w: &World, pid: PersonId, sid: StatuteId) -> f32 {
    let Some(p) = w.persons.get(pid.ix()) else { return 0.0 };
    let (broke, seen) = p.mind.witnessed.iter().find(|e| e.sid == sid).map(|e| (e.broke.min(1.0), e.seen)).unwrap_or((0.0, 0.0));
    let (ring_broke, ring) = p.mind.sense.iter().find(|s| s.sid == sid).map(|s| (s.ring_broke, s.ring)).unwrap_or((0.0, 0.0));
    ((broke + ring_broke + seen) / (1.0 + ring + seen)).clamp(0.0, 1.0)
}

/// How much `a` cares what happens to `b`, 0..=1: wholly for themselves; for their household and close kin as much
/// as they care for family (`Pref::Family`); for anyone else as much as they care for community
/// (`Pref::Community`) times how much they like them (their affinity, none for a stranger).
pub fn regard(w: &World, a: PersonId, b: PersonId) -> f32 {
    if a == b { return 1.0; }
    let (pa, pb) = (w.person(a), w.person(b));
    let kin = pa.household == pb.household || pa.spouse == Some(b) || pa.mother == Some(b) || pa.father == Some(b) || pa.children.contains(&b) || pb.children.contains(&a);
    if kin { pa.prefs[Pref::Family] } else { pa.prefs[Pref::Community] * pa.affinity(b).max(0.0) }
}

// ------------------------------------------------------------ not yet rebuilt: nobody acts

/// Law (inert until the law's step): what a sanction costs is measured by the futures once it is rebuilt; until
/// then only its fine, in coins, is known.
pub fn sanction_cost(_: &World, _: PersonId, _: &Sanction, fine: f32) -> f32 { fine.max(0.0) }
pub fn duty(_: &World, _: PersonId, _: StatuteId) -> f32 { 0.0 }
pub fn would_break(_: &mut World, _: PersonId, _: StatuteId, _: f32, _: f32, _: f32) -> bool { false }
// Enforcement and the courts (inert until their step).
pub fn report_score(_: &World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: f32) -> f32 { 0.0 }
pub fn would_report(_: &mut World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: f32) -> bool { false }
pub fn report_propensity(_: &World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: f32) -> f32 { 0.0 }
pub fn would_report_unknown(_: &mut World, _: PersonId, _: StatuteId, _: f32, _: f32) -> bool { false }
pub fn report_propensity_unknown(_: &World, _: PersonId, _: StatuteId, _: f32, _: f32) -> f32 { 0.0 }
#[allow(clippy::too_many_arguments)]
pub fn enforce_score(_: &World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: f32, _: f32, _: f32) -> f32 { 0.0 }
#[allow(clippy::too_many_arguments)]
pub fn would_enforce(_: &mut World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: f32, _: f32, _: f32) -> bool { false }
#[allow(clippy::too_many_arguments)]
pub fn enforce_propensity(_: &World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: f32, _: f32, _: f32) -> f32 { 0.0 }
pub fn lenience(_: &World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: bool) -> f32 { 0.0 }
pub fn would_convict(_: &mut World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: bool, _: f32) -> bool { false }
pub fn convict_propensity(_: &World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: f32) -> f32 { 0.0 }
pub fn reprisal(_: &World, _: PersonId) -> f32 { 0.0 }
#[allow(clippy::too_many_arguments)]
pub fn frame_score(_: &World, _: PersonId, _: PersonId, _: StatuteId, _: f32, _: f32, _: f32, _: f32) -> f32 { 0.0 }
pub fn would_frame(_: &mut World, _: f32) -> bool { false }
pub fn bribe_offer(_: &World, _: PersonId, _: f32) -> f32 { 0.0 }
pub fn would_bribe(_: &mut World, _: PersonId, _: f32, _: f32, _: f32, _: f32, _: Option<StatuteId>) -> bool { false }
pub fn would_take_bribe(_: &mut World, _: PersonId, _: f32, _: f32, _: f32, _: Option<StatuteId>) -> bool { false }
pub fn would_challenge(_: &mut World, _: PersonId, _: StatuteId, _: f32, _: f32) -> bool { false }
pub fn would_strike(_: &mut World, _: PersonId, _: &Statute, _: &crate::law::Offends) -> bool { false }
// Politics and money (inert until their step): forecasts are read as they are given, nobody moves.
pub fn felt_change(_: f32) -> f32 { 0.0 }
pub fn perceive(_: &mut World, _: PersonId, delta: f32) -> f32 { delta }
pub fn coalition_worth(_: &World, _: PersonId, _: f32, _: f32) -> f32 { 0.0 }
pub fn investiture_vote(_: &World, _: PersonId, _: PersonId, _: f32, _: bool) -> Option<bool> { None }
pub fn monetary_stance(_: &mut World, _: PersonId, _: f32) -> f32 { 0.0 }
/// Protest (inert until politics' step): nobody goes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Protest;
impl Protest { pub fn goes(&self) -> bool { false } }
pub fn grievance(_: &World, _: PersonId) -> f32 { 0.0 }
pub fn protest_weighing(_: &World, _: PersonId, _: f32, _: Option<(StatuteId, f32)>, _: f32, _: f32, _: u8) -> Protest { Protest }
// Lending, ventures and research (inert until their step).
pub fn venture_value(_: &World, _: PersonId, _: f32, _: f32, _: f32) -> f32 { 0.0 }
pub fn would_venture(_: &mut World, _: PersonId, _: f32, _: f32, _: f32, _: f32) -> bool { false }
pub fn lending_value(_: &World, _: PersonId, _: f32, _: f32, _: f32, _: f32) -> f32 { 0.0 }
pub fn lending_rate(_: &World, _: PersonId, _: f32, _: f32, _: f32) -> f32 { f32::INFINITY }
pub fn public_default_risk(_: &World, _: Option<PersonId>, _: f32, _: f32, _: f32, _: f32) -> f32 { 1.0 }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statute::Action;
    use crate::testkit::*;

    /// How often something comes out true over many throws of the dice.
    fn rate(w: &mut World, mut f: impl FnMut(&mut World) -> bool) -> f32 { (0..400).filter(|_| f(w)).count() as f32 / 400.0 }

    #[test]
    fn a_day_of_coin_is_everything_that_comes_in() {
        let (mut w, t) = tiny_world();
        assert!(w.person(t.idle).jobs.is_empty());
        w.person_mut(t.idle).income.avg = 0.0;
        assert_eq!(daily_scale(&w, t.idle), w.day_wage()); // nothing coming in: the going day's wage
        w.person_mut(t.idle).income.avg = 3.0 * w.day_wage(); // rents, say: no engagement needed
        assert_eq!(daily_scale(&w, t.idle), 3.0 * w.day_wage());
        let h = w.person(t.idle).household;
        w.households[h.ix()].money = 0.0;
        assert_eq!(dearness(&w, t.idle), 4.0);
        w.households[h.ix()].money = 1e6;
        assert_eq!(dearness(&w, t.idle), 1.0);
    }

    #[test]
    fn rules_are_broken_for_gain_and_kept_for_fear_or_conscience() {
        let (mut w, t) = tiny_world();
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "decree");
        let day = w.day_wage();
        assert!(!would_break(&mut w, t.tenant, sid, 0.0, 0.0, 0.0));
        w.person_mut(t.tenant).prefs[Pref::Conformity] = 0.0;
        assert!(rate(&mut w, |w| would_break(w, t.tenant, sid, day, 0.0, 0.0)) > 0.95); // nothing to fear, no scruple
        assert!(rate(&mut w, |w| would_break(w, t.tenant, sid, day, 1.0, 50.0 * day)) < 0.05); // certain ruin
        w.person_mut(t.tenant).prefs[Pref::Conformity] = 1.0;
        w.person_mut(t.tenant).trust = 1.0;
        w.person_mut(t.tenant).set_opinion(sid, 1.0);
        assert!(rate(&mut w, |w| would_break(w, t.tenant, sid, 0.2 * day, 0.0, 0.0)) < 0.05); // conscience alone holds
        let s = Sanction { fine: "0".into(), jail_days: 2.0, exile: true, ..Default::default() };
        assert!(sanction_cost(&w, t.tenant, &s, 10.0) > 10.0 + 40.0 * daily_scale(&w, t.tenant));
    }

    #[test]
    fn what_the_town_thinks_is_read_off_those_one_deals_with() {
        let (mut w, t) = tiny_world();
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "decree");
        let me = t.tenant;
        let mut circle_of = Vec::new();
        circle(&w, me, |q, k| circle_of.push((q, k)));
        // Household, friends, workmates: each once, never themselves.
        assert!(circle_of.iter().any(|(q, k)| *q == t.two_jobs && *k == 1.0), "{circle_of:?}");
        assert!(circle_of.iter().any(|(q, _)| *q == t.idle));
        assert!(!circle_of.iter().any(|(q, _)| *q == me));
        let mut seen: Vec<PersonId> = circle_of.iter().map(|(q, _)| *q).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), circle_of.len());
        // The town is for it, and says so in its statistics; everyone the tenant deals with is against it.
        for i in 0..w.persons.len() { w.persons[i].set_opinion(sid, 0.8); }
        for (q, _) in &circle_of { w.person_mut(*q).set_opinion(sid, -1.0); }
        w.person_mut(me).set_opinion(sid, 0.0);
        w.statutes.iter_mut().find(|s| s.id == sid).unwrap().stats.approval = 0.8;
        // Until they have heard anyone on it, they take the town to think as they do.
        assert_eq!(perceived_approval(&w, me, sid), 0.0);
        crate::life::hear(&mut w, me);
        let against = perceived_approval(&w, me, sid);
        assert!(against < -0.5, "{against}");
        let held_down = duty(&w, me, sid);
        // The same town, the same statistics, but a circle that is for it: they feel the rule has the town behind it.
        for (q, _) in &circle_of { w.person_mut(*q).set_opinion(sid, 1.0); }
        crate::life::hear(&mut w, me);
        assert!(perceived_approval(&w, me, sid) > 0.5);
        assert!(duty(&w, me, sid) > held_down * 1.3, "{} vs {held_down}", duty(&w, me, sid));
        // Someone who hears no view from anyone takes the town to think as they do.
        for (q, _) in &circle_of { w.person_mut(*q).opinions.clear(); }
        w.person_mut(me).set_opinion(sid, -0.6);
        crate::life::hear(&mut w, me);
        assert!((perceived_approval(&w, me, sid) + 0.6).abs() < 1e-5);
        // With few voices their own view weighs most; with many, what they hear.
        w.person_mut(t.two_jobs).set_opinion(sid, 1.0);
        crate::life::hear(&mut w, me);
        let one = perceived_approval(&w, me, sid);
        assert!(one > -0.6 && one < 0.2, "{one}");
    }

    #[test]
    fn how_far_a_rule_is_kept_is_read_off_those_one_deals_with_and_sees() {
        let (mut w, t) = tiny_world();
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "decree");
        let me = t.tenant;
        for p in w.persons.iter_mut() { p.set_opinion(sid, 0.5); }
        // The town's books say everyone breaks it; nobody the tenant knows does, and they have seen nobody do it.
        w.statutes.iter_mut().find(|s| s.id == sid).unwrap().stats.flout_rate = 1.0;
        crate::life::hear(&mut w, me);
        assert_eq!(perceived_flout(&w, me, sid), 0.0);
        let kept = duty(&w, me, sid);
        // Someone in their household breaks it: once they have heard, they take it to be broken around them.
        crate::life::broke(&mut w, t.two_jobs, sid);
        assert_eq!(perceived_flout(&w, me, sid), 0.0);
        crate::life::hear(&mut w, me);
        let heard = perceived_flout(&w, me, sid);
        assert!(heard > 0.1 && heard < 0.6, "{heard}");
        // They see it broken in the street, twice: more yet.
        crate::life::saw(&mut w, me, sid);
        crate::life::saw(&mut w, me, sid);
        let seen = perceived_flout(&w, me, sid);
        assert!(seen > heard + 0.1, "{seen} vs {heard}");
        // And they break it themselves: their own conduct is the prior.
        crate::life::broke(&mut w, me, sid);
        assert!(perceived_flout(&w, me, sid) > seen);
        // A rule seen broken binds less.
        assert!(duty(&w, me, sid) < kept * 0.8, "{} vs {kept}", duty(&w, me, sid));
        // Nobody else's record moved: those who know nothing of it still take it to be kept.
        let stranger = w.persons.iter().map(|p| p.id).find(|q| { let mut c = false; circle(&w, *q, |x, _| c |= x == me || x == t.two_jobs); !c && *q != me && *q != t.two_jobs }).unwrap();
        crate::life::hear(&mut w, stranger);
        assert_eq!(perceived_flout(&w, stranger, sid), 0.0);
    }

    #[test]
    fn people_care_most_for_their_own() {
        let (w, t) = tiny_world();
        assert_eq!(regard(&w, t.owner, t.owner), 1.0);
        assert!(regard(&w, t.owner, t.child) > regard(&w, t.owner, t.tenant));
        assert!(regard(&w, t.owner, t.spouse) >= 0.5);
    }

    #[test]
    fn witnesses_and_enforcers_lean_as_their_views_and_ties_lean() {
        let (mut w, t) = tiny_world();
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "decree");
        let day = w.day_wage();
        assert!(!would_report(&mut w, t.tenant, t.tenant, sid, 100.0, 1.0));
        let stranger = report_propensity(&w, t.owner, t.tenant, sid, 0.0, 5.0 * day);
        let own_child = report_propensity(&w, t.owner, t.child, sid, 0.0, 5.0 * day);
        assert!(own_child <= stranger);
        assert!(report_score(&w, t.owner, t.tenant, sid, 5.0 * day, day) > report_score(&w, t.owner, t.tenant, sid, 0.0, day));
        w.person_mut(t.official).set_opinion(sid, -1.0);
        let hates = enforce_score(&w, t.official, t.tenant, sid, 0.0, 0.0, 0.0, day);
        w.person_mut(t.official).set_opinion(sid, 1.0);
        let likes = enforce_score(&w, t.official, t.tenant, sid, 0.0, 0.0, 0.0, day);
        assert!(likes > hates);
        assert!(enforce_score(&w, t.official, t.tenant, sid, 0.0, 1.0, 10.0 * day, day) > likes); // watched, they act
        assert!(lenience(&w, t.official, t.tenant, sid, day, true) > lenience(&w, t.official, t.tenant, sid, day, false));
        assert!(convict_propensity(&w, t.official, t.tenant, sid, day, 0.5) > 0.5);
        // Framing someone who can hit back is worth less than framing someone who cannot.
        assert!(reprisal(&w, t.official) > reprisal(&w, t.idle));
    }

    #[test]
    fn any_official_can_be_offered_coin_and_may_take_it() {
        let (mut w, t) = tiny_world();
        let day = w.day_wage();
        let h = w.person(t.owner).household;
        w.households[h.ix()].money = 1000.0 * day;
        assert!((bribe_offer(&w, t.owner, 10.0 * day) - 4.5 * day).abs() < 1e-3);
        assert!(!would_bribe(&mut w, t.owner, day, 2.0 * day, 0.0, 0.0, None)); // paying more than it is worth
        w.person_mut(t.owner).prefs[Pref::Conformity] = 0.0;
        assert!(rate(&mut w, |w| would_bribe(w, t.owner, 20.0 * day, 5.0 * day, 0.0, 0.0, None)) > 0.9);
        assert!(rate(&mut w, |w| would_bribe(w, t.owner, 20.0 * day, 5.0 * day, 1.0, 500.0 * day, None)) < 0.1);
        // The official: greedy, unscrupled and unwatched takes; upright or watched does not.
        w.person_mut(t.official).prefs[Pref::Conformity] = 0.0;
        w.person_mut(t.official).prefs[Pref::Wealth] = 1.0;
        assert!(rate(&mut w, |w| would_take_bribe(w, t.official, 5.0 * day, 0.0, 0.0, None)) > 0.9);
        assert!(rate(&mut w, |w| would_take_bribe(w, t.official, 5.0 * day, 1.0, 500.0 * day, None)) < 0.1);
        w.person_mut(t.official).prefs[Pref::Conformity] = 1.0;
        w.person_mut(t.official).prefs[Pref::Fairness] = 1.0;
        w.person_mut(t.official).trust = 1.0;
        assert!(rate(&mut w, |w| would_take_bribe(w, t.official, 0.2 * day, 0.0, 0.0, None)) < 0.1);
        assert!(!would_take_bribe(&mut w, t.official, 0.0, 0.0, 0.0, None));
    }

    #[test]
    fn judges_strike_when_bound_and_unafraid() {
        let (mut w, t) = tiny_world();
        let charter = crate::law::enact(&mut w, Statute::draft("Charter", vec![]), "referendum");
        let sid = crate::law::enact(&mut w, ban(Action::Protest, "true", 5.0), "decree");
        let s = w.statute(sid).unwrap().clone();
        let off = crate::law::Offends { ground: crate::law::Ground::Right { statute: charter, clause: 0, name: "assembly".into() }, clause_ix: 0 };
        let j = t.official;
        w.person_mut(j).prefs[Pref::Conformity] = 1.0;
        w.person_mut(j).trust = 1.0;
        w.person_mut(j).set_opinion(sid, -1.0);
        assert!(rate(&mut w, |w| would_strike(w, j, &s, &off)) > 0.9);
        w.person_mut(j).prefs[Pref::Conformity] = 0.0;
        w.person_mut(j).set_opinion(sid, 1.0);
        assert!(rate(&mut w, |w| would_strike(w, j, &s, &off)) < 0.1);
        // Someone a statute costs dearly sues; someone it costs nothing does not.
        let day = w.day_wage();
        assert!(!would_challenge(&mut w, t.tenant, sid, 0.0, day));
        assert!(rate(&mut w, |w| would_challenge(w, t.tenant, sid, 2.0 * day, day)) > 0.9);
    }

    #[test]
    fn forecasts_are_read_through_a_fog() {
        let (mut w, t) = tiny_world();
        assert!((felt_change(0.5) + felt_change(-0.5)).abs() < 1e-6);
        w.settings.forecast_noise = 0.0;
        w.person_mut(t.tenant).prefs[Pref::Patience] = 1.0;
        assert!((perceive(&mut w, t.tenant, 0.2) - 0.2).abs() < 1e-6);
        w.person_mut(t.tenant).prefs[Pref::Patience] = 0.0;
        assert!((perceive(&mut w, t.tenant, 0.2) - 0.12).abs() < 1e-6);
    }
}
