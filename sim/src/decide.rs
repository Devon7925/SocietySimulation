//! Shared psychology: how base preferences turn into the small decisions that
//! every system needs (obey or break, report or look away, enforce or let
//! pass, offer the bribe or not, take it or not, sue or not, strike or not).
//!
//! Every module must use these rather than inventing its own, so that one
//! person behaves as one person everywhere. All "costs" and "gains" are in
//! coin-equivalents for that person; `daily_scale` converts.
//!
//! Nothing here knows what anyone does for a living: a person's coin is
//! whatever comes in from all their engagements, rents, profits and
//! stipends together (`Income::avg`).
use crate::polity::Actor;
use crate::statute::{Sanction, Statute};
use crate::types::*;

/// The number of coins a day that matters to this person: their usual income from every source,
/// or what a customary day's work pays at the going wage if they have none.
pub fn daily_scale(w: &World, pid: PersonId) -> f32 {
    let inc = w.person(pid).income.avg;
    let going = w.day_wage();
    (if inc > 0.05 * going { inc } else { going }).max(0.25 * going).max(1e-3)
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
    4.0 * w.stats.cost_of_living.max(1e-3) * h.members.len().max(1) as f32
}

/// A person's standing view of a statute, -1..=1 (0 if they have none).
pub fn opinion(w: &World, pid: PersonId, sid: StatuteId) -> f32 {
    w.person(pid).opinion(sid).unwrap_or(0.0)
}

// ------------------------------------------------------------ what the town is taken to think

/// How heavily a person's own view counts in what they take the town to think of a statute, beside the voices of
/// those they deal with (a household member's voice counts 1). People take others to think much as they do (false
/// consensus): with few ties their own view is most of the picture; with many, what they hear outweighs it.
pub const OWN_VIEW: f32 = 1.5;
/// How much the voice of someone they work beside counts (they are not asked the time of day, but they talk).
const WORKMATE: f32 = 0.3;
/// How much the voice of close kin living elsewhere counts.
const KIN_AWAY: f32 = 0.7;
/// Workmates heard at each place of work: those nearest them on its roll, either side.
const WORKMATES_EACH_SIDE: usize = 2;

/// The people a person actually deals with, each with how much their voice counts to them: their household (1),
/// close kin living elsewhere, friends by affinity, and a few they work beside at each engagement. Each is named
/// once. Bounded: a household, a handful of kin, the friends list (kept short by `life`), four a workplace.
pub fn circle(w: &World, pid: PersonId, mut f: impl FnMut(PersonId, f32)) {
    let Some(me) = w.persons.get(pid.ix()) else { return };
    let hh = me.household;
    let here = |q: PersonId| w.persons.get(q.ix()).is_some_and(|x| x.present);
    if let Some(h) = w.households.get(hh.ix()) { for &m in &h.members { if m != pid && here(m) { f(m, 1.0); } } }
    let away = |q: PersonId| q != pid && w.persons.get(q.ix()).is_some_and(|x| x.present && x.household != hh);
    let kin = |q: PersonId| me.spouse == Some(q) || me.mother == Some(q) || me.father == Some(q) || me.children.contains(&q);
    if let Some(q) = me.spouse.filter(|q| away(*q)) { f(q, KIN_AWAY); }
    if let Some(q) = me.mother.filter(|q| away(*q)) { f(q, KIN_AWAY); }
    if let Some(q) = me.father.filter(|q| away(*q) && Some(*q) != me.mother) { f(q, KIN_AWAY); }
    for (i, &q) in me.children.iter().enumerate() { if away(q) && !me.children[..i].contains(&q) { f(q, KIN_AWAY); } }
    for fr in &me.friends { if fr.affinity > 0.0 && away(fr.id) && !kin(fr.id) { f(fr.id, fr.affinity); } }
    // At work: those nearest them on each roll, unless already heard at home, among kin or among friends.
    let mut heard: [PersonId; 8] = [pid; 8];
    let mut n = 0;
    for e in me.jobs.iter().take(2) {
        let Some(staff) = w.firms.get(e.firm.ix()).map(|x| &x.staff) else { continue };
        let Some(at) = staff.iter().position(|q| *q == pid) else { continue };
        let len = staff.len();
        for k in 1..=WORKMATES_EACH_SIDE.min(len / 2) {
            for q in [staff[(at + k) % len], staff[(at + len - k) % len]] {
                if !away(q) || kin(q) || me.friends.iter().any(|x| x.id == q) || heard[..n].contains(&q) { continue; }
                if n < heard.len() { heard[n] = q; n += 1; }
                f(q, WORKMATE);
            }
        }
    }
}

