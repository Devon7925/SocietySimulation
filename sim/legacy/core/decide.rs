//! Shared psychology: how base preferences turn into the small decisions that
//! every system needs (obey or break, report or look away, enforce or let
//! pass, take the bribe or not).
//!
//! Every module must use these rather than inventing its own, so that one
//! person behaves as one person everywhere. All "costs" and "gains" are in
//! coin-equivalents for that person; `daily_scale` converts.
use crate::statute::Sanction;
use crate::types::*;

/// The number of coins a day that matters to this person: their usual income,
/// or the going wage if they have none.
pub fn daily_scale(w: &World, pid: PersonId) -> f32 {
    let inc = w.person(pid).income.avg;
    (if inc > 0.5 { inc } else { w.stats.median_wage }).max(4.0)
}

/// How much heavier a coin weighs with this person than it would if their
/// household had a comfortable sum put by: 1 with some days' living in the
/// purse for everyone in the house, rising to 4 with nothing. What a thing is
/// worth to someone is set against its price times this.
pub fn dearness(w: &World, pid: PersonId) -> f32 {
    let h = w.hh_of(pid);
    let cushion = cushion(w, h);
    1.0 + 3.0 * ((cushion - h.money) / cushion).clamp(0.0, 1.0)
}

/// The sum a household likes to have put by before it spends freely: some days' living for everyone in the house.
pub fn cushion(w: &World, h: &Household) -> f32 {
    // Calibrates days of living a household keeps by before coin feels spare: sets how freely wages are spent again.
    4.0 * w.stats.cost_of_living.max(1.0) * h.members.len().max(1) as f32
}

/// How well a household means to keep itself in household goods, in units:
/// one a head for a household getting by, and more as it has coin beyond its
/// cushion to turn into better pots, cloth and tools - a part of what it has
/// to spare, so that a purse does not go on growing with nothing to show for it.
pub fn wares_wanted(w: &World, h: &Household) -> f32 {
    let n = h.members.len().max(1) as f32;
    let beyond = (h.money - cushion(w, h)).max(0.0);
    let price = w.stats.price[Good::Wares as usize].max(0.5);
    // Calibrates how much spare coin it takes for a household to want one more unit of wares: keeps owners' profits flowing back to the workshops.
    n + beyond / (price * 4.0)
}

/// A person's standing view of a statute, -1..=1 (0 if they have none).
pub fn opinion(w: &World, pid: PersonId, sid: StatuteId) -> f32 {
    w.person(pid).opinion(sid).unwrap_or(0.0)
}

/// How strongly a person feels bound to keep a rule for its own sake (0..~1.3).
/// Stronger in conformists, under a government they trust, for rules they
/// agree with, for rules their neighbours actually keep, and for rules made
/// by a process they had a part in.
pub fn duty(w: &World, pid: PersonId, sid: StatuteId) -> f32 {
    let p = w.person(pid);
    let (flout, voted) = w.statute(sid).map(|s| (s.stats.flout_rate, s.passed_by != "decree" && !s.passed_by.is_empty())).unwrap_or((0.0, false));
    let d = p.prefs[Pref::Conformity] * (0.3 + 0.7 * p.trust) * (1.0 + 0.6 * opinion(w, pid, sid)) * (1.0 - 0.6 * flout) * if voted { 1.15 } else { 1.0 };
    d.max(0.0)
}

/// What a sanction would cost this person, in coins.
pub fn sanction_cost(w: &World, pid: PersonId, s: &Sanction, fine: f32) -> f32 {
    let p = w.person(pid);
    let daily = daily_scale(w, pid);
    let mut c = fine + s.jail_days * daily * 1.5;
    if s.exile { c += daily * 40.0 * (1.0 + p.prefs[Pref::Family]); }
    if s.execute { c += daily * 300.0; }
    if s.sterilize && !p.sterile { c += daily * (10.0 + 60.0 * p.prefs[Pref::Family]); }
    if !s.add_status.is_empty() || !s.remove_status.is_empty() { c += daily * 3.0 * (0.5 + p.prefs[Pref::Esteem]); }
    c
}

