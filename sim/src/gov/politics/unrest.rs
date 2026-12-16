//! Protest, uprising and what comes after.
//!
//! Nobody is a rebel by nature. A person goes to the square when they hold something against the government - a
//! statute they have found bad to live under, or a government they have lost trust in (for a life gone worse under
//! it, punishment under rules they reject, promises not kept) - and it is worth an afternoon to them to say so: it
//! takes nerve, less of it the more people are already out (though one more adds less to a crowd the bigger it is);
//! it costs the afternoon, and for anyone with work to go to their pay, which weighs heaviest on those with least
//! put by; and days in the square that come to nothing wear down the heart for it, which comes back only slowly at
//! home, or at once when a change they stood out for comes about. The weighing is `decide::protest_weighing`; this module gathers what goes into it.
//!
//! Going further is a different decision. When a large part of the town has been out for days, each of them weighs
//! it: what they would gain if the statutes the crowd holds against the government were struck, against the danger
//! of facing the watch (its might, `enforce::force_of`, against the crowd's) and their dislike of upheaval. Only if
//! enough of the town would go through with it does it rise. Every enforcer then chooses a side by their own lights
//! - pay, duty, their own view of the statutes, regard for those in the crowd, fear - and numbers and arms decide
//! it. If the government falls, the rebels strike the statutes most of them hold against it, turn out those they
//! blame (the player among them, who then holds nothing and watches, or lives on as the person they play), and - if
//! a seat of power stands empty - their most-regarded figure settles the constitution as suits what they care about.
use super::super::SeatRef;
use super::*;
use crate::polity::Actor;
use crate::statute::*;
use crate::{decide, demography, enforce, law, scope};
use std::cmp::Ordering;

/// Share of adults out in protest that counts as the town being in the streets.
pub const UPRISING_SHARE: f32 = 0.25;
/// Consecutive such days before those in the square ask themselves whether to go further.
pub const UPRISING_DAYS: u32 = 3;
/// Share of adults who must be ready to go further before the town rises.
pub const RISING_SHARE: f32 = 0.2;
/// Below this share of adults a rising melts away.
const FIZZLE_SHARE: f32 = 0.1;
/// A view of a statute below minus this is something held against the government.
pub const GRUDGE: f32 = 0.35;
/// What an unarmed townsperson brings to a confrontation, beside an enforcer's `enforce::force_of`.
const CROWD_FORCE: f32 = 0.2;
/// What is left each day at home of the sense that standing out came to nothing (about a fortnight to halve).
const VAIN_FADE: f32 = 0.95;
/// Statutes the rebels strike if they win, at most.
const MAX_STRUCK: usize = 6;
/// What the day of a rising and the weeks after cost someone who cares wholly for safety or for continuity.
const UPHEAVAL: f32 = 0.03;
/// What someone of ordinary nerve who finds the government wholly rightful reckons they put at hazard by pulling it down.
const HAZARD: f32 = 0.2;

// ------------------------------------------------------------ what a person holds against the government

/// How far they have fallen below the life they were used to (`life::Mind::base`).
fn fallen(per: &Person) -> f32 { if per.mind.seen { (per.mind.base - per.wellbeing.total).max(0.0) } else { 0.0 } }

pub fn grievance(w: &World, p: PersonId) -> f32 { decide::grievance(w, p) }

/// A person's view of a statute in force, as far as it can be held against the government: their opinion (`life`),
/// or failing one the plain record of what it has taken from or given them.
pub fn held_view(w: &World, p: PersonId, s: &Statute) -> Option<f32> {
    let per = w.person(p);
    if let Some(o) = per.opinion(s.id) { return Some(o); }
    let l = law::lived_impact(w, p, s.id);
    (l != 0.0).then(|| (2.0 * l / decide::daily_scale(w, p)).tanh())
}

/// The statutes in force a person holds against the government, with how strongly (0..=1), worst first.
pub fn grudges(w: &World, p: PersonId) -> Vec<(StatuteId, f32)> {
    if p.ix() >= w.persons.len() { return Vec::new(); }
    let mut v: Vec<(StatuteId, f32)> = w.statutes.iter().filter(|s| s.is_active()).filter_map(|s| held_view(w, p, s).filter(|x| *x < -GRUDGE).map(|x| (s.id, -x))).collect();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    v
}

/// What a person has to gain from a change of rules: how much they hold against the statutes in force, less what
/// they would lose with the offices they hold.
fn stake_in_change(w: &World, p: PersonId, held: &[(StatuteId, f32)]) -> f32 {
    let invested = w.polity.offices.iter().filter(|o| !o.abolished && o.holder == Some(Actor::Person(p)) && !o.def.powers.is_empty()).count() as f32;
    held.iter().map(|(_, g)| g).sum::<f32>() - invested
}

/// The day's reckoning for a person: grievance, their worst grudge and their stake in change.
fn mood(w: &mut World, p: PersonId) -> Mood {
    let day = w.day();
    let m = *mood_mut(w, p);
    if m.day == day { return m; }
    let held = grudges(w, p);
    let g = grievance(w, p);
    let stake = stake_in_change(w, p, &held);
    let (cause, weight) = held.first().map(|(s, x)| (Some(*s), *x)).unwrap_or((None, 0.0));
    let e = mood_mut(w, p);
    *e = Mood { day, grievance: g, cause, cause_weight: weight, stake, stints: if e.day == day { e.stints } else { 0 } };
    *e
}

