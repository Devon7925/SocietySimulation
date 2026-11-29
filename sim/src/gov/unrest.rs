//! Protest, uprising and what comes after.
//!
//! Nobody is a rebel by nature. A person goes to the plaza when they hold
//! something against the government - a statute they have found bad to live
//! under, or a life gone worse under a government they do not find rightful -
//! and it is worth an afternoon to them to say so: it takes nerve, less of it
//! the more people are already out, and for anyone with work to go to it
//! costs pay, which weighs heaviest on those with least put by. Most
//! discontent therefore shows as evasion, grumbling and a thin crowd on the
//! rest day.
//!
//! Going further is a different decision. When a large part of the town has
//! been out for days, each of them weighs it: what they would gain if the
//! statutes the crowd holds against the government were struck (by the
//! forecast, as they read it, and by what they have lived), against the
//! danger of facing the watch and their dislike of upheaval. Only if enough
//! of the town would go through with it does it rise. Every enforcer then
//! chooses a side by their own lights, and numbers and arms decide it. If
//! the government falls, the rebels strike the statutes most of them hold
//! against it, turn out those who made them, and - if a seat of power stands
//! empty - their most-regarded figure settles the constitution as suits what
//! *they* care about.
use super::constitution::{actor_name, actor_persons, cap, honor, remove_member};
use super::draft;
use super::selection::{office_worth, seat_info, worth_base, SeatInfo};
use super::*;
use crate::forecast::{self, Change};
use crate::{decide, demography, enforce, law, scope};
use std::cmp::Ordering;

/// Share of adults out in protest that counts as the town being in the streets.
pub(super) const UPRISING_SHARE: f32 = 0.25;
/// Consecutive such days before those in the plaza ask themselves whether to go further.
pub(super) const UPRISING_DAYS: u32 = 3;
/// Share of adults who must be ready to go further before the town rises.
pub(super) const RISING_SHARE: f32 = 0.2;
/// Below this share of adults a rising melts away.
const FIZZLE_SHARE: f32 = 0.1;
// Calibrates how aggrieved someone must be before they take to the square with no particular law to blame: ordinary discontent stays at home.
const MIN_GRIEVANCE: f32 = 0.25;
/// A view of a statute below minus this is something held against the government.
pub(super) const GRUDGE: f32 = 0.35;
// Calibrates what an afternoon away from work costs someone with a comfortable sum put by, against the nerve it takes to stand in the plaza; four times this for someone with nothing.
const LOST_PAY: f32 = 0.1;
/// How much less there is to say each further time one goes out in a day.
const SAID_ALREADY: f32 = 0.25;
/// And each further day running that one has stood there.
const WEARY: f32 = 0.02;
/// What an unarmed townsperson brings to a confrontation, beside an enforcer's `enforce::force_of`.
const CROWD_FORCE: f32 = 0.2;
/// Statutes the rebels strike if they win, at most.
const MAX_STRUCK: usize = 6;
// Calibrates what the day of a rising and the weeks after cost someone who cares wholly for safety or for continuity (in wellbeing): about what the disorder and the struck statutes do to those parts.
const UPHEAVAL: f32 = 0.03;
// Calibrates what someone of ordinary nerve who finds the government wholly rightful reckons they put at hazard by pulling it down.
const HAZARD: f32 = 0.2;

/// How aggrieved a person is: how far they find the government less than
/// rightful, and how far they have fallen below the life they were used to.
pub fn grievance(w: &World, p: PersonId) -> f32 {
    let per = w.person(p);
    ((0.5 - per.trust) * 1.6).clamp(0.0, 0.8) + (fallen(per) * 2.0).clamp(0.0, 0.6)
}
fn fallen(per: &Person) -> f32 { if per.civic.accustomed_set { (per.civic.accustomed - per.wellbeing.total).max(0.0) } else { 0.0 } }

/// The statutes in force a person holds against the government, with how strongly (0..=1).
pub fn grudges(w: &World, p: PersonId) -> Vec<(StatuteId, f32)> {
    w.person(p).opinions.iter().filter(|(_, v)| *v < -GRUDGE).filter(|(sid, _)| w.statute(*sid).map(|s| s.is_active()).unwrap_or(false)).map(|(sid, v)| (*sid, -v)).collect()
}

/// What a person has to gain from a change of rules: how much they hold
/// against the statutes in force, less what they would lose with the offices they hold.
pub fn stake_in_change(w: &World, p: PersonId) -> f32 {
    let held: f32 = grudges(w, p).iter().map(|(_, g)| g).sum();
    let invested = w.polity.offices.iter().filter(|o| !o.abolished && o.holder == Some(Actor::Person(p)) && !o.def.powers.is_empty()).count() as f32;
    held - invested
}

/// What a view this bad of a statute says it has cost them, in wellbeing.
fn cost_behind(view: f32) -> f32 { decide::felt_change(view.max(0.0)) }