/// Would this person break the rule? They do when what they stand to gain
/// outweighs the punishment they expect plus the weight of their conscience.
pub fn would_break(w: &mut World, pid: PersonId, sid: StatuteId, gain: f32, p_detect: f32, cost_if_caught: f32) -> bool {
    if gain <= 0.0 { return false; }
    let daily = daily_scale(w, pid);
    let moral = duty(w, pid, sid) * (daily * 0.9 + gain * 0.8);
    let fear = p_detect.clamp(0.0, 1.0) * cost_if_caught * (1.7 - 1.3 * w.person(pid).prefs[Pref::Risk]);
    let jitter = w.rng.range(0.75, 1.25);
    gain * jitter > moral + fear
}

/// How much `a` cares what happens to `b` (0..=1).
pub fn regard(w: &World, a: PersonId, b: PersonId) -> f32 {
    if a == b { return 1.0; }
    let (pa, pb) = (w.person(a), w.person(b));
    let fam = pa.prefs[Pref::Family];
    if pa.household == pb.household { return 0.5 + 0.5 * fam; }
    let kin = pa.spouse == Some(b) || pa.mother == Some(b) || pa.father == Some(b) || pa.children.contains(&b) || pb.children.contains(&a);
    if kin { return 0.3 + 0.6 * fam; }
    let com = pa.prefs[Pref::Community];
    let aff = pa.affinity(b);
    (aff * (0.3 + 0.7 * com)).max(0.12 * com)
}

/// How strongly a witness leans toward telling the authorities (the one
/// score behind both `would_report` and `report_propensity`). `reward` is
/// what informing pays, in coins; `severity` is what the offender stands to
/// lose, in coins.
pub fn report_score(w: &World, witness: PersonId, offender: PersonId, sid: StatuteId, reward: f32, severity: f32) -> f32 {
    let p = w.person(witness);
    let daily = daily_scale(w, witness);
    let op = opinion(w, witness, sid);
    let town_view = w.statute(sid).map(|s| s.stats.approval).unwrap_or(0.0);
    let harm = regard(w, witness, offender) * (severity / daily).min(6.0);
    (reward / daily) * (0.5 + p.prefs[Pref::Wealth]) + 0.6 * op.max(0.0) + 0.5 * p.prefs[Pref::Conformity] * p.trust + 0.25 * p.prefs[Pref::Security]
        - 1.2 * harm
        - 0.7 * (-op).max(0.0)
        - 0.35 * p.prefs[Pref::Esteem] * (-town_view).max(0.0)
        - 0.2 * p.prefs[Pref::Autonomy]
}
/// The bar a witness's score must clear, and how far it wobbles from one occasion to the next.
const REPORT_BAR: f32 = 0.4;
const REPORT_WOBBLE: f32 = 0.15;

/// Would a witness tell the authorities?
pub fn would_report(w: &mut World, witness: PersonId, offender: PersonId, sid: StatuteId, reward: f32, severity: f32) -> bool {
    if witness == offender { return false; }
    report_score(w, witness, offender, sid, reward, severity) > REPORT_BAR + w.rng.range(-REPORT_WOBBLE, REPORT_WOBBLE)
}
/// The chance that `would_report` comes out true: the same score, with the
/// dice replaced by their distribution (what a would-be offender reckons with).
pub fn report_propensity(w: &World, witness: PersonId, offender: PersonId, sid: StatuteId, reward: f32, severity: f32) -> f32 {
    if witness == offender { return 0.0; }
    ((report_score(w, witness, offender, sid, reward, severity) - (REPORT_BAR - REPORT_WOBBLE)) / (2.0 * REPORT_WOBBLE)).clamp(0.0, 1.0)
}