/// What the people a person deals with think of a statute, as far as they can tell: the weighted mean of their
/// views, and the weight of those voices together (0 when none of them has a view). Walks `circle`.
pub fn heard(w: &World, pid: PersonId, sid: StatuteId) -> (f32, f32) {
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    circle(w, pid, |q, k| if let Some(v) = w.persons[q.ix()].opinion(sid) { sum += k * v; weight += k; });
    (if weight > 0.0 { sum / weight } else { 0.0 }, weight)
}

/// Their own view and what they have heard, put together: what they take the town to think.
pub fn blend(own: f32, heard: f32, weight: f32) -> f32 {
    ((OWN_VIEW * own + weight.max(0.0) * heard) / (OWN_VIEW + weight.max(0.0))).clamp(-1.0, 1.0)
}

/// What this person takes the town at large to think of a statute, -1..=1. Nobody knows the town's mind: they
/// know their own view, and what they hear from those they deal with (`circle`) - their household, kin, friends
/// as close as they are, and those they work beside - and take the town to be like that, leaning on their own
/// view the fewer people they know. Read from what they last heard (`life::Mind::sense`, refreshed every few
/// nights, and the first night a statute is in force); a statute they have heard nothing of yet, they take the
/// town to see as they do.
pub fn perceived_approval(w: &World, pid: PersonId, sid: StatuteId) -> f32 {
    let Some(p) = w.persons.get(pid.ix()) else { return 0.0 };
    match p.mind.sense.iter().find(|s| s.sid == sid) {
        Some(s) => blend(p.opinion(sid).unwrap_or(s.own), s.heard, s.weight),
        None => opinion(w, pid, sid).clamp(-1.0, 1.0),
    }
}

/// How far this person takes a statute to be broken around them, 0..=1. Nobody knows the town's figure: they know
/// whether they have broken it lately themselves (the prior, weighted as their own view is in
/// `perceived_approval`), which of the adults they deal with have (`circle`, as last heard: `life::Mind::sense`),
/// the breaches those people tell of (at half weight), and the breaches they have seen or suffered themselves -
/// each a person seen breaking it, against the many they see about them who give no sign of it (`SEEN_KEEPING`).
/// Nothing seen or heard: nobody they know breaks it.
pub fn perceived_flout(w: &World, pid: PersonId, sid: StatuteId) -> f32 {
    let Some(p) = w.persons.get(pid.ix()) else { return 0.0 };
    let (broke, seen) = p.mind.witnessed.iter().find(|e| e.sid == sid).map(|e| (e.broke.min(1.0), e.seen)).unwrap_or((0.0, 0.0));
    let (ring_broke, ring) = p.mind.sense.iter().find(|s| s.sid == sid).map(|s| (s.ring_broke, s.ring)).unwrap_or((0.0, 0.0));
    ((OWN_VIEW * broke + ring_broke + seen) / (OWN_VIEW + ring + SEEN_KEEPING + seen)).clamp(0.0, 1.0)
}
/// The people seen about the streets and at work giving no sign of breaking a rule, counted as so many of those
/// one deals with: a breach or two seen is not taken to mean that everyone is at it.
const SEEN_KEEPING: f32 = 3.0;

