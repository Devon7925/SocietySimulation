//! Wellbeing: eight parts, each about -1..=1, weighed by the person's own preferences (the first eight `Pref`s)
//! into the one number they try to raise:
//!
//! | part | from |
//! |---|---|
//! | comfort | sustenance, rest, health, comfort and safety levels over the day, and a roof (its quality), each weighed as the person weighs them (`Within::comfort`) |
//! | leisure | company, diversion and intimacy levels over the day, and the hours that were their own (`Within::leisure`) |
//! | empathy | how those they are close to fare: a closeness-weighted sum of their own wellbeing, bent so each more counts for less (`empathy`) |
//! | autonomy | minus what rules stopped them doing or made them do (`Felt::constrained`) and being watched |
//! | continuity | minus how much the rules and their own circumstances have lately changed; plus custom kept |
//! | esteem | the standing level, wealth rank, how those they are close to regard them (`agree::circle`), honours |
//! | curiosity | what they learned today |
//! | meaning | rites kept, and the wish for children met (`children_term`) |
//!
//! Also trust in the government (as v1) and the weekly tending of friendships.
use crate::codex::{Effect, GoodClass, Venue};
use crate::decide;
use crate::public::PlaceEffect;
use crate::types::*;

/// How much a person's own wellbeing counts in how they take those they deal with to fare, beside a close friend.
/// Nightly smoothing: parts settle over about a week.
const SMOOTH: f32 = 1.0 / 6.0;
/// "How they used to fare" is an average over about a month.
const BASELINE: f32 = 1.0 / 28.0;

#[inline]
fn sat(x: f32) -> f32 { let x = x.max(0.0); x / (1.0 + x) }

/// Trust lost a night when what the law promises someone goes wholly unpaid and it is all they live on (less in
/// proportion to the share unpaid, and to the square root of its share of their living).
const BROKEN: f32 = 0.03;
/// Of the trust a broken promise cost, the share restored each night it is kept again.
const MADE_GOOD: f32 = 0.15;
/// How the memory of a broken promise not made good fades, a night.
const LET_DOWN_FADES: f32 = 0.99;
/// A want level 0..100 as a part's term in -1..1: the more of a want is met, the less a point more adds, and a
/// want wholly met takes no more (the term's slope falls evenly from the empty end to nothing at the full). An
/// isoelastic term (the shape found for the utility of income, elasticity about 1.26) was tried in its place and
/// fed people worse: steep only at the very bottom, it had them eat a mouthful whenever a want touched empty.
#[inline]
fn lvl(x: f32) -> f32 { let short = (1.0 - x / 100.0).clamp(0.0, 1.0); 1.0 - 2.0 * short * short }

/// How deep want of a basic need weighs, beyond its share of ordinary comfort: each need's shortfall `s` (0 met,
/// 1 wholly unmet, on the want curve `lvl`) costs its share of comfort times `s`, as before, and also the rest of
/// comfort times `s` to this power, so that want of any one of them wholly unmet takes comfort to its floor whatever
/// the others and whatever its share, while a need nearly met costs little more than its share. Plenty of rest does
/// not make up for an empty belly; and each need's worth stays its own, so a deeper want of one does not silence
/// the worth of meeting another (a power mean of the shortfalls, which does, fed people worse). Four puts moderate
/// hunger (a want level near 30) at about a twentieth of the range of wellbeing and severe hunger (near 10) at about
/// a fourteenth, the size of a threefold difference in income in the Gallup World Poll (sources in the design
/// notes, section 15).
const DEEP_POWER: f32 = 4.0;

/// A want level 0..100 as the two terms wellbeing takes it in: its curve (`lvl`), and the deep shortfall of a basic
/// need (`DEEP_POWER`). (The value function's terms in each want.)
pub fn want_terms(x: f32) -> [f32; 2] { let s = (0.5 * (1.0 - lvl(x))).clamp(0.0, 1.0); [lvl(x), s.powf(DEEP_POWER)] }