fn crowd_share(w: &World) -> f32 {
    let adults = w.stats.adults.max(1) as f32;
    (w.gov.unrest.out_now as f32 / adults).max(0.7 * w.gov.unrest.share_yesterday).min(1.0)
}

/// The terms of `wants_to_protest` for a person with no outing yet today, against a crowd of `crowd`, given their
/// grudges (`grudges`). Reads nothing it would change.
pub fn weigh(w: &World, p: PersonId, crowd: f32, held: &[(StatuteId, f32)]) -> decide::Protest {
    decide::protest_weighing(w, p, decide::grievance(w, p), held.first().copied(), stake_in_change(w, p, held), crowd, 0)
}

/// The share of adults a crowd settles at, from the town's numbers as they stand and without stepping it: each adult
/// asked once, as on a working day, against the crowd so far (`weigh`). From an empty square (the crowd that
/// gathers of itself: those who need no company first, then those they embolden) and from a full one (whether a
/// crowd once out would stay out). Upper bounds: in the day some are at work late, or eat first, or the law stops them.
pub fn expected_crowd(w: &World) -> (f32, f32) {
    let adults: Vec<PersonId> = w.present_adults().into_iter().filter(|p| w.person(*p).jailed_until.is_none()).collect();
    if adults.is_empty() { return (0.0, 0.0); }
    let held: Vec<Vec<(StatuteId, f32)>> = adults.iter().map(|p| grudges(w, *p)).collect();
    let n = adults.len() as f32;
    let share_at = |s: f32| adults.iter().zip(&held).filter(|(p, h)| weigh(w, **p, s, h).goes()).count() as f32 / n;
    let settle = |mut s: f32| { for _ in 0..60 { let next = share_at(s); if (next - s).abs() < 0.5 / n { return next; } s = next; } s };
    (settle(0.0), settle(1.0))
}

pub fn wants_to_protest(w: &mut World, p: PersonId) -> bool {
    let Some(per) = w.persons.get(p.ix()) else { return false };
    if !per.present || per.jailed_until.is_some() || !w.is_adult(p) { return false; }
    if w.polity.player.possessing == Some(p) && !w.is_fork() {
        if w.gov.unrest.uprising.is_some() { if let Some(v) = w.polity.player.overrides.rebel { return v; } }
        if let Some(v) = w.polity.player.overrides.protest { return v; }
    }
    if per.civic.rebelling && w.gov.unrest.uprising.is_some() { return true; }
    let m = mood(w, p);
    let goes = decide::protest_weighing(w, p, m.grievance, m.cause.map(|s| (s, m.cause_weight)), m.stake, crowd_share(w), m.stints).goes();
    if goes {
        let first = m.stints == 0;
        let e = mood_mut(w, p);
        e.stints = e.stints.saturating_add(1);
        w.person_mut(p).civic.cause = m.cause;
        if first { w.gov.unrest.out_now += 1; }
    }
    goes
}

/// The share of adults who stood in the square yesterday against this statute.
pub fn protest_against(w: &World, sid: StatuteId) -> f32 { w.gov.unrest.causes.iter().find(|(s, _)| *s == sid).map(|(_, x)| *x).unwrap_or(0.0) }

/// The statutes a crowd holds against the government: those that at least half of them, each by their own view,
/// want gone - the most resented first. A statute most of them have no quarrel with is left alone.
pub fn opposed_statutes(w: &World, crowd: &[PersonId]) -> Vec<StatuteId> {
    if crowd.is_empty() { return Vec::new(); }
    let n = crowd.len() as f32;
    let mut v: Vec<(StatuteId, f32)> = w.statutes.iter().filter(|s| s.is_active()).filter_map(|s| {
        let views: Vec<f32> = crowd.iter().map(|p| held_view(w, *p, s).unwrap_or(0.0)).collect();
        let against = views.iter().filter(|x| **x < -GRUDGE).count() as f32;
        (against >= 0.5 * n).then(|| (s.id, views.iter().sum::<f32>() / n))
    }).collect();
    v.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    v.into_iter().take(MAX_STRUCK).map(|(s, _)| s).collect()
}

// ------------------------------------------------------------ the day's round

/// Morning: yesterday's outings have been counted; nobody is out yet today.
pub(super) fn morning(w: &mut World) {
    for per in w.persons.iter_mut() { per.civic.out_today = false; }
    w.gov.unrest.out_now = 0;
}

/// Night inside a forecast: who was out, nothing more.
pub(super) fn fork_night(w: &mut World) {
    let day = w.day();
    let (mut out, mut adults) = (0u32, 0u32);
    for per in w.persons.iter_mut().filter(|x| x.present && x.age_on(day) >= ADULT_AGE) {
        adults += 1;
        if per.civic.out_today || per.civic.protesting { out += 1; }
        per.civic.out_today = false;
    }
    w.gov.unrest.share_yesterday = out as f32 / adults.max(1) as f32;
    w.gov.unrest.out_now = 0;
}