/// The statute a person holds most against the government, if any, and how strongly.
fn cause_of(w: &World, p: PersonId) -> Option<(StatuteId, f32)> {
    grudges(w, p).into_iter().fold(None, |a: Option<(StatuteId, f32)>, b| if a.map(|x| b.1 > x.1).unwrap_or(true) { Some(b) } else { a })
}

fn crowd_share(w: &World) -> f32 {
    let adults = w.stats.adults.max(1) as f32;
    (w.gov.unrest.out_now as f32 / adults).max(0.7 * w.gov.unrest.share_yesterday).min(1.0)
}

pub(super) fn wants_to_protest(w: &mut World, p: PersonId) -> bool {
    if p.ix() >= w.persons.len() { return false; }
    let per = w.person(p);
    if !per.present || per.jailed_until.is_some() || !w.is_adult(p) { return false; }
    if w.polity.player.possessing == Some(p) && !w.is_fork() {
        if w.gov.unrest.uprising.is_some() { if let Some(v) = w.polity.player.overrides.rebel { return v; } }
        if let Some(v) = w.polity.player.overrides.protest { return v; }
    }
    if per.civic.rebelling && w.gov.unrest.uprising.is_some() { return true; }
    let g = grievance(w, p);
    let cause = cause_of(w, p);
    // Someone with no law to blame and no deep quarrel with the government stays home, however large the crowd.
    if cause.is_none() && g < MIN_GRIEVANCE { return false; }
    // Nor does someone with more to lose by a change of rules than to gain.
    if stake_in_change(w, p) < 0.0 { return false; }
    let worst = cause.map(|(_, x)| x).unwrap_or(0.0);
    // It takes less nerve to join a crowd than to start one, and conformists take heart from a crowd soonest.
    // But a crowd gives nobody a quarrel they do not have, nor pays them for the afternoon.
    let safety = (crowd_share(w) * (1.2 + 2.4 * per.prefs[Pref::Conformity])).min(0.9);
    let nerve_needed = (0.9 - 0.7 * per.prefs[Pref::Risk]) * (1.0 - safety);
    // An afternoon in the plaza is an afternoon's pay forgone for anyone with work to go to today, and the less they have put by the less they can spare it.
    let pay = if per.job.is_some() && !w.is_rest_day() { LOST_PAY * decide::dearness(w, p) } else { 0.0 };
    let said = SAID_ALREADY * per.civic.stints_today as f32 + WEARY * per.civic.days_out.min(14) as f32;
    let goes = g + 0.3 * worst > nerve_needed + pay + said;
    if goes {
        let c = &mut w.person_mut(p).civic;
        c.stints_today = c.stints_today.saturating_add(1);
        c.cause = cause.map(|(s, _)| s);
    }
    goes
}

/// Once an hour through the day, look at who is out.
pub(super) fn on_slot(w: &mut World) {
    if w.slot_of_day() % SLOTS_PER_HOUR != 0 || !(6.0..22.0).contains(&w.hour()) { return; }
    let day = w.day();
    let mut out = 0;
    for per in w.persons.iter_mut().filter(|x| x.present) {
        if per.civic.protesting || matches!(per.activity, Activity::Protest | Activity::Rebel) {
            per.civic.out_today = true;
            if per.age_on(day) >= ADULT_AGE { out += 1; }
        }
    }
    w.gov.unrest.out_now = out;
}

/// Night: who was out today, against what, and for how many days running. Returns them.
pub(super) fn tally(w: &mut World) -> Vec<PersonId> {
    let adults = w.present_adults();
    let mut outs = Vec::new();
    let mut causes: Vec<(StatuteId, f32)> = Vec::new();
    let n = adults.len().max(1) as f32;
    for p in &adults {
        // (Whoever is out without having said against what - sent there by the player, say - is taken to be out against what they hold most against the government.)
        let held = if w.person(*p).civic.cause.is_none() { cause_of(w, *p).map(|(s, _)| s) } else { None };
        let per = w.person_mut(*p);
        let total = per.wellbeing.total;
        let c = &mut per.civic;
        if c.out_today || c.protesting {
            outs.push(*p);
            c.days_out += 1;
            c.cause = c.cause.or(held);
            if let Some(s) = c.cause { match causes.iter_mut().find(|(x, _)| *x == s) { Some(e) => e.1 += 1.0 / n, None => causes.push((s, 1.0 / n)) } }
        } else {
            c.days_out = 0;
            c.cause = None;
        }
        c.out_today = false;
        c.stints_today = 0;
        if c.accustomed_set { c.accustomed += (total - c.accustomed) / DAYS_PER_YEAR as f32; } else { c.accustomed = total; c.accustomed_set = true; }
    }
    causes.retain(|(s, _)| w.statute(*s).map(|x| x.is_active()).unwrap_or(false));
    causes.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    let u = &mut w.gov.unrest;
    u.share_yesterday = outs.len() as f32 / n;
    u.out_now = 0;
    u.causes = causes;
    outs
}