/// The comfort part from the body's want levels and how well they are housed (home quality 0..~1, or None for
/// nobody's roof), each term weighed as this person weighs it (`Within::comfort`), with deep want weighing beyond
/// its share (`DEEP_POWER`); below -1 where more than one basic need is wholly unmet. The term every estimator of
/// comfort shares.
pub fn comfort_part_with(within: &Within, levels: &[f32; N_WANT], housed: Option<f32>) -> f32 {
    let roof = match housed { Some(q) => (0.2 + 0.8 * q).min(1.0), None => -1.0 };
    let t = [lvl(levels[Want::Sustenance as usize]), lvl(levels[Want::Rest as usize]), lvl(levels[Want::Health as usize]), lvl(levels[Want::Comfort as usize]), roof, lvl(levels[Want::Safety as usize])];
    let short: f32 = (0..t.len()).map(|k| {
        let (w, s) = (within.comfort[k], (0.5 * (1.0 - t[k])).clamp(0.0, 1.0));
        w * s + (1.0 - w) * s.powf(DEEP_POWER)
    }).sum();
    (1.0 - 2.0 * short).min(1.0)
}

/// The comfort part as anyone would weigh it on average (all its terms alike).
pub fn comfort_part(levels: &[f32; N_WANT], housed: Option<f32>) -> f32 { comfort_part_with(&Within::default(), levels, housed) }

/// Empathy: how the people they are close to are faring, as a sum with diminishing returns. Each person on their
/// list counts by closeness raised to the steepness their `Closeness` preference sets (its odds: at an even
/// preference, as close as they are; near one, only the closest; near nothing, all nearly alike), times how that
/// person is faring (their own wellbeing); the sum is bent so that each more counts for less: `s / (1 + |s|)`.
pub fn empathy(w: &World, p: &Person) -> f32 { let s = empathy_sum(w, p); s / (1.0 + s.abs()) }

/// The empathy part with one person more on their list, as close as `closeness`, faring as `fares`.
pub fn empathy_with(w: &World, p: &Person, closeness: f32, fares: f32) -> f32 {
    let s = empathy_sum(w, p) + closeness.clamp(0.0, 1.0).powf(steepness(p)) * fares;
    s / (1.0 + s.abs())
}

/// The closeness-weighted sum the empathy part bends.
fn empathy_sum(w: &World, p: &Person) -> f32 {
    let k = steepness(p);
    p.friends.iter().take(32).filter_map(|f| {
        let o = w.persons.get(f.id.ix()).filter(|o| o.present)?;
        Some(f.affinity.clamp(0.0, 1.0).powf(k) * o.wellbeing.own)
    }).sum()
}

/// The steepness of a person's care with closeness (the odds of their `Closeness` preference).
pub fn steepness(p: &Person) -> f32 { let c = p.prefs[Pref::Closeness].clamp(1e-3, 1.0 - 1e-3); c / (1.0 - c) }

/// What a unit more of someone's own wellbeing is worth to `p`'s empathy part: the slope of the bent sum, at that
/// person's closeness.
pub fn empathy_slope(w: &World, p: &Person, of: PersonId) -> f32 {
    let c = p.affinity(of);
    if c <= 0.0 { return 0.0; }
    c.clamp(0.0, 1.0).powf(steepness(p)) / (1.0 + empathy_sum(w, p).abs()).powi(2)
}

/// The wish for children met, as a term of the meaning part (-1..1): nothing wished, nothing; wished, the more of
/// their own children living the better, each adding less (`sat`), weighed by how much they wish for them
/// (`Pref::Children`) against the rest of what gives their life meaning.
pub fn children_term(p: &Person, n: f32) -> f32 { p.prefs[Pref::Children].clamp(0.0, 1.0) * (2.0 * sat(n) - 1.0) }