/// Who was out today, against what, and for how many days running. Returns them.
fn tally(w: &mut World) -> Vec<PersonId> {
    let adults = w.present_adults();
    let n = adults.len().max(1) as f32;
    let mut outs = Vec::new();
    let mut causes: Vec<(StatuteId, f32)> = Vec::new();
    for p in &adults {
        let c = &w.person(*p).civic;
        if c.out_today || c.protesting || c.rebelling && w.gov.unrest.uprising.is_some() {
            // Whoever is out without having said against what is taken to be out against what they hold most against.
            let held = if c.cause.is_none() { grudges(w, *p).first().map(|(s, _)| *s) } else { None };
            let c = &mut w.person_mut(*p).civic;
            outs.push(*p);
            c.days_out += 1;
            c.vain += 1.0;
            c.cause = c.cause.or(held);
            if let Some(s) = c.cause { match causes.iter_mut().find(|(x, _)| *x == s) { Some(e) => e.1 += 1.0 / n, None => causes.push((s, 1.0 / n)) } }
        } else {
            let c = &mut w.person_mut(*p).civic;
            c.days_out = 0;
            c.cause = None;
            c.vain *= VAIN_FADE;
        }
    }
    causes.retain(|(s, _)| w.statute(*s).is_some_and(|x| x.is_active()));
    // Each who stood out against a statute remembers having done so (`life` asks, if it is struck, whether it counted).
    for p in &outs {
        if let Some(s) = w.person(*p).civic.cause.filter(|s| causes.iter().any(|(x, _)| x == s)) { crate::gov::note_act(w, *p, crate::gov::ActKind::Protested, s, true, true, None); }
    }
    causes.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    let u = &mut w.gov.unrest;
    u.share_yesterday = outs.len() as f32 / n;
    u.causes = causes;
    outs
}

/// Say in the chronicle what the crowd is out against: when a protest first reaches a size worth remarking, and
/// again if it doubles or a week passes.
fn remark(w: &mut World, outs: &[PersonId]) {
    let day = w.day();
    let adults = w.stats.adults.max(1) as f32;
    let Some((sid, share)) = w.gov.unrest.causes.first().copied() else { return };
    let n = (share * adults).round() as u32;
    if n < 3 || share < 0.05 { return; }
    if let Some((_, d, m)) = w.politics.noted.iter().find(|(s, _, _)| *s == sid).copied() { if day - d < 7 && n < 2 * m { return; } }
    w.politics.noted.retain(|(s, d, _)| *s != sid && day - *d < 28);
    w.politics.noted.push((sid, day, n));
    let title = w.statute(sid).map(|s| s.title.clone()).unwrap_or_default();
    let who: Vec<PersonId> = outs.iter().copied().filter(|p| w.person(*p).civic.cause == Some(sid)).take(20).collect();
    w.chronicle_about("unrest", format!("{n} townspeople stood in the square today against \"{title}\"."), who, Some(sid));
}

pub(super) fn night(w: &mut World) {
    let day = w.day();
    let outs = tally(w);
    w.gov.unrest.out_now = 0;
    if w.gov.unrest.uprising.is_some() { resolve(w, &outs); return; }
    remark(w, &outs);
    let share = w.gov.unrest.share_yesterday;
    w.gov.unrest.streak = if share >= UPRISING_SHARE { w.gov.unrest.streak + 1 } else { 0 };
    if w.gov.unrest.streak >= UPRISING_DAYS && day >= w.gov.unrest.quiet_until { consider(w, &outs); }
}

// ------------------------------------------------------------ rising

fn player_keeps_out(w: &World, p: PersonId) -> bool { w.polity.player.possessing == Some(p) && w.polity.player.overrides.rebel == Some(false) }
fn player_goes(w: &World, p: PersonId) -> bool { w.polity.player.possessing == Some(p) && w.polity.player.overrides.rebel == Some(true) }

/// Everyone on a watch payroll who could turn out tonight.
pub fn all_enforcers(w: &World) -> Vec<PersonId> {
    let mut v = enforce::enforcers_of(w, w.polity.town);
    v.retain(|p| w.persons.get(p.ix()).is_some_and(|x| x.present && x.jailed_until.is_none()));
    v
}

/// What a townsperson (or an enforcer gone over) brings to a confrontation.
fn weight_in_crowd(w: &World, p: PersonId, enforcers: &[PersonId]) -> f32 {
    if enforcers.contains(&p) { enforce::force_of(w, p) } else { (CROWD_FORCE * (1.0 + w.person(p).prefs[Pref::Risk])).max(enforce::force_of(w, p)) }
}

/// The crowd's strength against that of the enforcers who would stand by the government.
fn strengths(w: &World, crowd: &[PersonId], programme: &[StatuteId]) -> (f32, f32) {
    let enforcers = all_enforcers(w);
    let for_change: f32 = crowd.iter().map(|p| weight_in_crowd(w, *p, &enforcers)).sum();
    let for_regime: f32 = enforcers.iter().filter(|e| !crowd.contains(e) && loyalty(w, **e, programme, crowd) > 0.0).map(|e| enforce::force_of(w, *e)).sum();
    (for_change, for_regime)
}