/// The share of adults who stood in the plaza yesterday against this statute.
pub fn protest_against(w: &World, sid: StatuteId) -> f32 { w.gov.unrest.causes.iter().find(|(s, _)| *s == sid).map(|(_, x)| *x).unwrap_or(0.0) }

/// Say in the chronicle what the crowd is out against: when a protest first
/// reaches a size worth remarking, and again if it doubles or a week passes.
fn remark(w: &mut World, outs: &[PersonId]) {
    let day = w.day();
    let adults = w.stats.adults.max(1) as f32;
    let Some((sid, share)) = w.gov.unrest.causes.first().copied() else { return };
    let n = (share * adults).round() as u32;
    if n < 3 || share < 0.05 { return; }
    let last = w.gov.unrest.noted.iter().find(|(s, _, _)| *s == sid).copied();
    if let Some((_, d, m)) = last { if day - d < 7 && n < 2 * m { return; } }
    w.gov.unrest.noted.retain(|(s, d, _)| *s != sid && day - *d < 28);
    w.gov.unrest.noted.push((sid, day, n));
    let title = w.statute(sid).map(|s| s.title.clone()).unwrap_or_default();
    let who: Vec<PersonId> = outs.iter().copied().filter(|p| w.person(*p).civic.cause == Some(sid)).collect();
    w.chronicle_about("unrest", format!("{n} townspeople stood in the plaza today against \"{title}\"."), who, Some(sid));
}

pub(super) fn end_of_day(w: &mut World) {
    let day = w.day();
    let outs = tally(w);
    if w.gov.unrest.uprising.is_some() {
        resolve(w, &outs);
        return;
    }
    remark(w, &outs);
    let share = w.gov.unrest.share_yesterday;
    w.gov.unrest.streak = if share >= UPRISING_SHARE { w.gov.unrest.streak + 1 } else { 0 };
    if w.gov.unrest.streak >= UPRISING_DAYS && day >= w.gov.unrest.quiet_until { consider(w, &outs); }
}

fn player_keeps_out(w: &World, p: PersonId) -> bool { w.polity.player.possessing == Some(p) && w.polity.player.overrides.rebel == Some(false) }

/// What a townsperson (or an enforcer gone over) brings to a confrontation.
fn weight_in_crowd(w: &World, p: PersonId, enforcers: &[PersonId]) -> f32 {
    if enforcers.contains(&p) { enforce::force_of(w, p) } else { CROWD_FORCE * (1.0 + w.person(p).prefs[Pref::Risk]) }
}

/// The crowd's strength against that of the enforcers who would stand by the government.
fn strengths(w: &World, crowd: &[PersonId], programme: &[StatuteId]) -> (f32, f32) {
    let enforcers = all_enforcers(w);
    let for_change: f32 = crowd.iter().map(|p| weight_in_crowd(w, *p, &enforcers)).sum();
    let for_regime: f32 = enforcers.iter().filter(|e| !crowd.contains(e) && loyalty(w, **e, programme, crowd) > 0.0).map(|e| enforce::force_of(w, *e)).sum();
    (for_change, for_regime)
}

/// What going through with it would be worth to one of the crowd: what the
/// striking of the statutes the crowd holds against the government would do
/// for them - by the forecast as they read it and by what they have lived
/// under those statutes, mixed as the town's way of foresight has it - and, as
/// far as they hold the government to blame for it, a way back to the life
/// they were used to.
fn gain_from_rising(w: &mut World, p: PersonId, programme: &[StatuteId], foreseen: Option<&forecast::Forecast>) -> f32 {
    let lived: f32 = grudges(w, p).iter().filter(|(s, _)| programme.contains(s)).map(|(_, g)| cost_behind(*g)).sum();
    let seen = match foreseen { Some(f) => decide::perceive(w, p, f.of(p)), None => lived };
    let per = w.person(p);
    let from_laws = match w.settings.forecast {
        ForecastMode::Experience => lived,
        ForecastMode::Fork { .. } => seen,
        ForecastMode::Blend { .. } => { let k = 0.3 + 0.7 * per.education.clamp(0.0, 1.0); k * seen + (1.0 - k) * lived }
    };
    from_laws + 0.5 * fallen(per) * (1.0 - per.trust)
}

/// What it would cost them: the danger of the day itself - slight if the
/// crowd is overwhelming or nobody will stand against it, grave if the watch
/// is likely to win - felt the more by those who shun risk and have a good
/// life to lose; the upheaval, as far as they care for safety and for
/// things staying as they are; and the hazard of whatever government comes
/// next, which weighs with them as far as they still find this one rightful.
/// Someone who trusts the government will shout against a law of its making,
/// but will not pull it down over that law.
fn cost_of_rising(w: &World, p: PersonId, for_change: f32, for_regime: f32) -> f32 {
    let per = w.person(p);
    let wary = 1.7 - 1.3 * per.prefs[Pref::Risk];
    let danger = if for_regime <= 0.0 { 0.0 } else {
        let p_win = for_change / (for_change + for_regime);
        let killed_losing = (0.05 * for_regime / for_change.max(0.1)).clamp(0.02, 0.3);
        (p_win * 0.02 + (1.0 - p_win) * killed_losing) * (1.0 + per.wellbeing.total.max(-1.0)) * wary
    };
    danger + UPHEAVAL * (per.prefs[Pref::Security] + per.prefs[Pref::Continuity]) + HAZARD * per.trust * wary
}