/// An estimate, for anyone weighing a large change, of the comfort part this person would have living in a home of
/// quality `home` (None: sleeping rough) on `income` coins a day: how well fed they could keep themselves on it
/// against the cost of living, and how well they would rest and keep warm in such a place. (`housing` asks this of
/// a dwelling, `economy` of an engagement.)
pub fn comfort_at(w: &World, p: PersonId, home: Option<f32>, income: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let col = w.stats.cost_of_living.max(0.01);
    let fed = (income / col).clamp(0.0, 2.0);
    let mut lv = per.wants;
    lv[Want::Sustenance as usize] = (35.0 + 30.0 * fed).min(95.0);
    let q = home.unwrap_or(0.0);
    lv[Want::Rest as usize] = (55.0 + 35.0 * q.min(1.2)) * if home.is_some() { 1.0 } else { 0.7 };
    lv[Want::Comfort as usize] = (35.0 + 45.0 * q.min(1.2) + 10.0 * fed.min(1.0)) * if home.is_some() { 1.0 } else { 0.5 };
    comfort_part(&lv, home)
}

/// What everyone in town shares - how much the law has lately changed, which is proclaimed (taken nightly; read
/// by every person's wellbeing without walking the town).
fn t_churn(w: &World) -> f32 { w.life.town.churn }

fn take_town(w: &mut World) {
    let today = w.day();
    let mut churn = 0.0;
    for s in &w.statutes {
        if s.passed_by.contains("founding") { continue; }
        for d in [s.enacted_day, s.repealed_day].into_iter().flatten() {
            let age = today - d;
            if (0..14).contains(&age) { churn += (1.0 - age as f32 / 14.0) * if s.is_constitutional() { 2.0 } else { 1.0 }; }
        }
    }
    w.life.town.churn = churn;
}

/// The ten parts for one person as things stand: from the day's average want levels (`day`, if given) or the
/// levels now, `Felt` so far today, the household and kin as last night, the town as last night. Cheap.
fn parts(w: &World, pid: PersonId, day_levels: Option<[f32; N_WANT]>) -> [f32; N_PARTS] { parts_with(w, pid, day_levels, 0.0) }

fn parts_with(w: &World, pid: PersonId, day_levels: Option<[f32; N_WANT]>, extra_free: f32) -> [f32; N_PARTS] {
    let p = &w.persons[pid.ix()];
    let h = &w.households[p.household.ix()];
    let today = w.day();
    let daily = decide::daily_scale(w, pid);
    let levels = day_levels.unwrap_or_else(|| { let mut l = [0.0; N_WANT]; for want in ALL_WANTS { l[want as usize] = super::want_now(w, pid, want); } l });
    let mut out = [0.0f32; N_PARTS];

    // comfort: the body's needs, a roof, feeling safe.
    let housed = w.home_unit_of(p.household).map(|_| crate::housing::home_quality(w, p.household));
    out[Pref::Comfort as usize] = comfort_part_with(&p.within, &levels, housed);

    // leisure: company, amusement, intimacy, hours of one's own (judged against a day's waking hours).
    let free = if p.mind.day == today { ((p.mind.free as f32 + extra_free) / (10.0 * SLOTS_PER_HOUR as f32)).min(1.5) } else { 0.6 };
    let t = [lvl(levels[Want::Company as usize]), lvl(levels[Want::Diversion as usize]), lvl(levels[Want::Intimacy as usize]), ((free - 0.5) * 1.6).clamp(-1.0, 1.0)];
    let rho = p.within.relish.clamp(0.0, 1.0);
    out[Pref::Leisure as usize] = ((1.0 - rho) * (0..t.len()).map(|k| p.within.leisure[k] * t[k]).sum::<f32>() + rho * relish_term(p.felt.relished)).clamp(-1.0, 1.0);

    // empathy: how those they are close to fare.
    out[Pref::Empathy as usize] = empathy(w, p);

    // autonomy
    let f = &p.felt;
    out[Pref::Autonomy as usize] = (0.5 - 1.5 * sat(f.constrained / daily + 0.15 * f.watched.max(0.0))).clamp(-1.0, 1.0);

    // continuity: rules and circumstances changing.
    out[Pref::Continuity as usize] = (0.4 - 0.3 * t_churn(w) - p.mind.upheaval).clamp(-1.0, 1.0);

    // esteem: the standing they keep among others, their rank in what they hold, how those they are close to
    // regard them for promises kept and broken and gifts given, and honours paid them.
    out[Pref::Esteem as usize] = ((lvl(levels[Want::Standing as usize]) + (h.wealth_pct - 50.0) / 50.0 + p.memory.regard) / 3.0 + sat(f.honored)).clamp(-1.0, 1.0);

    // curiosity: what they learned today; meaning: the rites they kept.
    out[Pref::Curiosity as usize] = 2.0 * sat(f.learned) - 1.0;
    let kids = p.children.iter().filter(|c| w.persons.get(c.ix()).is_some_and(|c| c.alive)).count() as f32;
    out[Pref::Meaning as usize] = (1.0 - p.prefs[Pref::Children].clamp(0.0, 1.0)) * (2.0 * sat(f.rites) - 1.0) + children_term(p, kids);
    out
}