/// What going through with it would be worth to one of the crowd: what striking the statutes the crowd holds
/// against the government would do for them (as they have lived them), and, as far as they hold the government to
/// blame, a way back to the life they were used to.
fn gain_from_rising(w: &World, p: PersonId, programme: &[StatuteId]) -> f32 { let (a, b) = gain_terms(w, p, programme); a + b }
/// The two parts of `gain_from_rising`: the statutes struck, and a way back to the life they were used to.
fn gain_terms(w: &World, p: PersonId, programme: &[StatuteId]) -> (f32, f32) {
    let lived: f32 = programme.iter().filter_map(|s| w.statute(*s)).filter_map(|s| held_view(w, p, s)).filter(|v| *v < 0.0).map(|v| decide::felt_change(-v)).sum();
    let per = w.person(p);
    (lived, 0.5 * fallen(per) * (1.0 - per.trust))
}

/// What it would cost them: the danger of the day itself - slight if the crowd is overwhelming or nobody will stand
/// against it, grave if the watch is likely to win - the upheaval, as far as they care for safety and for things
/// staying as they are, and the hazard of whatever government comes next, as far as they find this one rightful.
fn cost_of_rising(w: &World, p: PersonId, for_change: f32, for_regime: f32) -> f32 { let (a, b, c) = cost_terms(w, p, for_change, for_regime); a + b + c }
/// The three parts of `cost_of_rising`: the danger of the day, the upheaval, the hazard of what comes next.
fn cost_terms(w: &World, p: PersonId, for_change: f32, for_regime: f32) -> (f32, f32, f32) {
    let per = w.person(p);
    let wary = 1.7 - 1.3 * per.prefs[Pref::Risk];
    let danger = if for_regime <= 0.0 { 0.0 } else {
        let p_win = for_change / (for_change + for_regime);
        let killed_losing = (0.05 * for_regime / for_change.max(0.1)).clamp(0.02, 0.3);
        (p_win * 0.02 + (1.0 - p_win) * killed_losing) * (1.0 + per.wellbeing.total.max(-1.0)) * wary
    };
    (danger, UPHEAVAL * (per.prefs[Pref::Security] + per.prefs[Pref::Continuity]), HAZARD * per.trust * wary)
}

/// Were those out today asked to go further (as `consider` asks them, on the footing that all of them would): for
/// each, the statutes the crowd would strike, what striking them and a way back to the life they were used to
/// would be worth to them, and the danger, upheaval and hazard it would cost them. Reads nothing it would change.
pub fn rising_terms(w: &World, crowd: &[PersonId]) -> (Vec<StatuteId>, Vec<[f32; 5]>) {
    let programme = opposed_statutes(w, crowd);
    let (for_change, for_regime) = strengths(w, crowd, &programme);
    let terms = crowd.iter().map(|p| {
        let (g1, g2) = gain_terms(w, *p, &programme);
        let (c1, c2, c3) = cost_terms(w, *p, for_change, for_regime);
        [g1, g2, c1, c2, c3]
    }).collect();
    (programme, terms)
}

/// The square has been full for days. Each of those in it asks whether to go further; if enough would, it rises.
fn consider(w: &mut World, outs: &[PersonId]) {
    let day = w.day();
    let adults = w.present_adults().len().max(1) as f32;
    let crowd: Vec<PersonId> = outs.iter().copied().filter(|p| !player_keeps_out(w, *p)).collect();
    let programme = opposed_statutes(w, &crowd);
    let gains: Vec<(PersonId, f32)> = crowd.iter().map(|p| (*p, gain_from_rising(w, *p, &programme))).collect();
    // First on the footing that everyone here goes through with it; then again among those who said they would.
    let mut ready = crowd.clone();
    for _ in 0..2 {
        let (for_change, for_regime) = strengths(w, &ready, &programme);
        ready = gains.iter().filter(|(p, g)| ready.contains(p) && (*g > cost_of_rising(w, *p, for_change, for_regime) || player_goes(w, *p))).map(|(p, _)| *p).collect();
    }
    if (ready.len() as f32) < RISING_SHARE * adults || ready.is_empty() {
        w.gov.unrest.quiet_until = day + DAYS_PER_WEEK as i32;
        if w.gov.unrest.streak < UPRISING_DAYS + DAYS_PER_WEEK {
            let text = format!("For {} days the square has been full, but when it came to it only {} of the {} there were ready to go further than shouting.", w.gov.unrest.streak, ready.len(), crowd.len());
            w.chronicle_about("unrest", text, crowd.into_iter().take(20).collect(), None);
        }
        return;
    }
    for p in &ready {
        for s in &programme { crate::gov::note_act(w, *p, crate::gov::ActKind::Rose, *s, true, true, None); }
        w.person_mut(*p).civic.rebelling = true;
        w.note(*p, "politics", "We are done asking. Tomorrow we go to the square and do not go home.");
    }
    w.gov.unrest.uprising = Some(super::super::Uprising { began_day: day });
    w.gov.unrest.risings += 1;
    w.politics.programme = programme.clone();
    let town = w.town_name.clone();
    let titles: Vec<String> = programme.iter().filter_map(|s| w.statute(*s)).map(|s| format!("\"{}\"", s.title)).collect();
    let quarrel = if titles.is_empty() { "Their quarrel is with the government itself.".to_string() } else { format!("Their quarrel is with {}.", titles.join(", ")) };
    let text = format!("After {} days of crowds in the square, {town} has risen against its government: {} townspeople are in open revolt. {quarrel}", w.gov.unrest.streak, ready.len());
    w.chronicle_about("unrest", text, ready.into_iter().take(20).collect(), programme.first().copied());
}