/// How strongly an enforcer leans toward acting on an offence in front of
/// them (the one score behind `would_enforce` and `enforce_propensity`).
///
/// * `incentive` - coins they personally gain by acting (bounty, fine share, quota relief);
/// * `p_supervised` - chance that looking away is noticed by a commander or inspector;
/// * `dereliction_cost` - what that would cost them, in coins.
pub fn enforce_score(w: &World, enforcer: PersonId, offender: PersonId, sid: StatuteId, incentive: f32, p_supervised: f32, dereliction_cost: f32, severity: f32) -> f32 {
    let p = w.person(enforcer);
    let daily = daily_scale(w, enforcer);
    let op = opinion(w, enforcer, sid);
    let harm = regard(w, enforcer, offender) * (severity / daily).min(6.0);
    (incentive / daily) * (0.5 + p.prefs[Pref::Wealth]) + 0.7 * op.max(0.0) + 0.7 * p.prefs[Pref::Diligence] * p.prefs[Pref::Conformity] * (0.4 + 0.6 * p.trust)
        + p_supervised * (dereliction_cost / daily) * (1.7 - 1.3 * p.prefs[Pref::Risk])
        - 1.2 * harm
        - 0.8 * (-op).max(0.0)
        - 0.15 * (1.0 - p.prefs[Pref::Diligence])
}
const ENFORCE_BAR: f32 = 0.2;
const ENFORCE_WOBBLE: f32 = 0.12;

/// Would an enforcer act on an offence in front of them?
pub fn would_enforce(w: &mut World, enforcer: PersonId, offender: PersonId, sid: StatuteId, incentive: f32, p_supervised: f32, dereliction_cost: f32, severity: f32) -> bool {
    enforce_score(w, enforcer, offender, sid, incentive, p_supervised, dereliction_cost, severity) > ENFORCE_BAR + w.rng.range(-ENFORCE_WOBBLE, ENFORCE_WOBBLE)
}
/// The chance that `would_enforce` comes out true.
pub fn enforce_propensity(w: &World, enforcer: PersonId, offender: PersonId, sid: StatuteId, incentive: f32, p_supervised: f32, dereliction_cost: f32, severity: f32) -> f32 {
    ((enforce_score(w, enforcer, offender, sid, incentive, p_supervised, dereliction_cost, severity) - (ENFORCE_BAR - ENFORCE_WOBBLE)) / (2.0 * ENFORCE_WOBBLE)).clamp(0.0, 1.0)
}

// ------------------------------------------------------------ sitting in judgment

const CONVICT_WOBBLE: f32 = 0.08;

/// How far someone sitting in judgment leans toward letting the accused go.
/// They lean that way when they think the statute wrong, when the punishment
/// would hurt someone they care about, and - if there is nothing behind the
/// charge - by as much as fairness matters to them.
pub fn lenience(w: &World, judge: PersonId, accused: PersonId, sid: StatuteId, severity: f32, baseless: bool) -> f32 {
    let p = w.person(judge);
    let daily = daily_scale(w, judge);
    let op = opinion(w, judge, sid);
    let harm = regard(w, judge, accused) * (severity / daily).min(6.0);
    let doubt = if baseless { 0.25 + 0.75 * p.prefs[Pref::Fairness] } else { 0.0 };
    (-op).max(0.0) - 0.3 * op.max(0.0) + harm + doubt
}

/// Would this judge or juror find the charge proved? `bar` is how much
/// lenience it takes for them to let the accused go (a lone judge needs more
/// than a juror among others).
pub fn would_convict(w: &mut World, judge: PersonId, accused: PersonId, sid: StatuteId, severity: f32, baseless: bool, bar: f32) -> bool {
    lenience(w, judge, accused, sid, severity, baseless) < bar + w.rng.range(-CONVICT_WOBBLE, CONVICT_WOBBLE)
}
/// The chance that `would_convict` comes out true on a true charge.
pub fn convict_propensity(w: &World, judge: PersonId, accused: PersonId, sid: StatuteId, severity: f32, bar: f32) -> f32 {
    ((bar + CONVICT_WOBBLE - lenience(w, judge, accused, sid, severity, false)) / (2.0 * CONVICT_WOBBLE)).clamp(0.0, 1.0)
}

// ------------------------------------------------------------ baseless charges