/// The pleasure of a day's eating as a term of leisure: the servings relished (`life::relish`), each counting for
/// less than the last, from -1 with nothing relished (the bend learning's term has).
fn relish_term(e: f32) -> f32 { 2.0 * sat(e) - 1.0 }

/// What relishing `servings` more today adds to each of this person's parts.
pub fn relish_slope(w: &World, p: PersonId, servings: f32) -> [f32; N_PARTS] {
    let mut out = [0.0; N_PARTS];
    let Some(per) = w.get_person(p) else { return out };
    let e = per.felt.relished;
    out[Pref::Leisure as usize] = per.within.relish.clamp(0.0, 1.0) * (relish_term(e + servings) - relish_term(e));
    out
}

/// What a free slot more today adds to each of this person's parts (the leisure of hours of one's own).
pub fn free_slope(w: &World, p: PersonId) -> [f32; N_PARTS] {
    if w.get_person(p).is_none() { return [0.0; N_PARTS]; }
    let (a, b) = (parts_with(w, p, None, 0.0), parts_with(w, p, None, 1.0));
    let mut out = [0.0; N_PARTS];
    for k in 0..N_PARTS { out[k] = b[k] - a[k]; }
    out
}

/// What a roof (of quality `q`) over them adds to each of this person's parts, for a day, against sleeping rough.
pub fn roof_slope(w: &World, p: PersonId, q: f32) -> [f32; N_PARTS] {
    let mut out = [0.0; N_PARTS];
    let Some(per) = w.get_person(p) else { return out };
    let _ = per;
    let mut l = [0.0; N_WANT];
    for x in ALL_WANTS { l[x as usize] = super::want_now(w, p, x); }
    out[Pref::Comfort as usize] = comfort_part(&l, Some(q)) - comfort_part(&l, None);
    out
}

/// What a point more of a want, held for a day, adds to each of this person's parts as things stand (the slope of
/// the parts in the want's level: what `npu` seeds its first look ahead with).
pub fn part_slope(w: &World, p: PersonId, want: Want) -> [f32; N_PARTS] { part_slope_at(w, p, want, super::want_now(w, p, want)) }

/// As `part_slope`, with the want at `level` (the rest as they stand).
pub fn part_slope_at(w: &World, p: PersonId, want: Want, level: f32) -> [f32; N_PARTS] {
    if w.get_person(p).is_none() { return [0.0; N_PARTS]; }
    let mut l = [0.0; N_WANT];
    for x in ALL_WANTS { l[x as usize] = super::want_now(w, p, x); }
    let i = want as usize;
    l[i] = level.clamp(0.0, 100.0);
    let (lo, hi) = (l[i].min(99.0), l[i].min(99.0) + 1.0);
    l[i] = lo;
    let a = parts(w, p, Some(l));
    l[i] = hi;
    let b = parts(w, p, Some(l));
    let mut out = [0.0; N_PARTS];
    for k in 0..N_PARTS { out[k] = b[k] - a[k]; }
    out
}