fn stand_down(w: &mut World, quiet_days: i32) {
    let day = w.day();
    for per in w.persons.iter_mut() { per.civic.rebelling = false; per.civic.days_out = 0; }
    w.politics.programme.clear();
    let u = &mut w.gov.unrest;
    u.uprising = None;
    u.streak = 0;
    u.quiet_until = day + quiet_days;
}

/// Would this enforcer rather the government stood? Positive: they stand by it. Their pay, how bound they feel to
/// uphold the statutes the crowd wants gone and what they think of them, how rightful they find the government,
/// their regard for the people in the crowd, their fear of it, and wages owed them.
pub fn loyalty(w: &World, e: PersonId, opposed: &[StatuteId], crowd: &[PersonId]) -> f32 {
    let p = w.person(e);
    let pay = p.jobs.iter().map(|j| j.wage).fold(0.0, f32::max);
    let paid = (pay / w.stats.median_wage.max(0.1) - 0.8).clamp(-1.0, 2.0) * (0.5 + p.prefs[Pref::Wealth]) * 0.5;
    let (duty, view) = if opposed.is_empty() {
        (p.prefs[Pref::Conformity] * (0.3 + 0.7 * p.trust), 0.0)
    } else {
        let n = opposed.len() as f32;
        (opposed.iter().map(|s| decide::duty(w, e, *s)).sum::<f32>() / n, opposed.iter().filter_map(|s| w.statute(*s)).map(|s| held_view(w, e, s).unwrap_or(0.0)).sum::<f32>() / n)
    };
    let (dear, fear) = if crowd.is_empty() { (0.0, 0.0) } else {
        let adults = w.stats.adults.max(crowd.len() as u32).max(1) as f32;
        let sample: Vec<PersonId> = crowd.iter().copied().take(40).collect();
        (sample.iter().map(|r| decide::regard(w, e, *r)).sum::<f32>() / sample.len() as f32, (1.0 - p.prefs[Pref::Risk]) * crowd.len() as f32 / adults)
    };
    let owed = 0.15 * p.work.unpaid_days.min(4) as f32;
    paid + 0.6 * duty + 0.6 * view + (p.trust - 0.5) - 1.5 * dear - 0.5 * fear - owed
}

/// See `politics::follows`.
pub fn follows(w: &World, follower: PersonId, commander: PersonId) -> bool {
    if follower == commander { return true; }
    let (Some(f), Some(_)) = (w.persons.get(follower.ix()), w.persons.get(commander.ix())) else { return false };
    if !f.present { return false; }
    let regard = decide::regard(w, follower, commander);
    let loyal = loyalty(w, follower, &[], &[]);
    let g = grievance(w, follower);
    let cause = if w.polity.holds_any(Actor::Person(commander)) {
        0.4 * loyal - 0.5 * g + 0.3 * (f.prefs[Pref::Conformity] - 0.5)
    } else {
        0.6 * g - 0.3 * loyal + 0.4 * (f.prefs[Pref::Risk] - 0.5)
    };
    regard + cause > 0.0
}

/// Has this person still a quarrel worth standing in the square for?
fn has_quarrel(w: &World, p: PersonId) -> bool {
    let held = grudges(w, p);
    stake_in_change(w, p, &held) >= 0.0 && (!held.is_empty() || grievance(w, p) > 0.0)
}