/// The plaza has been full for days. Each of those in it asks whether to go
/// further; if enough of the town would, it rises.
fn consider(w: &mut World, outs: &[PersonId]) {
    let day = w.day();
    let adults = w.present_adults().len().max(1) as f32;
    let crowd: Vec<PersonId> = outs.iter().copied().filter(|p| !player_keeps_out(w, *p)).collect();
    let programme = opposed_statutes(w, &crowd);
    let foreseen = if programme.is_empty() { None } else { forecast::try_forecast_together(w, &Change::Many(programme.iter().map(|s| Change::Repeal(*s)).collect())) };
    let gains: Vec<(PersonId, f32)> = crowd.iter().map(|p| (*p, gain_from_rising(w, *p, &programme, foreseen.as_ref()))).collect();
    // First on the footing that everyone here goes through with it; then again among those who said they would.
    let mut ready = crowd.clone();
    for _ in 0..2 {
        let (for_change, for_regime) = strengths(w, &ready, &programme);
        ready = gains.iter().filter(|(p, g)| ready.contains(p) && (*g > cost_of_rising(w, *p, for_change, for_regime) || (w.polity.player.possessing == Some(*p) && w.polity.player.overrides.rebel == Some(true)))).map(|(p, _)| *p).collect();
    }
    if (ready.len() as f32) < RISING_SHARE * adults || ready.is_empty() {
        // They go on as they were; the question is not asked again for a week.
        w.gov.unrest.quiet_until = day + DAYS_PER_WEEK as i32;
        if w.gov.unrest.streak < UPRISING_DAYS + DAYS_PER_WEEK {
            w.chronicle_about("unrest", format!("For {} days the plaza has been full, but when it came to it only {} of the {} there were ready to go further than shouting.", w.gov.unrest.streak, ready.len(), crowd.len()), crowd, None);
        }
        return;
    }
    begin(w, &ready, &programme);
}

/// The town rises. Tomorrow it comes to a head.
fn begin(w: &mut World, ready: &[PersonId], programme: &[StatuteId]) {
    let day = w.day();
    for p in ready {
        w.person_mut(*p).civic.rebelling = true;
        w.note(*p, "politics", "We are done asking. Tomorrow we go to the plaza and do not go home.");
    }
    w.gov.unrest.uprising = Some(Uprising { began_day: day });
    w.gov.unrest.risings += 1;
    let town = w.town_name.clone();
    let titles: Vec<String> = programme.iter().filter_map(|s| w.statute(*s)).map(|s| format!("\"{}\"", s.title)).collect();
    let quarrel = if titles.is_empty() { "Their quarrel is with the government itself.".to_string() } else { format!("Their quarrel is with {}.", titles.join(", ")) };
    w.chronicle_about("unrest", format!("After {} days of crowds in the plaza, {town} has risen against its government: {} townspeople are in open revolt. {quarrel}", w.gov.unrest.streak, ready.len()), ready.to_vec(), programme.first().copied());
}

fn stand_down(w: &mut World, quiet_days: i32) {
    let day = w.day();
    for per in w.persons.iter_mut() { per.civic.rebelling = false; per.civic.days_out = 0; }
    let u = &mut w.gov.unrest;
    u.uprising = None;
    u.streak = 0;
    u.quiet_until = day + quiet_days;
}

/// Everyone on a watch payroll who could turn out tonight.
pub(super) fn all_enforcers(w: &World) -> Vec<PersonId> {
    let mut v = enforce::enforcers_of(w, w.polity.town);
    v.extend(w.persons.iter().filter(|p| matches!(p.job.as_ref().map(|j| j.role), Some(Role::Enforcer))).map(|p| p.id));
    v.retain(|p| w.persons.get(p.ix()).map(|x| x.present && x.jailed_until.is_none()).unwrap_or(false));
    v.sort();
    v.dedup();
    v
}

/// The statutes a crowd holds against the government: those that at least
/// half of them, each by their own view, want gone - the most resented first.
/// A statute most of them have no quarrel with is left alone, whatever the few think of it.
pub(super) fn opposed_statutes(w: &World, crowd: &[PersonId]) -> Vec<StatuteId> {
    if crowd.is_empty() { return Vec::new(); }
    let n = crowd.len() as f32;
    let mut v: Vec<(StatuteId, f32)> = w.statutes.iter().filter(|s| s.is_active()).filter_map(|s| {
        let against = crowd.iter().filter(|p| decide::opinion(w, **p, s.id) < -GRUDGE).count() as f32;
        (against >= 0.5 * n).then(|| (s.id, crowd.iter().map(|p| decide::opinion(w, *p, s.id)).sum::<f32>() / n))
    }).collect();
    v.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    v.into_iter().take(MAX_STRUCK).map(|(s, _)| s).collect()
}