/// The ten parts as things stand this instant (want levels now, `Felt` so far today).
pub fn parts_now(w: &World, p: PersonId) -> [f32; N_PARTS] {
    if w.get_person(p).is_none() { return [0.0; N_PARTS]; }
    parts(w, p, None)
}

/// How much more than usual offences by or against this person, or harm to them, are noticed or blunted by what
/// they have taken (`Effect::Watch` / `Candour` / `Shield` worked on a person): the multiple of that kind on them
/// (1.0 if nothing). `PlaceEffect::Watch` and `Candour` are the kinds a person can carry. For `enforce` (whether
/// an offence against them is seen; whether what they say is believed) and for a thief sizing them up.
pub fn ward(w: &World, p: PersonId, kind: PlaceEffect) -> f32 {
    let Some(per) = w.get_person(p) else { return 1.0 };
    per.mind.wards.iter().filter(|(_, u)| *u > w.slot).filter_map(|(e, _)| match (e, kind) {
        (Effect::Watch { factor }, PlaceEffect::Watch) => Some(*factor),
        (Effect::Candour { factor }, PlaceEffect::Candour) => Some(*factor),
        _ => None,
    }).product()
}

/// The multiple by which a hazard's harm to this person is cut by what they carry (1.0 if nothing).
pub fn shield(w: &World, p: PersonId, hazard: HazardId) -> f32 {
    let Some(per) = w.get_person(p) else { return 1.0 };
    per.mind.wards.iter().filter(|(_, u)| *u > w.slot).filter_map(|(e, _)| match e { Effect::Shield { hazard: h, factor } if *h == hazard => Some(*factor), _ => None }).product()
}

/// Lasting `Disposition` doses shift expressed preferences while they last: apply the difference between what the
/// doses now say and what was last applied (so a dose wearing off takes its shift away again). Walks everyone.
pub fn apply_dispositions(w: &mut World) {
    let slot = w.slot;
    for per in w.persons.iter_mut().filter(|p| p.present) {
        let mut target = [0.0f32; N_PREFS];
        for d in per.doses.iter().filter(|d| d.until > slot) {
            if let Effect::Disposition { pref, shift, heritable: false, .. } = d.effect { if let Some(t) = target.get_mut(pref as usize) { *t += shift; } }
        }
        for k in 0..N_PREFS {
            let delta = target[k] - per.mind.applied[k];
            if delta.abs() > 1e-6 { per.prefs.0[k] = (per.prefs.0[k] + delta).clamp(0.0, 1.0); per.mind.applied[k] = target[k]; }
        }
    }
}

/// The weekday on which friendships are tended: the first day of rest by custom, or the first of the week.
pub fn friendship_day(w: &World) -> u32 { w.codex.culture.rest_days.first().copied().unwrap_or(0) as u32 }

/// Weekly: friendships not kept up fade a little, and the faintest are forgotten when the list is long.
pub fn tend_friendships(w: &mut World) {
    for p in w.persons.iter_mut() {
        if !p.present || p.friends.is_empty() { continue; }
        for f in p.friends.iter_mut() { f.affinity *= 0.98; }
        if p.friends.len() > 16 {
            p.friends.retain(|f| f.affinity >= 0.03);
            while p.friends.len() > 16 {
                let mut weakest = 0;
                for k in 1..p.friends.len() { if p.friends[k].affinity < p.friends[weakest].affinity { weakest = k; } }
                p.friends.remove(weakest);
            }
        }
    }
}