/// How easily this person could make an enforcer regret wronging them:
/// office, a seat, a place in the state's service, money, friends.
pub fn reprisal(w: &World, t: PersonId) -> f32 {
    use crate::polity::Actor;
    let p = w.person(t);
    let actor = Actor::Person(t);
    let mut r = 0.6 * (w.household(p.household).wealth_pct / 100.0).clamp(0.0, 1.0) + 0.04 * p.friends.len().min(10) as f32;
    if w.polity.offices.iter().any(|o| !o.abolished && o.holder == Some(actor)) { r += 1.0; }
    if w.polity.bodies.iter().any(|b| !b.abolished && b.members.contains(&actor)) { r += 0.6; }
    if matches!(p.job.as_ref().map(|j| j.role), Some(Role::Enforcer | Role::Clerk)) { r += 0.6; }
    r
}

/// What bringing a charge with nothing behind it is worth to an enforcer.
/// For: what the charge pays. Against: harm to someone they care about; their
/// sense of fairness and of duty to the rule they would be abusing, heavier
/// the heavier the sentence; the chance inspectors find out; and what the
/// accused could do to them in return.
pub fn frame_score(w: &World, e: PersonId, t: PersonId, sid: StatuteId, incentive: f32, p_exposed: f32, exposure_cost: f32, severity: f32) -> f32 {
    let p = w.person(e);
    let daily = daily_scale(w, e);
    let weight = (severity / daily).min(6.0);
    let harm = regard(w, e, t) * weight;
    let conscience = (0.9 * p.prefs[Pref::Fairness] + 0.9 * duty(w, e, sid).min(1.0)) * (0.6 + 0.4 * weight);
    (incentive / daily) * (0.5 + p.prefs[Pref::Wealth])
        - 1.2 * harm
        - conscience
        - p_exposed * (exposure_cost / daily) * (1.7 - 1.3 * p.prefs[Pref::Risk])
        - 0.5 * reprisal(w, t)
}
/// Would an enforcer bring a charge they know to be baseless? The same bar
/// and wobble as acting on a real offence.
pub fn would_frame(w: &mut World, score: f32) -> bool {
    score > ENFORCE_BAR + w.rng.range(-ENFORCE_WOBBLE, ENFORCE_WOBBLE)
}

/// Would an enforcer pocket `bribe` coins to forget what they saw?
pub fn would_take_bribe(w: &mut World, enforcer: PersonId, bribe: f32, p_caught: f32, cost_if_caught: f32) -> bool {
    let p = w.person(enforcer);
    let daily = daily_scale(w, enforcer);
    let pay = p.job.as_ref().map(|j| j.wage).unwrap_or(0.0);
    let underpaid = (1.3 - pay / w.stats.median_wage.max(1.0)).clamp(0.2, 1.3);
    let gain = (bribe / daily) * (0.4 + 0.8 * p.prefs[Pref::Wealth]) * underpaid;
    let scruple = p.prefs[Pref::Conformity] * (0.4 + 0.6 * p.trust) * (0.6 + 0.6 * p.prefs[Pref::Fairness]);
    let fear = p_caught * (cost_if_caught / daily) * (1.7 - 1.3 * p.prefs[Pref::Risk]);
    gain > scruple + fear + w.rng.range(-0.1, 0.1)
}

/// The most an offender would pay to make a charge go away.
pub fn bribe_offer(w: &World, offender: PersonId, cost_if_convicted: f32) -> f32 {
    let money = w.hh_of(offender).money.max(0.0);
    (cost_if_convicted * 0.45).min(money * 0.6)
}

/// What a view of a statute (-1..=1) says living under it has done to the
/// person's wellbeing: the reverse of how `life` turns a change in wellbeing
/// into a view. Lets what someone has lived through be set beside a forecast.
pub fn felt_change(view: f32) -> f32 {
    view.signum() * view.abs().min(0.95).atanh() / 8.0
}

/// How a person reads a forecast change in their wellbeing: with error that
/// shrinks with schooling, and discounted by their patience when the effect
/// lies in the future.
pub fn perceive(w: &mut World, pid: PersonId, delta: f32) -> f32 {
    let p = w.person(pid);
    let noise = w.settings.forecast_noise * (1.2 - p.education);
    let patience = 0.6 + 0.4 * p.prefs[Pref::Patience];
    let n = w.rng.gauss(0.0, noise);
    delta * patience * (1.0 + n)
}