/// Would this enforcer rather the government stood? Positive: they stand by
/// it. They weigh their pay, how bound they feel to uphold the rules the
/// crowd wants gone and what they think of those rules themselves, how
/// rightful they find the government, their regard for the people in the
/// crowd, and their fear of it.
pub(super) fn loyalty(w: &World, e: PersonId, opposed: &[StatuteId], crowd: &[PersonId]) -> f32 {
    let p = w.person(e);
    let pay = p.job.as_ref().map(|j| j.wage).unwrap_or(0.0);
    let paid = (pay / w.stats.median_wage.max(1.0) - 0.8) * (0.5 + p.prefs[Pref::Wealth]) * 0.5;
    let (duty, view) = if opposed.is_empty() {
        (p.prefs[Pref::Conformity] * (0.3 + 0.7 * p.trust), 0.0)
    } else {
        let n = opposed.len() as f32;
        (opposed.iter().map(|s| decide::duty(w, e, *s)).sum::<f32>() / n, opposed.iter().map(|s| decide::opinion(w, e, *s)).sum::<f32>() / n)
    };
    let (dear, fear) = if crowd.is_empty() { (0.0, 0.0) } else {
        let adults = w.stats.adults.max(crowd.len() as u32).max(1) as f32;
        (crowd.iter().map(|r| decide::regard(w, e, *r)).sum::<f32>() / crowd.len() as f32, (1.0 - p.prefs[Pref::Risk]) * crowd.len() as f32 / adults)
    };
    // Wages owed and not paid are a reason to let the government fall.
    let owed = 0.15 * p.work.unpaid_days.min(4) as f32;
    paid + 0.6 * duty + 0.6 * view + (p.trust - 0.5) - 1.5 * dear - 0.5 * fear - owed
}

/// Has this person still a quarrel worth standing in the plaza for?
fn has_quarrel(w: &World, p: PersonId) -> bool {
    stake_in_change(w, p) >= 0.0 && (cause_of(w, p).is_some() || grievance(w, p) >= MIN_GRIEVANCE)
}

/// The day after the town rose: who is still in it, and how it ends.
fn resolve(w: &mut World, outs: &[PersonId]) {
    let adults = w.present_adults();
    let rebels: Vec<PersonId> = adults.iter().copied().filter(|p| {
        let per = w.person(*p);
        if per.jailed_until.is_some() || player_keeps_out(w, *p) { return false; }
        if w.polity.player.possessing == Some(*p) && w.polity.player.overrides.rebel == Some(true) { return true; }
        // Those whose quarrel has been answered since yesterday go home.
        (per.civic.rebelling || outs.contains(p)) && has_quarrel(w, *p)
    }).collect();
    if (rebels.len() as f32) < FIZZLE_SHARE * adults.len().max(1) as f32 || rebels.is_empty() {
        w.chronicle("unrest", "The rising melted away: too few came back to the plaza, and by night the town was quiet.");
        stand_down(w, 7);
        return;
    }
    let opposed = opposed_statutes(w, &rebels);
    let mut loyal = Vec::new();
    let mut turned = Vec::new();
    let mut aside = 0;
    for e in all_enforcers(w) {
        if rebels.contains(&e) { turned.push(e); continue; }
        let l = if w.polity.player.possessing == Some(e) { match w.polity.player.overrides.rebel { Some(true) => -1.0, Some(false) => 1.0, None => loyalty(w, e, &opposed, &rebels) } } else { loyalty(w, e, &opposed, &rebels) };
        if l > 0.0 { loyal.push(e); } else if l < -0.25 { turned.push(e); } else { aside += 1; }
    }
    let crowd: f32 = rebels.iter().filter(|r| !turned.contains(r)).map(|r| CROWD_FORCE * (1.0 + w.person(*r).prefs[Pref::Risk])).sum();
    let arms_with: f32 = turned.iter().map(|e| enforce::force_of(w, *e)).sum();
    let arms_against: f32 = loyal.iter().map(|e| enforce::force_of(w, *e)).sum();
    let (for_change, for_regime) = (crowd + arms_with, arms_against * w.rng.range(0.85, 1.15));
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
        for p in losers { if w.rng.chance(lose) { dead.push(p); } }
        for p in winners { if w.rng.chance(0.02) { dead.push(p); } }
        dead.sort();
        dead.dedup();
    }
    for p in w.present() { w.person_mut(p).felt.disorder += 2.0; }
    let sides = format!("{} townspeople{} against {} of the watch{}", rebels.len(),
        if turned.is_empty() { String::new() } else { format!(", {} of the watch with them,", turned.len()) }, loyal.len(),
        if aside > 0 { format!("; {aside} of the watch stood aside") } else { String::new() });
    let fallen = if dead.is_empty() { "Nobody was killed.".to_string() } else { format!("{} died: {}.", dead.len(), dead.iter().map(|p| w.person(*p).full_name()).collect::<Vec<_>>().join(", ")) };
    for p in &dead {
        w.person_mut(*p).felt.victimized += 10.0;
        demography::die(w, *p, "killed in the rising");
    }
    let fought = !loyal.is_empty();
    let rebels: Vec<PersonId> = rebels.into_iter().chain(turned).filter(|p| !dead.contains(p)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    if won {
        w.gov.unrest.toppled += 1;
        w.chronicle_about("unrest", format!("The rising carried the day: {sides}. {fallen}"), rebels.clone(), None);
        overthrow(w, &rebels, &opposed, fought);
        stand_down(w, 14);
    } else {
        w.chronicle_about("unrest", format!("The rising was put down: {sides}. {fallen}"), rebels.clone(), None);
        suppress(w, &rebels);
        stand_down(w, 7);
    }
}