/// Night: fold the day into everyone's wellbeing and trust, clear `felt`. Walks everyone (a few times).
pub fn nightly(w: &mut World) {
    let n = w.persons.len();
    // (The day's sums were run to its end by `end_of_day`, without catching anyone up.)
    // What changed in each person's own circumstances today.
    for i in 0..n {
        if !w.persons[i].present { continue; }
        let hh = w.persons[i].household;
        let size = w.households[hh.ix()].members.len().min(255) as u8;
        let home = w.home_place_of(hh);
        let p = &mut w.persons[i];
        let jobs = p.jobs.iter().fold(0u32, |a, e| a.wrapping_mul(31).wrapping_add(e.firm.0 + 1));
        let m = &mut p.mind;
        let mut up = 0.0;
        if m.seen {
            if jobs != m.snap_jobs { up += if p.jobs.is_empty() { 0.5 } else { 0.3 }; }
            if home != m.snap_home { up += if home.is_none() { 0.8 } else { 0.4 }; }
            if hh != m.snap_household || size != m.snap_size { up += 0.3; }
            let rel = (p.income.avg - m.income_base).abs() / m.income_base.max(1.0);
            up += 0.1 * rel.min(1.0);
            m.income_base += 0.1 * (p.income.avg - m.income_base);
        } else { m.income_base = p.income.avg; }
        m.upheaval = (m.upheaval * 0.85 + up).min(1.5);
        m.snap_jobs = jobs;
        m.snap_home = home;
        m.snap_household = hh;
        m.snap_size = size;
    }
    // Which rules people were punished under today.
    let mut punishing: Vec<StatuteId> = Vec::new();
    for s in &w.statutes {
        let seen = w.life.punished_seen.iter().find(|(id, _)| *id == s.id).map(|x| x.1).unwrap_or(0);
        if s.stats.punished > seen { punishing.push(s.id); }
    }
    w.life.punished_seen = w.statutes.iter().filter(|s| s.stats.punished > 0).map(|s| (s.id, s.stats.punished)).collect();

    // Newcomers have no standing wellbeing for kin and neighbours to go by yet: their own part first.
    for i in 0..n {
        if !w.persons[i].present || w.persons[i].mind.seen { continue; }
        let pid = PersonId(i as u32);
        let own = super::reweigh(&w.persons[i].prefs, parts(w, pid, day_levels(&w.persons[i]))).own;
        w.persons[i].wellbeing.own = own;
    }
    // Everyone's day, against the same evening's picture of everyone else.
    let mut today: Vec<[f32; N_PARTS]> = Vec::with_capacity(n);
    for i in 0..n {
        let p = &w.persons[i];
        if !p.present { today.push([0.0; N_PARTS]); continue; }
        today.push(parts(w, PersonId(i as u32), day_levels(p)));
    }
    // The futures keep each person's day, part by part (`npu`): the realised utility they are measured by.
    if w.life.record_days { w.life.day_parts = today.clone(); }
    for i in 0..n {
        if !w.persons[i].present { continue; }
        let pid = PersonId(i as u32);
        let daily = decide::daily_scale(w, pid);
        let public_pay_owed = { let p = &w.persons[i]; p.work.unpaid_days > 0 && p.jobs.iter().any(|e| w.firms.get(e.firm.ix()).is_some_and(|f| f.is_agency())) };
        let reject = if punishing.is_empty() { 0.3 } else { let p = &w.persons[i]; punishing.iter().map(|s| (-p.opinion(*s).unwrap_or(0.0)).max(0.0)).sum::<f32>() / punishing.len() as f32 };
        let p = &mut w.persons[i];
        let mut parts = p.wellbeing.parts;
        if p.mind.seen { for k in 0..N_PARTS { parts[k] += SMOOTH * (today[i][k] - parts[k]); } } else { parts = today[i]; }
        p.wellbeing = super::reweigh(&p.prefs, parts);
        let total = p.wellbeing.total;
        if !p.mind.seen { p.mind.base = total; p.mind.seen = true; }
        // Trust drifts toward how they are faring against how they used to...
        let faring = total - p.mind.base;
        let target = (0.5 + 2.5 * faring + 0.3 * total).clamp(0.0, 1.0);
        let mut trust = p.trust + 0.08 * (target - p.trust);
        // ...falls when they are punished, the more so under rules they reject...
        if p.felt.punished > 0.0 { trust -= sat(p.felt.punished / daily) * (0.02 + 0.12 * reject); }
        // ...and when what the law promised them does not arrive: in proportion to the share of it that is
        // missing and to how much of their living it is, and what is only deferred (owed as arrears) half as much.
        // Paid in full again (arrears and all), what it cost is in part forgiven; otherwise it fades only slowly.
        let got = p.income.transfer;
        let f = &mut p.fiscal;
        if f.owed_today > 0.0 {
            let unpaid = ((f.short_today - 0.5 * f.deferred_today).max(0.0) / f.owed_today).min(1.0);
            if unpaid > 0.02 {
                let lost = BROKEN * unpaid * (f.owed_today / daily).min(1.0).sqrt();
                trust -= lost;
                f.let_down += lost;
            } else if f.short_today <= 0.0 && f.let_down > 0.0 {
                let back = MADE_GOOD * f.let_down;
                trust += back;
                f.let_down -= back;
            }
        }
        f.let_down *= LET_DOWN_FADES;
        if public_pay_owed { trust -= 0.03; }
        // (It rises when something they did helped change the law for what they think the better: `efficacy`.)
        p.trust = trust.clamp(0.0, 1.0);
        let m = &mut p.mind;
        // A month's average of the nights they have lived, over as many as there have been: until a month has
        // passed, the plain mean of those (the first night is one sample of how they fare, not the standard).
        m.nights = m.nights.saturating_add(1);
        m.base += (1.0 / m.nights as f32).max(BASELINE) * (total - m.base);
        m.transfer_base += 0.2 * (got - m.transfer_base);
        m.sums = [0.0; N_WANT];
        m.ticks = 0;
        p.felt = Felt::default();
    }
    take_town(w);
}