/// The day after the town rose: who is still in it, and how it ends.
fn resolve(w: &mut World, outs: &[PersonId]) {
    let mut dice = w.dice(crate::rng::key("unrest.battle"), 0u64);
    let adults = w.present_adults();
    let rebels: Vec<PersonId> = adults.iter().copied().filter(|p| {
        let per = w.person(*p);
        if per.jailed_until.is_some() || player_keeps_out(w, *p) { return false; }
        if player_goes(w, *p) { return true; }
        // Those whose quarrel has been answered since yesterday go home.
        (per.civic.rebelling || outs.contains(p)) && has_quarrel(w, *p)
    }).collect();
    if (rebels.len() as f32) < FIZZLE_SHARE * adults.len().max(1) as f32 || rebels.is_empty() {
        w.chronicle("unrest", "The rising melted away: too few came back to the square, and by night the town was quiet.");
        stand_down(w, 7);
        return;
    }
    let mut opposed = opposed_statutes(w, &rebels);
    if opposed.is_empty() { opposed = w.politics.programme.iter().copied().filter(|s| w.statute(*s).is_some_and(|x| x.is_active())).collect(); }
    let (mut loyal, mut turned, mut aside) = (Vec::new(), Vec::new(), 0);
    for e in all_enforcers(w) {
        if rebels.contains(&e) { turned.push(e); continue; }
        let l = if w.polity.player.possessing == Some(e) { match w.polity.player.overrides.rebel { Some(true) => -1.0, Some(false) => 1.0, None => loyalty(w, e, &opposed, &rebels) } } else { loyalty(w, e, &opposed, &rebels) };
        if l > 0.0 { loyal.push(e); } else if l < -0.25 { turned.push(e); } else { aside += 1; }
    }
    let crowd: f32 = rebels.iter().filter(|r| !turned.contains(r)).map(|r| weight_in_crowd(w, *r, &[])).sum();
    let arms_with: f32 = turned.iter().map(|e| enforce::force_of(w, *e)).sum();
    let arms_against: f32 = loyal.iter().map(|e| enforce::force_of(w, *e)).sum();
    let luck = dice.range(0.85, 1.15);
    let (for_change, for_regime) = (crowd + arms_with, arms_against * luck);
    let won = for_change > for_regime;
    // Blood is shed only where both sides stood.
    let mut dead = Vec::new();
    if for_regime > 0.0 {
        let (losers, winners, ratio): (Vec<PersonId>, Vec<PersonId>, f32) = if won {
            (loyal.clone(), rebels.iter().chain(turned.iter()).copied().collect(), for_change / for_regime.max(0.1))
        } else {
            (rebels.iter().chain(turned.iter()).copied().collect(), loyal.clone(), for_regime / for_change.max(0.1))
        };
        let lose = (0.05 * ratio).clamp(0.02, 0.3);
        for p in losers { if dice.chance(lose) { dead.push(p); } }
        for p in winners { if dice.chance(0.02) { dead.push(p); } }
        dead.sort();
        dead.dedup();
    }
    for p in w.present() { w.person_mut(p).felt.disorder += 2.0; }
    let sides = format!("{} townspeople{} against {} of the watch{}", rebels.len(),
        if turned.is_empty() { String::new() } else { format!(", {} of the watch with them,", turned.len()) }, loyal.len(),
        if aside > 0 { format!("; {aside} of the watch stood aside") } else { String::new() });
    let killed = if dead.is_empty() { "Nobody was killed.".to_string() } else { format!("{} died: {}.", dead.len(), dead.iter().map(|p| w.person(*p).full_name()).collect::<Vec<_>>().join(", ")) };
    for p in &dead {
        w.person_mut(*p).felt.victimized += 10.0;
        demography::die(w, *p, "killed in the rising");
    }
    let fought = !loyal.is_empty();
    let rebels: Vec<PersonId> = rebels.into_iter().chain(turned).filter(|p| !dead.contains(p)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    if won {
        w.gov.unrest.toppled += 1;
        w.chronicle_about("unrest", format!("The rising carried the day: {sides}. {killed}"), rebels.iter().copied().take(20).collect(), None);
        for p in &rebels { for s in &opposed { crate::gov::note_act(w, *p, crate::gov::ActKind::Rose, *s, true, true, None); } }
        overthrow(w, &rebels, &opposed, fought);
        stand_down(w, 14);
    } else {
        w.chronicle_about("unrest", format!("The rising was put down: {sides}. {killed}"), rebels.iter().copied().take(20).collect(), None);
        suppress(w, &rebels);
        stand_down(w, 7);
    }
}

/// The one the rebels hold in highest regard.
fn leader_of(w: &World, rebels: &[PersonId]) -> Option<PersonId> {
    let few: Vec<PersonId> = rebels.iter().copied().take(60).collect();
    let mut best: Option<(PersonId, f32)> = None;
    for r in &few {
        let s: f32 = few.iter().filter(|q| *q != r).map(|q| decide::regard(w, *q, *r)).sum();
        if best.is_none_or(|(_, b)| s > b) { best = Some((*r, s)); }
    }
    best.map(|(p, _)| p)
}

/// Whom the rebels hold to blame: whoever proposed a statute they strike, the office that assented to it and the
/// body that voted it; where their quarrel is with the government as such, or it set the watch on them, those who
/// hold the power to decree or to command. Nobody who stood with the crowd is turned out.
fn blamed(w: &World, rebels: &[PersonId], opposed: &[StatuteId], fought: bool) -> (Vec<OfficeId>, Vec<BodyId>) {
    let with_crowd = |a: Option<Actor>| matches!(a, Some(Actor::Person(p)) if rebels.contains(&p));
    let mut offices: Vec<OfficeId> = Vec::new();
    let mut bodies: Vec<BodyId> = Vec::new();
    for s in opposed.iter().filter_map(|s| w.statute(*s)) {
        if let Some(a) = s.sponsor { offices.extend(w.polity.offices.iter().filter(|o| !o.abolished && o.holder == Some(a)).map(|o| o.id)); }
        let how = s.passed_by.to_lowercase();
        if how.contains("decree") && s.sponsor.is_none() {
            offices.extend(w.polity.offices.iter().filter(|o| !o.abolished && o.def.powers.contains(&Power::Decree) && w.polity.within(s.jur, o.jur)).map(|o| o.id));
        }
        for b in w.polity.bodies.iter().filter(|b| !b.abolished && w.polity.within(s.jur, b.jur) && how.contains(&b.def.name.to_lowercase())) { bodies.push(b.id); }
        for o in w.polity.offices.iter().filter(|o| !o.abolished && w.polity.within(s.jur, o.jur) && how.contains("assent") && how.contains(&o.def.name.to_lowercase())) { offices.push(o.id); }
    }
    let trust = rebels.iter().map(|p| w.person(*p).trust).sum::<f32>() / rebels.len().max(1) as f32;
    if opposed.is_empty() || fought || trust < 0.25 {
        offices.extend(w.polity.offices.iter().filter(|o| !o.abolished && o.def.powers.iter().any(|p| matches!(p, Power::Decree | Power::Command))).map(|o| o.id));
    }
    offices.retain(|o| { let o = w.polity.office(*o); o.holder.is_some() && !with_crowd(o.holder) });
    offices.sort();
    offices.dedup();
    bodies.sort();
    bodies.dedup();
    (offices, bodies)
}

fn actor_name(w: &World, a: Actor) -> String { match a { Actor::Player => "the player".into(), Actor::Person(p) => w.get_person(p).map(|x| x.full_name()).unwrap_or_default() } }

/// The government has fallen - as much of it as the rebels hold to blame.
fn overthrow(w: &mut World, rebels: &[PersonId], opposed: &[StatuteId], fought: bool) {
    w.gov.unrest.share_yesterday = 0.0;
    let (vacated, bodies) = blamed(w, rebels, opposed, fought);
    let player_held = w.polity.holds_any(Actor::Player);
    for o in &vacated { super::super::seat(w, *o, None, "overthrown in the rising"); }
    for b in &bodies {
        let name = w.polity.body(*b).def.name.clone();
        let out: Vec<Actor> = w.polity.body(*b).members().filter(|m| !matches!(m, Actor::Person(p) if rebels.contains(p))).collect();
        if out.is_empty() { continue; }
        // (`gov::unseat` counts the player deposed, and fills the seats again by the body's own rules; the
        // chronicle's line is the one below.)
        for m in &out { super::super::unseat(w, *b, *m, ""); }
        let names: Vec<String> = out.iter().map(|m| actor_name(w, *m)).collect();
        let persons = out.iter().filter_map(|m| match m { Actor::Person(p) => Some(*p), _ => None }).collect();
        w.chronicle_about("unrest", format!("The rebels turned out the {name}: {} unseated.", names.join(", ")), persons, None);
    }
    for s in opposed { law::repeal(w, *s, "uprising"); }
    for r in rebels { let per = w.person_mut(*r); per.trust = per.trust.max(0.5); }
    if player_held && !w.polity.holds_any(Actor::Player) {
        let after = match w.polity.player.possessing { Some(p) => format!("The player holds no office now, and lives on as {}.", w.person(p).full_name()), None => "The player holds no office now, and looks on.".to_string() };
        w.chronicle("politics", after);
    }
    let Some(leader) = leader_of(w, rebels) else { return };
    let who = w.person(leader).full_name();
    if vacated.is_empty() {
        let text = if bodies.is_empty() && opposed.is_empty() { format!("The crowd looked to {who}, but found nobody to turn out and nothing to strike.") } else { format!("The crowd looked to {who}; no office stands empty, and the rest is left to the town's own rules.") };
        w.chronicle_about("unrest", text, vec![leader], None);
        return;
    }
    let choice = choose_settlement(w, leader, &vacated);
    apply_settlement(w, leader, &vacated, choice);
    let text = match choice {
        Settlement::Rule => format!("The crowd raised up {who}, who has taken the vacant offices and will rule."),
        Settlement::Council => format!("The crowd raised up {who}, who has called an elected Council: laws will be made by its vote."),
        Settlement::Plebiscite => format!("The crowd raised up {who}, who has handed lawmaking to the people: laws will be made by their vote."),
        Settlement::Stand => format!("The crowd raised up {who}, who has left the constitution as it stood; the vacant offices will be filled by its rules."),
    };
    w.chronicle_about("unrest", text, vec![leader], None);
}

/// What the leader of a successful rising may do with the constitution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settlement {
    /// Keep the vacated offices for themselves.
    Rule,
    /// An elected council through which all lawmaking runs; the old offices answer to it.
    Council,
    /// Lawmaking by initiative and referendum; the old offices become elective.
    Plebiscite,
    /// Change nothing; the vacant offices are filled by their own rules.
    Stand,
}