/// The one the rebels hold in highest regard.
pub(super) fn leader_of(w: &World, rebels: &[PersonId]) -> Option<PersonId> {
    let mut best: Option<(PersonId, f32)> = None;
    for r in rebels {
        let s: f32 = rebels.iter().filter(|q| *q != r).map(|q| decide::regard(w, *q, *r)).sum();
        if best.map(|(_, b)| s > b).unwrap_or(true) { best = Some((*r, s)); }
    }
    best.map(|(p, _)| p)
}

/// Whom the rebels hold to blame, as offices to be vacated and bodies to be
/// turned out: whoever proposed a statute they have struck, the office that
/// assented to it and the body that voted it. Where their quarrel is with no
/// statute but with the government as such, or the government set the watch
/// on them, those who hold the power to decree or to command. Nobody who
/// stood with the crowd is turned out.
pub(super) fn blamed(w: &World, rebels: &[PersonId], opposed: &[StatuteId], fought: bool) -> (Vec<OfficeId>, Vec<BodyId>) {
    let with_crowd = |a: Option<Actor>| matches!(a, Some(Actor::Person(p)) if rebels.contains(&p));
    let mut offices: Vec<OfficeId> = Vec::new();
    let mut bodies: Vec<BodyId> = Vec::new();
    for s in opposed.iter().filter_map(|s| w.statute(*s)) {
        if let Some(a) = s.sponsor { offices.extend(w.polity.offices.iter().filter(|o| !o.abolished && o.holder == Some(a)).map(|o| o.id)); }
        let how = s.passed_by.as_str();
        // A decree nobody put their name to is laid at the door of whoever may decree.
        if how == "decree" && s.sponsor.is_none() {
            offices.extend(w.polity.offices.iter().filter(|o| !o.abolished && o.def.powers.contains(&Power::Decree) && w.polity.within(s.jur, o.jur)).map(|o| o.id));
        }
        if let Some(name) = how.strip_prefix("vote of the ") {
            let name = name.trim_end_matches(" over a veto");
            bodies.extend(w.polity.bodies.iter().filter(|b| !b.abolished && b.def.name.eq_ignore_ascii_case(name) && w.polity.within(s.jur, b.jur)).map(|b| b.id));
        }
        if let Some(name) = how.strip_prefix("assent of the ") {
            offices.extend(w.polity.offices.iter().filter(|o| !o.abolished && o.def.name.eq_ignore_ascii_case(name) && w.polity.within(s.jur, o.jur)).map(|o| o.id));
        }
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

/// The government has fallen - as much of it as the rebels hold to blame.
fn overthrow(w: &mut World, rebels: &[PersonId], opposed: &[StatuteId], fought: bool) {
    // The crowd has won; nobody need fear it tomorrow.
    w.gov.unrest.share_yesterday = 0.0;
    let (vacated, bodies) = blamed(w, rebels, opposed, fought);
    for o in &vacated { super::seat(w, *o, None, "overthrown in the rising"); }
    for b in &bodies {
        let name = w.polity.body(*b).def.name.clone();
        let out: Vec<Actor> = w.polity.body(*b).members.iter().copied().filter(|m| !matches!(m, Actor::Person(p) if rebels.contains(p))).collect();
        if out.is_empty() { continue; }
        for m in &out { remove_member(w, *b, *m, ""); }
        let names: Vec<String> = out.iter().map(|m| actor_name(w, *m)).collect();
        w.chronicle_about("unrest", format!("The rebels turned out the {name}: {} unseated.", names.join(", ")), out.iter().flat_map(|m| actor_persons(*m)).collect(), None);
    }
    for s in opposed {
        let title = w.statute(*s).map(|x| x.title.clone()).unwrap_or_default();
        law::repeal(w, *s, "uprising");
        w.chronicle_about("unrest", format!("The rebels struck \"{title}\" from the book."), Vec::new(), Some(*s));
    }
    for r in rebels { let per = w.person_mut(*r); per.trust = per.trust.max(0.5); }
    let Some(leader) = leader_of(w, rebels) else { return };
    let who = w.person(leader).full_name();
    honor(w, Actor::Person(leader), 2.0);
    if vacated.is_empty() {
        let text = if bodies.is_empty() && opposed.is_empty() { format!("The crowd looked to {who}, but found nobody to turn out and nothing to strike; the town's institutions stand as they were.") }
            else { format!("The crowd looked to {who}; no office stands empty, and the rest is left to the town's own rules.") };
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
    w.note(leader, "politics", match choice {
        Settlement::Rule => "They put the town in my hands. I mean to keep it there.",
        Settlement::Council => "They put the town in my hands. I have called a Council; let it be the town's doing from here.",
        Settlement::Plebiscite => "They put the town in my hands. I have given the making of laws to everyone.",
        Settlement::Stand => "They put the town in my hands. I have left things to take their course.",
    });
}

/// What the leader of a successful rising may do with the constitution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Settlement {
    /// Keep the vacated offices for themselves.
    Rule,
    /// An elected council through which all lawmaking runs; the old offices answer to it.
    Council,
    /// Lawmaking by initiative and referendum; the old offices become elective.
    Plebiscite,
    /// Change nothing; let the vacant offices be filled by their own rules.
    Stand,
}

fn without_decree(powers: &[Power]) -> Vec<Power> { powers.iter().copied().filter(|p| *p != Power::Decree).collect() }
fn council_def(w: &World) -> BodyDef {
    let seats = (w.present_adults().len() as u32 / 3).clamp(3, 5);
    BodyDef { name: "Council".into(), seats, selection: Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() }, term_days: DAYS_PER_YEAR, salary: 0.0, eligibility: "is_adult".into(), by_ward: false }
}

/// The clauses of a settlement, per jurisdiction-less list (all apply to the town or to the office's own jurisdiction).
fn settlement_clauses(w: &World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) -> Vec<(JurId, Clause)> {
    let town = w.polity.town;
    let mut out = Vec::new();
    match choice {
        Settlement::Rule | Settlement::Stand => {}
        Settlement::Council => {
            out.push((town, Clause::Body(council_def(w))));
            for (constitutional, threshold) in [(false, 0.5), (true, 0.667)] {
                out.push((town, Clause::Procedure(ProcedureDef { constitutional, proposers: vec![Proposer::Body { name: "Council".into() }], steps: vec![Step::Body { name: "Council".into(), threshold }], veto: None })));
            }
            for o in vacated {
                let o = w.polity.office(*o);
                out.push((o.jur, Clause::Office(OfficeDef { powers: without_decree(&o.def.powers), selection: Selection::Appointment { appointer: "Council".into() }, term_days: DAYS_PER_YEAR, holder: leader.0.to_string(), ..o.def.clone() })));
            }
        }
        Settlement::Plebiscite => {
            for (constitutional, threshold) in [(false, 0.5), (true, 0.6)] {
                out.push((town, Clause::Procedure(ProcedureDef {
                    constitutional, proposers: vec![Proposer::Initiative { franchise: "is_adult".into(), signatures: 0.1 }],
                    steps: vec![Step::Referendum { franchise: "is_adult".into(), weight: "1".into(), threshold, turnout: 0.25 }], veto: None,
                })));
            }
            for o in vacated {
                let o = w.polity.office(*o);
                let open = Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() };
                out.push((o.jur, Clause::Office(OfficeDef { powers: without_decree(&o.def.powers), selection: open, term_days: DAYS_PER_YEAR, holder: String::new(), ..o.def.clone() })));
            }
        }
    }
    out
}