/// The day's average want levels, if any of the day has been reckoned.
fn day_levels(p: &Person) -> Option<[f32; N_WANT]> {
    if p.mind.ticks < SLOTS_PER_HOUR { return None; }
    let mut l = [0.0; N_WANT];
    for k in 0..N_WANT { l[k] = p.mind.sums[k] / p.mind.ticks as f32; }
    Some(l)
}

/// What a day's ordinary living costs one adult at present prices: for each want, the cheapest known practice (by
/// coins per point: its goods at `stats.price`, a service at its price, a durable it needs worn over its life)
/// times the points the want falls by in a day; plus a day's median rent shared between two. Bounded by the codex.
pub fn cost_of_living(w: &World) -> f32 {
    let c = &w.codex;
    let price = |g: GoodId| w.stats.price.get(g.ix()).copied().filter(|x| *x > 0.0).unwrap_or(c.good(g).base_price);
    let mut total = 0.0;
    for want in ALL_WANTS {
        let mut best = f32::MAX;
        for p in c.practices.iter().filter(|p| c.practice_known(p.id) && !p.rest_day_only && p.min_age <= ADULT_AGE && p.max_age >= ELDER_AGE) {
            let y: f32 = p.yields.iter().filter(|(x, _)| *x == want).map(|(_, y)| *y).sum();
            if y <= 1.0 { continue; }
            if matches!(p.venue, Venue::Outdoors) && p.effects.iter().any(|e| matches!(e, Effect::Heal { points } if *points < 0.0)) { continue; }
            let goods: f32 = p.inputs.iter().map(|(g, q)| price(*g) * q).sum();
            let kit: f32 = p.kit.iter().map(|g| { let d = c.good(*g); price(*g) / d.life_days.max(30.0) / if d.class == GoodClass::Durable { 2.0 } else { 1.0 } }).sum();
            // What it costs per point, sharing the cost among the wants it answers by their share of its yield.
            let all: f32 = p.yields.iter().map(|(_, y)| y.max(0.0)).sum::<f32>().max(1e-3);
            let per_point = (goods + kit) * (y / all) / y;
            if per_point < best { best = per_point; }
        }
        if best < f32::MAX { total += best * c.want_fall[want as usize]; }
    }
    (total + 0.5 * w.stats.median_rent).max(0.05 * c.base_wage.max(0.1))
}