fn without_decree(powers: &[Power]) -> Vec<Power> { powers.iter().copied().filter(|p| *p != Power::Decree).collect() }
fn open_election() -> Selection { Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() } }
fn council_def(w: &World) -> Option<BodyDef> {
    let seats = ((w.present_adults().len() as u32) / 40).clamp(3, 9) | 1;
    serde_json::from_value(serde_json::json!({
        "name": "Council", "seats": seats, "selection": { "by": "election", "method": "plurality", "franchise": "is_adult", "weight": "1", "candidacy": "is_adult" },
        "term_days": DAYS_PER_YEAR / 4, "eligibility": "is_adult",
    })).ok()
}

/// What a settlement holds for the leader on its face: what the place it leaves them is worth to them, and - as far
/// as they care for kin, neighbours and fair dealing - what it is worth to others to have a hand in their government.
fn direct_stake(w: &World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) -> f32 {
    let chief = vacated.iter().copied().max_by_key(|o| { let d = &w.polity.office(*o).def; (d.powers.contains(&Power::Decree) as usize, d.powers.len(), std::cmp::Reverse(o.0)) });
    let Some(chief) = chief else { return 0.0 };
    let pr = w.person(leader).prefs;
    let Some(info) = super::office::seat_info(w, SeatRef::Office(chief)) else { return 0.0 };
    let lesser = super::office::SeatInfo { powers: without_decree(&info.powers), ..info.clone() };
    let shared = pr[Pref::Community] + 0.5 * pr[Pref::Family];
    match choice {
        Settlement::Rule => super::office::worth_base(w, leader, &info) - 0.3 * (1.0 - pr[Pref::Risk]),
        Settlement::Council => 0.7 * super::office::worth_base(w, leader, &lesser) + 0.3 * shared + 0.2 * pr[Pref::Fairness],
        Settlement::Plebiscite => 0.4 * super::office::worth_base(w, leader, &lesser) + 0.35 * shared + 0.25 * pr[Pref::Fairness] + 0.1 * pr[Pref::Autonomy] - 0.15 * pr[Pref::Leisure],
        Settlement::Stand => 0.0,
    }
}