/// The office among those vacated that carries most.
fn chief_office(w: &World, vacated: &[OfficeId]) -> Option<OfficeId> {
    vacated.iter().copied().max_by_key(|o| { let d = &w.polity.office(*o).def; (d.powers.contains(&Power::Decree) as usize, d.powers.len(), std::cmp::Reverse(o.0)) })
}

/// What a settlement holds for the leader on its face, with no forecast to
/// go by: what the place it leaves them is worth to them, and - as far as
/// they care for kin, neighbours and fair dealing - what it is worth to
/// others to have a hand in their own government.
pub(super) fn direct_stake(w: &World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) -> f32 {
    let Some(chief) = chief_office(w, vacated) else { return 0.0 };
    let pr = w.person(leader).prefs;
    let Some(info) = seat_info(w, SeatRef::Office(chief)) else { return 0.0 };
    let lesser = SeatInfo { powers: without_decree(&info.powers), ..info.clone() };
    let shared = pr[Pref::Community] + 0.5 * pr[Pref::Family];
    match choice {
        // Sole rule: the whole office, and the next crowd's anger with it.
        Settlement::Rule => office_worth(w, leader, SeatRef::Office(chief)) - 0.3 * (1.0 - pr[Pref::Risk]),
        Settlement::Council => 0.7 * worth_base(w, leader, &lesser) + 0.3 * shared + 0.2 * pr[Pref::Fairness],
        Settlement::Plebiscite => 0.4 * worth_base(w, leader, &lesser) + 0.35 * shared + 0.25 * pr[Pref::Fairness] + 0.1 * pr[Pref::Autonomy] - 0.15 * pr[Pref::Leisure],
        Settlement::Stand => 0.0,
    }
}