/// How strongly a person feels bound to keep a rule for its own sake (0..~1.7).
/// Stronger in conformists, under a government they trust, for rules they
/// agree with, for rules those around them keep (`perceived_flout`), and for
/// rules the town at large is seen to stand behind - as far as they can see
/// it: what they take the town to think (`perceived_approval`, -1..=1). How the
/// rule was made - by vote, council, decree - counts only through what people
/// make of it, so every frame of government is judged by the same measure.
pub fn duty(w: &World, pid: PersonId, sid: StatuteId) -> f32 {
    let p = w.person(pid);
    let flout = perceived_flout(w, pid, sid);
    let approval = perceived_approval(w, pid, sid);
    let d = p.prefs[Pref::Conformity] * (0.3 + 0.7 * p.trust) * (1.0 + 0.6 * opinion(w, pid, sid)) * (1.0 - 0.6 * flout) * (1.0 + 0.3 * approval);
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

/// What `giver` would hand `needy` toward a shortfall of `need` coins: as much of it as they care for them
/// (`regard`), out of no more than that share of what their house holds over its own cushion.
pub fn gift(w: &World, giver: PersonId, needy: PersonId, need: f32) -> f32 {
    let h = w.hh_of(giver);
    let spare = (h.money - cushion(w, h)).max(0.0);
    let care = regard(w, giver, needy);
    (care * need.max(0.0)).min(care * spare)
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
    report_score_caring(w, witness, regard(w, witness, offender), sid, reward, severity)
}
/// How much anyone cares what happens to a stranger: the floor of `regard`.
fn stranger_regard(w: &World, a: PersonId) -> f32 { 0.12 * w.person(a).prefs[Pref::Community] }
/// `report_score` for someone who knows a rule was broken - they were robbed - but not by whom: they can care for
/// the one who would be punished no more than for any stranger.
pub fn report_score_unknown(w: &World, witness: PersonId, sid: StatuteId, reward: f32, severity: f32) -> f32 {
    report_score_caring(w, witness, stranger_regard(w, witness), sid, reward, severity)
}
/// As `would_report`, for an offender they do not know (`report_score_unknown`).
pub fn would_report_unknown(w: &mut World, witness: PersonId, sid: StatuteId, reward: f32, severity: f32) -> bool {
    report_score_unknown(w, witness, sid, reward, severity) > REPORT_BAR + w.rng.range(-REPORT_WOBBLE, REPORT_WOBBLE)
}
/// As `report_propensity`, for an offender they do not know.
pub fn report_propensity_unknown(w: &World, witness: PersonId, sid: StatuteId, reward: f32, severity: f32) -> f32 {
    ((report_score_unknown(w, witness, sid, reward, severity) - (REPORT_BAR - REPORT_WOBBLE)) / (2.0 * REPORT_WOBBLE)).clamp(0.0, 1.0)
}
/// The one score, given how much the witness cares for whoever would bear the punishment (`care`, 0..=1).
fn report_score_caring(w: &World, witness: PersonId, care: f32, sid: StatuteId, reward: f32, severity: f32) -> f32 {
    let p = w.person(witness);
    let daily = daily_scale(w, witness);
    let op = opinion(w, witness, sid);
    // What the witness takes the town to think of the rule: informing under one it dislikes costs esteem.
    let town_view = perceived_approval(w, witness, sid);
    let harm = care * (severity / daily).min(6.0);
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
/// than a juror among others). Where what is said is truer than usual
/// (`public::effect_at(.., Candour)` below 1), the caller narrows the doubt by passing `baseless` truthfully and
/// scaling its own error; this function does not know where the court sits.
pub fn would_convict(w: &mut World, judge: PersonId, accused: PersonId, sid: StatuteId, severity: f32, baseless: bool, bar: f32) -> bool {
    lenience(w, judge, accused, sid, severity, baseless) < bar + w.rng.range(-CONVICT_WOBBLE, CONVICT_WOBBLE)
}
/// The chance that `would_convict` comes out true on a true charge.
pub fn convict_propensity(w: &World, judge: PersonId, accused: PersonId, sid: StatuteId, severity: f32, bar: f32) -> f32 {
    ((bar + CONVICT_WOBBLE - lenience(w, judge, accused, sid, severity, false)) / (2.0 * CONVICT_WOBBLE)).clamp(0.0, 1.0)
}

// ------------------------------------------------------------ baseless charges

/// How easily this person could make an official regret wronging them:
/// office, a seat, a place in the state's service, money, friends.
pub fn reprisal(w: &World, t: PersonId) -> f32 {
    let p = w.person(t);
    let actor = Actor::Person(t);
    let mut r = 0.6 * (w.household(p.household).wealth_pct / 100.0).clamp(0.0, 1.0) + 0.04 * p.friends.len().min(10) as f32;
    if w.polity.offices.iter().any(|o| !o.abolished && o.holder == Some(actor)) { r += 1.0; }
    if w.polity.bodies.iter().any(|b| !b.abolished && b.has_member(actor)) { r += 0.6; }
    if p.jobs.iter().any(|e| w.firms.get(e.firm.ix()).is_some_and(|f| f.is_agency())) { r += 0.6; }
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

// ------------------------------------------------------------ buying officials
//
// Any official discretion can be bought: an arrest, a verdict, a permit, a licence, an assessment, an
// inspection, a contract, a vote. Whoever stands to gain decides whether to offer (`would_bribe`,
// `bribe_offer`); the official decides whether to take (`would_take_bribe`). `enforce::offer_bribe` runs the
// exchange; these are the two minds.

/// The most someone would pay to have a decision go their way, when that is worth `stake` coins to them: a part
/// of the stake, and no more than a good part of what the household has to hand.
pub fn bribe_offer(w: &World, payer: PersonId, stake: f32) -> f32 {
    let money = w.hh_of(payer).money.max(0.0);
    (stake.max(0.0) * 0.45).min(money * 0.6)
}

/// Would this person offer `bribe` coins to an official to gain `stake`? They weigh what they keep of the stake
/// against the chance the offer itself is found out and what that would cost them, and against their own
/// scruple about going round the rule (`sid`: the rule being bent, if it is one; their sense of duty to it counts).
pub fn would_bribe(w: &mut World, payer: PersonId, stake: f32, bribe: f32, p_caught: f32, cost_if_caught: f32, sid: Option<StatuteId>) -> bool {
    if bribe <= 0.0 || stake <= bribe { return false; }
    let p = w.person(payer);
    let daily = daily_scale(w, payer);
    let gain = (stake - bribe) / daily;
    let bound = sid.map(|s| duty(w, payer, s)).unwrap_or(p.prefs[Pref::Conformity] * (0.3 + 0.7 * p.trust));
    let scruple = bound * (0.3 + 0.5 * p.prefs[Pref::Fairness]);
    let fear = p_caught.clamp(0.0, 1.0) * (cost_if_caught / daily) * (1.7 - 1.3 * p.prefs[Pref::Risk]);
    gain * (0.5 + 0.5 * p.prefs[Pref::Wealth]) > scruple + fear + w.rng.range(-0.1, 0.1)
}

/// Would an official pocket `bribe` coins to decide someone's way? For: the sum, weighed more by the greedy and by
/// those the state pays poorly. Against: how bound they feel by the rule they would be bending (`sid`, if it is a
/// statute's; otherwise their general sense of what office asks), and the chance of being found out times what
/// that would cost them.
pub fn would_take_bribe(w: &mut World, official: PersonId, bribe: f32, p_caught: f32, cost_if_caught: f32, sid: Option<StatuteId>) -> bool {
    if bribe <= 0.0 { return false; }
    let p = w.person(official);
    let daily = daily_scale(w, official);
    // What the state pays them an hour, against the going wage: the worse paid, the readier.
    let pay = p.jobs.iter().filter(|e| w.firms.get(e.firm.ix()).is_some_and(|f| f.is_agency())).map(|e| e.wage).fold(f32::NAN, f32::max);
    let underpaid = if pay.is_nan() { 1.0 } else { (1.3 - pay / w.stats.median_wage.max(1e-3)).clamp(0.2, 1.3) };
    let gain = (bribe / daily) * (0.4 + 0.8 * p.prefs[Pref::Wealth]) * underpaid;
    let bound = sid.map(|s| duty(w, official, s).min(1.3)).unwrap_or(p.prefs[Pref::Conformity] * (0.4 + 0.6 * p.trust));
    let scruple = bound * (0.6 + 0.6 * p.prefs[Pref::Fairness]);
    let fear = p_caught.clamp(0.0, 1.0) * (cost_if_caught / daily) * (1.7 - 1.3 * p.prefs[Pref::Risk]);
    gain > scruple + fear + w.rng.range(-0.1, 0.1)
}

// ------------------------------------------------------------ the courts and the constitution

/// Would this person go to court against a statute that costs them `burden` coins a day, when bringing the suit
/// costs `cost` coins and the bother of it? They look some weeks ahead, as far as they are patient; coin they can
/// ill spare weighs heavier (`dearness`); and it takes some nerve to sue the government one lives under.
pub fn would_challenge(w: &mut World, p: PersonId, sid: StatuteId, burden: f32, cost: f32) -> bool {
    if burden <= 0.0 { return false; }
    let per = w.person(p);
    let daily = daily_scale(w, p);
    let weeks = 2.0 + 6.0 * per.prefs[Pref::Patience];
    let gain = burden * weeks * DAYS_PER_WEEK as f32 * (0.5 - 0.5 * opinion(w, p, sid)).clamp(0.2, 1.0);
    let price = cost * dearness(w, p) + daily * (1.5 - per.prefs[Pref::Risk]) * (0.5 + per.prefs[Pref::Conformity] * per.trust);
    gain * w.rng.range(0.8, 1.2) > price
}

/// Would this judge strike a statute (or the clause of it named in `offence`) that offends a right or exceeds a
/// competence? That it offends is given (`law::offends` found it); whether a judge acts on that is theirs to
/// decide. For striking: how bound they feel by the constitution (for a right, their sense of duty to the
/// statute that declares it) and their own dislike of the statute. Against: their own liking for it, and what the
/// power that appoints or may remove them might do - which weighs only on a judge who can be removed or whose
/// term will end, and less on one with nerve.
pub fn would_strike(w: &mut World, judge: PersonId, statute: &Statute, offence: &crate::law::Offends) -> bool {
    let p = w.person(judge);
    let op = opinion(w, judge, statute.id);
    let bound = match &offence.ground {
        crate::law::Ground::Right { statute: charter, .. } => duty(w, judge, *charter).min(1.3),
        crate::law::Ground::Competence { .. } => p.prefs[Pref::Conformity] * (0.3 + 0.7 * p.trust),
    };
    let actor = Actor::Person(judge);
    let exposed = w.polity.offices.iter().any(|o| !o.abolished && o.holder == Some(actor) && (!o.def.removal.is_empty() || o.term_ends.is_some()))
        || w.polity.bodies.iter().any(|b| !b.abolished && b.has_member(actor) && (!b.def.removal.is_empty() || b.seat_of(actor).is_some_and(|s| s.term_ends.is_some())));
    // A statute the town at large approves of (as far as the judge can tell) is one whose makers are strong.
    let backing = (0.5 + 0.5 * perceived_approval(w, judge, statute.id)).clamp(0.0, 1.0);
    let fear = if exposed { backing * (0.3 + 0.5 * p.prefs[Pref::Esteem]) * (1.5 - p.prefs[Pref::Risk]) } else { 0.0 };
    0.9 * bound + 0.6 * (-op) - fear > 0.3 + w.rng.range(-0.1, 0.1)
}

// ------------------------------------------------------------ reading the future

/// What a view of a statute (-1..=1) says living under it has done to the
/// person's wellbeing: the reverse of how `life` turns a change in wellbeing
/// into a view. Lets what someone has lived through be set beside a forecast.
pub fn felt_change(view: f32) -> f32 {
    view.signum() * view.abs().min(0.95).atanh() / 8.0
}

/// How a person reads a forecast change in their wellbeing: with error that
/// shrinks with schooling (and with anything that sharpens their foresight: `Effect::Foresight`), and discounted
/// by their patience when the effect lies in the future.
pub fn perceive(w: &mut World, pid: PersonId, delta: f32) -> f32 {
    let p = w.person(pid);
    let noise = w.settings.forecast_noise * (1.2 - p.education) * p.foresight(w.slot);
    let patience = 0.6 + 0.4 * p.prefs[Pref::Patience];
    let n = w.rng.gauss(0.0, noise.max(0.0));
    delta * patience * (1.0 + n)
}

// ------------------------------------------------------------ governing together

/// What going into a coalition is worth to a member of a party asked to join it: its share of the posts, by how much
/// they want standing, and how near the coalition's mind lies to theirs (`nearness`, -1..=1), by how much they care
/// for anything else. Above 0, they would have their party go in.
pub fn coalition_worth(w: &World, pid: PersonId, posts_share: f32, nearness: f32) -> f32 {
    let esteem = w.person(pid).prefs[Pref::Esteem];
    esteem * 2.0 * posts_share + (1.0 - esteem) * nearness
}

/// How a member of a body votes to invest a formateur: for, if their party is in the coalition; otherwise for one
/// they think much like (`kin`, their alignment) or hold in high regard, against one they think unlike, and
/// abstaining between.
pub fn investiture_vote(w: &World, member: PersonId, formateur: PersonId, kin: f32, in_coalition: bool) -> Option<bool> {
    if member == formateur || in_coalition { return Some(true); }
    if kin > 0.4 || regard(w, member, formateur) > 0.7 { Some(true) } else if kin < 0.0 { Some(false) } else { None }
}

/// How hard a central bank's governor leans against what they see: the gap from the mandate (positive: too loose,
/// prices or the peg running up; negative: too tight), as they read it - with anyone's error of reading - and by
/// their caution. -1..=1: positive tightens.
pub fn monetary_stance(w: &mut World, governor: PersonId, gap: f32) -> f32 {
    let caution = w.person(governor).prefs[Pref::Security];
    let seen = perceive(w, governor, gap);
    (seen * (0.6 + 0.8 * caution)).clamp(-1.0, 1.0)
}

// ------------------------------------------------------------ taking what is not theirs
// (added by `life`)

/// What taking `value` coins' worth from someone would weigh on this person's conscience, in coins, apart from any
/// law against it: the more the more they hold to custom and authority, care for neighbours and for fair dealing,
/// and the more they care for the one robbed (`regard`, if a person is the mark); less with nerve. A theft is worth
/// it to them only if what it brings exceeds this and what being seen would cost them; the law's own deterrent is
/// weighed separately (`law::attempt`, `would_break`). Used by `life` for every theft it considers.
pub fn scruple(w: &World, pid: PersonId, victim: Option<PersonId>, value: f32) -> f32 {
    let p = w.person(pid);
    let daily = daily_scale(w, pid);
    let bound = (0.4 + p.prefs[Pref::Conformity] + 0.6 * p.prefs[Pref::Community] + 0.5 * p.prefs[Pref::Fairness] - 0.5 * p.prefs[Pref::Risk]).max(0.05);
    let care = victim.map(|v| regard(w, pid, v)).unwrap_or(0.0);
    bound * (0.8 * daily + 0.8 * value) + care * value * 2.0
}

// research: an outlay now for an uncertain return later.
/// How much an uncertain return later is worth to this person now, in coins: `gain` (their best reckoning of it)
/// after about `wait_days`, discounted by how little they weigh the future (`Pref::Patience`: a day's wait costs the
/// impatient more), and shaded for the uncertainty - the reckoning may be out by about `spread` of itself either way
/// - by how little they like a gamble (`Pref::Risk`). No dice.
pub fn venture_value(w: &World, pid: PersonId, gain: f32, spread: f32, wait_days: f32) -> f32 {
    staked_value(w, pid, gain, spread, wait_days, 1.0)
}

/// `venture_value` for an outlay that is `share` (0..=1) of all the person's household has: a coin weighs less the
/// more coins one has, so a doubt over a sum that is a small part of one's means is a small worry, and over one's
/// all a large one.
fn staked_value(w: &World, pid: PersonId, gain: f32, spread: f32, wait_days: f32, share: f32) -> f32 {
    let Some(per) = w.get_person(pid) else { return 0.0 };
    let (patience, risk) = (per.prefs[Pref::Patience].clamp(0.0, 1.0), per.prefs[Pref::Risk].clamp(0.0, 1.0));
    let horizon = 30.0 + 300.0 * patience;
    let later = (-wait_days.max(0.0) / horizon).exp();
    let caution = (1.0 - risk) * 0.5 * spread.clamp(0.0, 1.5) * share.clamp(0.0, 1.0).sqrt();
    gain.max(0.0) * later * (1.0 - caution).max(0.05)
}

/// What laying out `cost` of their household's means for an uncertain `gain` later (as `venture_value`) is worth to
/// this person now, less the outlay: the doubt weighed by how large a part of the household's coin the outlay is.
pub fn venture_surplus(w: &World, pid: PersonId, gain: f32, spread: f32, cost: f32, wait_days: f32) -> f32 {
    let Some(per) = w.get_person(pid) else { return f32::MIN };
    let h = &w.households[per.household.ix()];
    let means = (h.money + h.deposited()).max(1e-3);
    staked_value(w, pid, gain, spread, wait_days, cost.max(0.0) / means) - cost.max(0.0)
}

// provisioning: food laid by, bought or made.
/// What laying by food is worth to someone, per point of sustenance it holds, in the planner's units: as pressing as
/// eating is to them now (never less than a quarter of how much they care for it: `weight`), as they like the dish
/// (`liking`), and by how short the household's larder stands of what it means to hold (`short`, 0..=1) - a little
/// even when it is full. The one measure whether the food is bought (`life::errands::shopping`) or made with their
/// own hands (`life::tend`): set beside wage work, a stint of making is worth this times what it yields a slot.
pub fn provision_worth(urgency: f32, weight: f32, liking: f32, short: f32) -> f32 { urgency.max(0.25 * weight) * liking * (0.3 + 2.0 * short.clamp(0.0, 1.0)) }

/// Days of eating a house lays in of food that spoils `spoils` a night (0..1): no more than loses about a third of
/// itself a night (`0.35 / spoils`), but never so little that a night's spoiling leaves less than a day's eating and
/// half a day besides - what sees a house that shops once a day, after work, through to the next time.
pub fn fresh_days(spoils: f32) -> f32 { (0.35 / spoils.max(1e-3)).max(1.0 / (1.0 - spoils).max(0.3) + 0.5).clamp(1.0, 4.0) }

/// Making a thing oneself is worth no more than buying it: a unit made with one's own hands is worth what having it
/// is worth (`worth`, planner units), or, where someone sells it (`price`) and the purse bears it, what buying it
/// would cost them, as dear as coin is to them (`coin`, planner units a coin) - whichever is less.
pub fn made_worth(worth: f32, price: Option<f32>, coin: f32) -> f32 { price.map_or(worth, |p| worth.min(p * coin)) }

/// Where it could be bought instead, making a thing oneself is weighed as work for a wage: an hour of it earns what
/// it makes (`an_hour` units) at what buying that would cost (`price`), and is worth their while only if that comes
/// to the least they would work an hour for (`reserve`: `economy::reservation_wage`). A house that can buy its bread
/// for less than its hours are worth to it buys it, and spends the hours as it likes. What cannot be had for coin
/// (`price` None) is made whatever the hour earns.
pub fn worth_making(an_hour: f32, price: Option<f32>, reserve: f32) -> bool { price.is_none_or(|p| p * an_hour >= reserve) }

/// The most a firm pays for a unit of a tool its line works with: the output the tool adds to a batch (`added`
/// coins) over the units of it a batch wears out (`wear`) - what having it is worth - and never more than the
/// traders ask for it where they carry it (`import`): no one pays a neighbour more than it could have elsewhere.
pub fn tool_bid(added: f32, wear: f32, import: Option<f32>) -> f32 { let worth = added / wear.max(1e-6); import.map_or(worth, |a| worth.min(a)) }

/// The share of the crop the holder of idle ground takes from whoever works it with no coin passing (on shares):
/// half, the custom of the country. A holder lets idle ground on these terms to anyone who asks: any share beats the
/// nothing idle ground brings in. (Ground a firm's line works is not idle.)
pub const CROP_SHARE: f32 = 0.5;

// shelter: a roof raised and kept with one's own hands.
/// What a household's own work on its roof is worth to it, as a multiple of what it would cost to have it done (a
/// builder's hour, the stuff at its price): at least that, and for a roof they lack, as much more as the roof is
/// worth to them (`gain`: over the days they look ahead to) over what raising it costs (`cost`).
pub fn roof_work(gain: f32, cost: f32) -> f32 { (gain / cost.max(1e-3)).max(1.0) }

/// Would the holder of an idle plot (`holder`: who answers for it) let a household without a roof raise one on it?
/// As they care for the one asking (`regard`): kin, friends, the kindly; a stranger seldom.
pub fn grants_leave(w: &World, holder: Option<PersonId>, asker: PersonId) -> bool { holder.is_some_and(|o| regard(w, o, asker) >= LEAVE_REGARD) }
const LEAVE_REGARD: f32 = 0.3;

// property: what an owner asks to part with what they hold.
/// The least an owner would take for a holding someone asks to buy (`pid` the one who decides: a household's
/// head, a firm's manager; none for the town): its price on the market, or what it brings them (`a_day`: rent, or
/// the roof it puts over their own heads) over the days they look ahead to, whichever is more; and where it is their
/// home, more again by how much they mind change (`Pref::Continuity`), and the bother of the move (`home`).
pub fn parting_price(w: &World, pid: Option<PersonId>, market: f32, a_day: f32, home: Option<f32>) -> f32 {
    let (patience, continuity) = pid.and_then(|p| w.get_person(p)).map(|p| (p.prefs[Pref::Patience].clamp(0.0, 1.0), p.prefs[Pref::Continuity].clamp(0.0, 1.0))).unwrap_or((0.5, 0.5));
    let keep = market.max(0.0).max(a_day.max(0.0) * (30.0 + 300.0 * patience));
    match home { Some(bother) => keep * (1.25 + 0.75 * continuity) + bother.max(0.0), None => keep }
}

// lending: coin now against coin and interest later, from a borrower who may not pay.
/// What a coin lent is worth to this person now, in coins: lent at `rate` a day and repaid in equal parts with its
/// interest over `term_days` (so on average back after about half the term), by a borrower they reckon fails to pay
/// with chance `p_default`, losing then about `loss` of what is owed. A `venture_value` like any other: their
/// patience discounts the wait, their taste for risk the doubt.
pub fn lending_value(w: &World, pid: PersonId, rate: f32, p_default: f32, loss: f32, term_days: f32) -> f32 {
    let half = 0.5 * term_days.max(1.0);
    let lost = (p_default * loss).clamp(0.0, 1.0);
    let spread = (0.1 + 2.0 * lost).min(1.5);
    venture_value(w, pid, (1.0 + rate.max(0.0) * half) * (1.0 - lost), spread, half + 3.5)
}

/// The least interest a day at which this person would lend on those terms (`lending_value` worth the coin it
/// costs them now); infinite if no rate would do (a borrower they are sure will not pay).
pub fn lending_rate(w: &World, pid: PersonId, p_default: f32, loss: f32, term_days: f32) -> f32 {
    let half = 0.5 * term_days.max(1.0);
    let k = lending_value(w, pid, 0.0, p_default, loss, term_days);
    if !(k > 1e-4) { return f32::INFINITY; }
    ((1.0 / k - 1.0) / half).max(0.0)
}

/// How likely this person (or, with none, the ordinary lender) reckons it that a treasury will fail to pay what it
/// owes: its record with lenders (`reneged`: a share of what fell due it failed to pay, lately), how heavily what
/// it owes each week (`weekly_due`, this loan's included) weighs on what it takes in a week (`weekly_takings`),
/// as far as the town's records let them see it (`clarity`, 0..=1; else they guess at middling), and how far
/// they trust the government at all.
pub fn public_default_risk(w: &World, pid: Option<PersonId>, reneged: f32, weekly_due: f32, weekly_takings: f32, clarity: f32) -> f32 {
    let record = (0.8 * reneged.max(0.0)).min(0.8);
    let load = weekly_due.max(0.0) / weekly_takings.max(1.0);
    let seen = clarity.clamp(0.0, 1.0) * load + (1.0 - clarity.clamp(0.0, 1.0)) * 0.5;
    let strain = 0.7 * ((seen - 0.25) / 0.75).clamp(0.0, 1.0);
    let trust = pid.and_then(|p| w.get_person(p)).map(|p| p.trust).unwrap_or(0.5).clamp(0.0, 1.0);
    let doubt = 0.2 * (1.0 - trust);
    1.0 - (1.0 - record) * (1.0 - strain) * (1.0 - doubt)
}

/// Would this person lay out `cost` coins (their own or what they answer for) for an uncertain return later? When
/// what it is worth to them (`venture_value`), with a wobble of the day's mood, beats the outlay. Founding, research,
/// any investment whose payoff is a reckoning: one arithmetic for everyone.
pub fn would_venture(w: &mut World, pid: PersonId, gain: f32, spread: f32, cost: f32, wait_days: f32) -> bool {
    let v = venture_value(w, pid, gain, spread, wait_days);
    let mood = (0.2 * w.rng.gauss(0.0, 1.0)).exp();
    v * mood > cost.max(0.0)
}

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

// ------------------------------------------------------------ protest

/// What an afternoon in the square costs someone with work today, with a comfortable sum put by (more with less).
const LOST_PAY: f32 = 0.1;
/// What an afternoon of their own costs anyone, besides pay: the hours are not spent at home, with their own, on
/// their own affairs; more for those who prize their free time.
const OWN_TIME: f32 = 0.1;
/// How much less there is to say each further time one goes out in a day.
const SAID_ALREADY: f32 = 0.25;
/// And each further day running that one has stood there.
const WEARY: f32 = 0.02;
/// Days in the square that came to nothing after which someone has half the heart for it they had.
const VAIN_DAYS: f32 = 5.0;
/// The part of what draws someone to the square that is what their being there adds to what the crowd can get
/// done (the rest is saying it, and standing with others): one more adds less the more are out already.
const INSTRUMENTAL: f32 = 0.5;

/// One person's going to the square, term by term. What draws them: their quarrel with the government (distrust:
/// what they have come to hold against it - a life gone worse under it, punishment under rules they reject,
/// promises not kept) and their worst grudge against a statute, as far as they still believe standing there gets
/// anywhere (days that came to nothing wear it down), and as far as their being there adds anything (in a crowd
/// most of the town has joined, one more adds little but their voice). What holds them back: nerve against the
/// crowd already out, pay forgone, the afternoon itself, having said it already.
#[derive(Clone, Copy, Debug, Default)]
pub struct Protest {
    pub distrust: f32,
    pub cause: Option<StatuteId>,
    pub cause_weight: f32,
    pub stake: f32,
    /// Their heart for it, 0..=1: how far they still think it worth standing out.
    pub heart: f32,
    /// What their being there adds, 0..=1: all of it in an empty square, their voice alone in a full one.
    pub adds: f32,
    pub nerve: f32,
    pub pay: f32,
    pub time: f32,
    pub said: f32,
}
/// How aggrieved someone must be before they take to the square with no particular statute to blame.
pub const MIN_GRIEVANCE: f32 = 0.25;
impl Protest {
    /// Someone with no statute to blame and no deep quarrel with the government stays home, however large the
    /// crowd; so does someone with more to lose by a change of rules than to gain.
    pub fn barred(&self) -> bool { (self.cause.is_none() && self.distrust < MIN_GRIEVANCE) || self.stake < 0.0 }
    pub fn draw(&self) -> f32 { self.heart * self.adds * (self.distrust + 0.3 * self.cause_weight) }
    pub fn hold(&self) -> f32 { self.nerve + self.pay + self.time + self.said }
    pub fn goes(&self) -> bool { !self.barred() && self.draw() > self.hold() }
}

/// A person's quarrel with the government as such: how far they have lost trust in it. (Trust already answers to
/// how they fare against the life they were used to, so that fall is not counted twice.)
pub fn grievance(w: &World, pid: PersonId) -> f32 {
    w.persons.get(pid.ix()).map(|per| ((0.5 - per.trust) * 1.6).clamp(0.0, 0.8)).unwrap_or(0.0)
}

/// The terms on which `pid` would go to the square now: with their quarrel (`grievance`), their worst grudge and
/// stake in change (from `gov`), against a crowd of `crowd` (share of adults) with `stints` outings today.
pub fn protest_weighing(w: &World, pid: PersonId, distrust: f32, cause: Option<(StatuteId, f32)>, stake: f32, crowd: f32, stints: u8) -> Protest {
    let per = w.person(pid);
    // It takes less nerve to join a crowd than to start one, and conformists take heart from a crowd soonest.
    let safety = (crowd * (1.2 + 2.4 * per.prefs[Pref::Conformity])).min(0.9);
    let nerve = (0.9 - 0.7 * per.prefs[Pref::Risk]) * (1.0 - safety);
    // An afternoon in the square is an afternoon's pay forgone for anyone with work today, and the afternoon itself.
    let pay = if !per.jobs.is_empty() && !w.is_rest_day() { LOST_PAY * dearness(w, pid) } else { 0.0 };
    let time = OWN_TIME * (0.5 + per.prefs[Pref::Leisure]);
    let said = SAID_ALREADY * stints as f32 + WEARY * per.civic.days_out.min(14) as f32;
    let heart = 1.0 / (1.0 + per.civic.vain.max(0.0) / VAIN_DAYS);
    let adds = 1.0 - INSTRUMENTAL * crowd.clamp(0.0, 1.0);
    let (cause, cause_weight) = cause.map(|(s, x)| (Some(s), x)).unwrap_or((None, 0.0));
    Protest { distrust, cause, cause_weight, stake, heart, adds, nerve, pay, time, said }
}