/// The leader settles the constitution by their own interests: of the courses open, the one they judge best - and
/// none they judge worse than leaving things as they stand. The player, living as the leader, takes power.
pub fn choose_settlement(w: &World, leader: PersonId, vacated: &[OfficeId]) -> Settlement {
    if w.polity.player.possessing == Some(leader) { return Settlement::Rule; }
    let mut best = (Settlement::Stand, 0.0);
    for choice in [Settlement::Rule, Settlement::Council, Settlement::Plebiscite] {
        let v = direct_stake(w, leader, vacated, choice);
        if v > best.1 { best = (choice, v); }
    }
    best.0
}

fn apply_settlement(w: &mut World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) {
    let town = w.polity.town;
    match choice {
        Settlement::Rule => for o in vacated { super::super::seat(w, *o, Some(Actor::Person(leader)), "raised up by the rising"); },
        Settlement::Stand => {}
        Settlement::Council => {
            let Some(council) = council_def(w) else { return };
            super::super::apply_body(w, town, &council, None);
            for (constitutional, threshold) in [(false, 0.5), (true, 0.667)] {
                super::super::apply_procedure(w, town, &ProcedureDef { constitutional, proposers: vec![Proposer::Body { name: "Council".into() }], steps: vec![Step::Body { name: "Council".into(), threshold }], veto: None, matters: Vec::new() });
            }
            for o in vacated {
                let (jur, def) = { let o = w.polity.office(*o); (o.jur, o.def.clone()) };
                let d = OfficeDef { powers: without_decree(&def.powers), selection: Selection::Appointment { appointer: "Council".into(), consent: None }, term_days: DAYS_PER_YEAR, holder: leader.0.to_string(), ..def };
                super::super::apply_office(w, jur, &d, None);
            }
        }
        Settlement::Plebiscite => {
            for (constitutional, threshold) in [(false, 0.5), (true, 0.6)] {
                super::super::apply_procedure(w, town, &ProcedureDef {
                    constitutional, proposers: vec![Proposer::Initiative { franchise: "is_adult".into(), signatures: 0.1 }],
                    steps: vec![Step::Referendum { franchise: "is_adult".into(), weight: "1".into(), threshold, turnout: 0.25 }], veto: None, matters: Vec::new(),
                });
            }
            for o in vacated {
                let (jur, def) = { let o = w.polity.office(*o); (o.jur, o.def.clone()) };
                let d = OfficeDef { powers: without_decree(&def.powers), selection: open_election(), term_days: DAYS_PER_YEAR, holder: String::new(), ..def };
                super::super::apply_office(w, jur, &d, None);
            }
        }
    }
}

/// The government held. Its commander punishes the ringleaders as far as the statutes allow: if no statute forbids
/// protest, there is nothing to punish them under.
fn suppress(w: &mut World, rebels: &[PersonId]) {
    let commander = w.polity.offices.iter().find(|o| !o.abolished && o.holder.is_some() && o.def.powers.contains(&Power::Command)).and_then(|o| o.holder);
    let Some(commander) = commander else { return };
    let rule = w.active_clauses().find_map(|(s, _, c)| match c { Clause::Conduct(k) if k.mode == Mode::Forbid && k.action == Action::Protest => Some((s.id, s.title.clone(), k.sanction.clone())), _ => None });
    let few: Vec<PersonId> = rebels.iter().copied().take(60).collect();
    let mut ring: Vec<(PersonId, f32)> = few.iter().map(|r| (*r, few.iter().filter(|q| *q != r).map(|q| decide::regard(w, *q, *r)).sum::<f32>())).collect();
    ring.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    let ring: Vec<PersonId> = ring.into_iter().take(3).map(|(p, _)| p).collect();
    let Some((sid, title, sanction)) = rule else {
        w.chronicle_about("unrest", "No statute forbids protest, so the ringleaders could be charged with nothing and went home.", ring, None);
        return;
    };
    let mut punished = Vec::new();
    for r in ring {
        if !w.person(r).present { continue; }
        let fine = scope::person_num(w, &sanction.fine, r, 0.0).max(0.0);
        let by = match commander {
            Actor::Person(c) => {
                // A townsperson in command decides for themselves whether to go through with it.
                let severity = decide::sanction_cost(w, r, &sanction, fine);
                if w.polity.player.possessing != Some(c) && !decide::would_enforce(w, c, r, sid, 0.0, 0.0, 0.0, severity) { continue; }
                Some(c)
            }
            Actor::Player => None,
        };
        enforce::punish(w, r, sid, &sanction, fine, "leading the rising", by);
        punished.push(r);
    }
    if !punished.is_empty() {
        let names = punished.iter().map(|p| w.person(*p).full_name()).collect::<Vec<_>>().join(", ");
        let text = format!("On the order of {}, the ringleaders were punished under \"{title}\": {names}.", actor_name(w, commander));
        w.chronicle_about("unrest", text, punished, Some(sid));
    }
}