/// The leader's own reading of a settlement against leaving things alone:
/// the forecast as they perceive it if one is to be had and has anything to say
/// about them and theirs, otherwise their direct stake.
fn settlement_value(w: &mut World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) -> f32 {
    if choice == Settlement::Stand { return 0.0; }
    let change = match choice {
        Settlement::Rule => Change::Many(vacated.iter().map(|o| Change::Seat(*o, Some(Actor::Person(leader)))).collect()),
        _ => Change::Many(settlement_clauses(w, leader, vacated, choice).into_iter().map(|(j, c)| {
            let mut s = Statute::draft("Settlement", vec![c]);
            s.jurisdiction = if j == w.polity.town { String::new() } else { w.polity.jur(j).name.clone() };
            Change::Enact(s)
        }).collect()),
    };
    if let Some(f) = forecast::try_forecast_together(w, &change) {
        let v: f32 = draft::care_set(w, leader).iter().map(|(q, wt)| wt * f.of(*q)).sum();
        if v != 0.0 { return decide::perceive(w, leader, v); }
    }
    direct_stake(w, leader, vacated, choice)
}

/// The leader settles the constitution by their own interests: of the
/// courses open, the one they judge best for what they care about - and none
/// that they judge worse than leaving things as they stand.
pub(super) fn choose_settlement(w: &mut World, leader: PersonId, vacated: &[OfficeId]) -> Settlement {
    if w.polity.player.possessing == Some(leader) {
        // The player, living as the leader, takes power; what they then do with it is theirs to decide.
        return Settlement::Rule;
    }
    let mut best = (Settlement::Stand, 0.0);
    for choice in [Settlement::Rule, Settlement::Council, Settlement::Plebiscite] {
        let v = settlement_value(w, leader, vacated, choice);
        if v > best.1 { best = (choice, v); }
    }
    best.0
}

pub(super) fn apply_settlement(w: &mut World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) {
    match choice {
        Settlement::Rule => for o in vacated { super::seat(w, *o, Some(Actor::Person(leader)), "raised up by the rising"); },
        Settlement::Stand => for o in vacated { super::selection::fill_office_now(w, *o); },
        _ => {
            // Procedures first, so that offices answering to the Council find it there.
            let mut clauses = settlement_clauses(w, leader, vacated, choice);
            clauses.sort_by_key(|(_, c)| match c { Clause::Body(_) => 0, Clause::Procedure(_) => 1, _ => 2 });
            for (jur, c) in clauses {
                match c {
                    Clause::Body(d) => { super::apply_body(w, jur, &d, None); }
                    Clause::Procedure(d) => super::apply_procedure(w, jur, &d),
                    Clause::Office(d) => { super::apply_office(w, jur, &d, None); }
                    _ => {}
                }
            }
        }
    }
}

/// The government held. Its commander punishes the ringleaders as far as the
/// statutes allow: if no statute forbids protest, there is nothing to punish them under.
fn suppress(w: &mut World, rebels: &[PersonId]) {
    let commander = w.polity.offices.iter().find(|o| !o.abolished && o.holder.is_some() && o.def.powers.contains(&Power::Command)).and_then(|o| o.holder);
    let Some(commander) = commander else { return };
    let rule = w.active_clauses().find_map(|(s, _, c)| match c { Clause::Conduct(k) if k.mode == Mode::Forbid && k.action == Action::Protest => Some((s.id, s.title.clone(), k.sanction.clone())), _ => None });
    let mut ring: Vec<(PersonId, f32)> = rebels.iter().map(|r| (*r, rebels.iter().filter(|q| *q != r).map(|q| decide::regard(w, *q, *r)).sum::<f32>())).collect();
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
    if punished.is_empty() {
        w.chronicle("unrest", format!("{} chose not to punish the ringleaders.", cap(&actor_name(w, commander))));
    } else {
        let names = punished.iter().map(|p| w.person(*p).full_name()).collect::<Vec<_>>().join(", ");
        let mut persons = punished.clone();
        persons.extend(actor_persons(commander));
        w.chronicle_about("unrest", format!("On the order of {}, the ringleaders were punished under \"{title}\": {names}.", actor_name(w, commander)), persons, Some(sid));
    }
}
