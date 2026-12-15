//! Children, courtship and marriage, divorce, coming of age, the young leaving home.
//!
//! Every choice here is the chooser's net present utility (`npu`): what it does to the parts of their wellbeing,
//! weighed by their own preferences, held as long as they look ahead; put to the law (`law::attempt`) with its
//! worth in coins (`super::in_coins`), and done only if the law allows or they are willing to defy it. Children
//! are not chosen here: they come of lying together (`lay_together`), the body's facts deciding.
use super::kin::*;
use super::in_coins;
use crate::statute::{Act, Action, Clause, EventKind, Pick, Purse, Trigger};
use crate::types::*;
use crate::{housing, law, scope};

/// A woman can bear children from this age until `MOTHER_MAX_AGE`, most readily before `PRIME_END`.
pub const MOTHER_MIN_AGE: f32 = 17.0;
pub const MOTHER_MAX_AGE: f32 = 44.0;
const PRIME_END: f32 = 32.0;
/// Chance that a menstrual cycle in which a couple lie together ends in a conception (fecundability): about a fifth
/// for couples doing nothing to prevent it (Bongaarts & Potter 1983, ch. 2; Wood 1994, ch. 7). The length of a
/// cycle, and of a year, in real days: a day of the world stands for `YEAR_DAYS / DAYS_PER_YEAR` of them.
const FECUNDABILITY: f32 = 0.2;
const CYCLE_DAYS: f32 = 29.5;
pub(super) const YEAR_DAYS: f32 = 365.25;

/// Free to act on their own account: here and not jailed.
fn can_act(p: &Person) -> bool { p.present && p.jailed_until.is_none() }

pub(super) fn living_children(w: &World, p: PersonId) -> (usize, f32) {
    let day = w.day();
    let mut n = 0;
    let mut youngest = f32::MAX;
    for c in &w.persons[p.ix()].children {
        let Some(x) = w.persons.get(c.ix()) else { continue };
        if !x.alive { continue; }
        n += 1;
        youngest = youngest.min(x.age_on(day));
    }
    (n, youngest)
}

// ------------------------------------------------------------------ births

/// What the law would pay (+) or take (-) at a birth to these parents, in coins to their household: the event
/// rules in force that answer a birth by paying the child (the household's purse) or taking from it, as they would
/// fall - their condition read with each parent standing for the child (a child holds from birth what statuses its
/// parents hold, where a status says so). Bounded by the clauses in force.
pub(super) fn birth_rules(w: &World, mother: PersonId, father: Option<PersonId>) -> f32 {
    let mut net = 0.0;
    for (s, _, c) in w.active_clauses() {
        let Clause::Event(e) = c else { continue };
        if !matches!(e.trigger, Trigger::Event { event: EventKind::Birth }) { continue; }
        if !law::subject_to(w, mother, s.jur) { continue; }
        let holds = |p: PersonId| scope::town_bool(w, &e.condition, Some(p), true);
        if !(holds(mother) || father.is_some_and(holds)) { continue; }
        for eff in &e.effects {
            let crate::statute::Effect::Pay { from, to, amount } = eff else { continue };
            let child = |x: &Purse| matches!(x, Purse::Subject) || matches!(x, Purse::People(sel) if sel.pick == Pick::Subject);
            let x = scope::person_num(w, amount, mother, 0.0);
            if !x.is_finite() || x <= 0.0 { continue; }
            if child(to) && !child(from) { net += x; }
            if child(from) && !child(to) { net -= x; }
        }
    }
    net
}

/// How readily a woman of this age conceives, 0..1.
fn fertility(age: f32) -> f32 {
    if !(MOTHER_MIN_AGE..MOTHER_MAX_AGE).contains(&age) { return 0.0; }
    if age <= PRIME_END { 1.0 } else { (1.0 - 0.85 * (age - PRIME_END) / (MOTHER_MAX_AGE - PRIME_END)).max(0.0) }
}

/// The chance a couple's lying together today ends in a child: her fecundability over the cycles a day stands for,
/// by her age and health; nothing while she is not ovulating (carrying, nursing by the breast alone, or short of
/// food), or either cannot. REAL.
pub(super) fn conception_chance(w: &World, a: PersonId, b: PersonId) -> f32 {
    let (Some(pa), Some(pb)) = (w.get_person(a), w.get_person(b)) else { return 0.0 };
    let (m, f) = if pa.sex == Sex::Female { (pa, pb) } else { (pb, pa) };
    if m.sex != Sex::Female || f.sex != Sex::Male || m.sterile || f.sterile || !can_act(m) || !can_act(f) { return 0.0; }
    let fert = fertility(m.age_on(w.day())) * m.fertility(w.slot);
    // Carrying, nursing and short of food she does not ovulate (`body::ovulating`).
    if fert <= 0.0 || !super::body::ovulating(w, m.id) { return 0.0; }
    let cycles = YEAR_DAYS / DAYS_PER_YEAR as f32 / CYCLE_DAYS;
    fert * (1.0 - (1.0 - FECUNDABILITY).powf(cycles))
}

/// See `demography::lay_together`.
pub(super) fn lay_together(w: &mut World, a: PersonId, b: PersonId) {
    let (m, f) = if w.persons[a.ix()].sex == Sex::Female { (a, b) } else { (b, a) };
    // A day's chance once a day, however often they lie together in it.
    if w.persons[m.ix()].felt.lain > 0.0 { return; }
    w.persons[m.ix()].felt.lain = 1.0;
    let p = conception_chance(w, m, f);
    if p <= 0.0 || !w.rng.chance(p) { return; }
    let place = w.home_of(m).unwrap_or(w.persons[m.ix()].loc);
    let mut act = Act::new(Action::HaveChild, place, in_coins(w, m, child_worth(w, m, f)));
    act.other = Some(f);
    if law::binding_ban(w, m, &act).is_some() {
        if let Some(l) = law::licence_for(w, m, &act) { if l.fee < act.value { law::buy_licence(w, m, &l); } }
    }
    if !law::attempt(w, m, &act).proceeds() { return; }
    super::birth(w, m, Some(f));
}

/// See `demography::child_worth`.
pub(super) fn child_worth(w: &World, a: PersonId, b: PersonId) -> f32 {
    let (m, f) = if w.persons[a.ix()].sex == Sex::Female { (a, b) } else { (b, a) };
    let mut sum = 0.0;
    let mut n = 0.0;
    for p in [m, f] { if w.persons[p.ix()].present { sum += child_worth_to(w, p, m, f); n += 1.0; } }
    if n > 0.0 { sum / n } else { 0.0 }
}

/// What a child of `m` and `f` would be worth to `p` (one of them), in their utility: the wish for children met
/// (their meaning, each child adding less), a person more to care for, as close as they start out (`Pref::Bond`)
/// and faring as the young of their house fare, held for as long as they look ahead; against what a child goes
/// through of the household's goods over a childhood, at what those goods are worth to `p`, and what the law pays
/// or takes at a birth, at what a coin is worth to them.
pub(super) fn child_worth_to(w: &World, p: PersonId, m: PersonId, f: PersonId) -> f32 {
    let per = &w.persons[p.ix()];
    let wt = crate::npu::weights(&per.prefs);
    let d = crate::npu::delta(w, p);
    let ever = 1.0 / (1.0 - d).max(1e-6);
    let h = per.household;
    let day = w.day();
    let n = living_children(w, p).0 as f32;
    let meaning = crate::life::children_term(per, n + 1.0) - crate::life::children_term(per, n);
    let young: Vec<f32> = w.households[h.ix()].members.iter().map(|q| &w.persons[q.ix()]).filter(|q| q.present && q.age_on(day) < ADULT_AGE).map(|q| q.wellbeing.own).collect();
    let fares = if young.is_empty() { per.wellbeing.own } else { young.iter().sum::<f32>() / young.len() as f32 };
    let empathy = crate::life::empathy_with(w, per, per.prefs[Pref::Bond], fares) - crate::life::empathy(w, per);
    let gain = (wt[Pref::Meaning as usize] * meaning + wt[Pref::Empathy as usize] * empathy) * ever;
    let heads = w.households[h.ix()].members.iter().filter(|q| w.persons[q.ix()].present).count().max(1) as f32;
    let keep_day: f32 = (0..w.codex.goods.len()).map(|g| { let g = GoodId(g as u16); crate::npu::rate(w, h, g) / heads * crate::npu::mv(w, p, crate::npu::Kind::Good(g), 0.0) }).sum();
    let childhood = ADULT_AGE * DAYS_PER_YEAR as f32;
    let keep = keep_day * (1.0 - d.powf(childhood)) * ever;
    let law = birth_rules(w, m, Some(f)) * crate::npu::mv(w, p, crate::npu::Kind::Coin, 0.0);
    let v = gain - keep + law;
    if v.is_finite() { v } else { 0.0 }
}

// ---------------------------------------------------------------- marriage

/// What a change in who shares a household's holdings is worth to `p`: their house as it stands would hold
/// `per_head` of each good (and coin) for each of its present members, instead of what it holds now (`after`
/// gives, per good, what the house of `p` would hold a head; the last entry is coin). Valued as the change their
/// house would need to leave each of them as well off, at what those holdings are worth to `p`.
fn holdings_worth(w: &World, p: PersonId, after: &[f32]) -> f32 {
    let h = w.persons[p.ix()].household;
    let hh = &w.households[h.ix()];
    let n = hh.members.iter().filter(|q| w.persons[q.ix()].present).count().max(1) as f32;
    let goods = w.codex.goods.len();
    let mut v = 0.0;
    for g in 0..goods.min(after.len()) {
        let d = n * after[g] - hh.has(GoodId(g as u16));
        if d.abs() > 1e-6 { v += crate::npu::worth(w, p, crate::npu::Holding::Good(GoodId(g as u16)), d); }
    }
    if let Some(c) = after.get(goods) { let d = n * c - hh.money.max(0.0); if d.abs() > 1e-6 { v += crate::npu::worth(w, p, crate::npu::Holding::Coin, d); } }
    if v.is_finite() { v } else { 0.0 }
}

/// What each present member of the households `hs` would hold a head, of each good and of coin (the last entry),
/// were all of it pooled among `heads`.
fn pooled(w: &World, hs: &[(HouseholdId, f32)], heads: f32) -> Vec<f32> {
    let goods = w.codex.goods.len();
    let mut out = vec![0.0; goods + 1];
    for (h, share) in hs {
        let hh = &w.households[h.ix()];
        for g in 0..goods { out[g] += share * hh.has(GoodId(g as u16)).max(0.0); }
        out[goods] += share * hh.money.max(0.0);
    }
    for x in out.iter_mut() { *x /= heads.max(1.0); }
    out
}

fn present_heads(w: &World, h: HouseholdId) -> f32 { w.households[h.ix()].members.iter().filter(|q| w.persons[q.ix()].present).count() as f32 }

/// The intimacy those with a partner keep, and those without, as the town's grown people stand this morning (mean
/// levels): what a partner is found to make of it, measured rather than assumed.
fn intimacy_kept(w: &World) -> (f32, f32) {
    let (day, i) = (w.day(), Want::Intimacy as usize);
    let (mut a, mut na, mut b, mut nb) = (0.0, 0.0, 0.0, 0.0);
    for p in w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE) {
        if p.spouse.is_some() { a += p.wants[i]; na += 1.0; } else { b += p.wants[i]; nb += 1.0; }
    }
    (if na > 0.0 { a / na } else { 0.0 }, if nb > 0.0 { b / nb } else { 0.0 })
}

/// What a partner's intimacy is worth to `p` held as long as they look ahead: their wellbeing's slope in the want
/// over the levels the paired and the unpaired keep, weighed by their preferences.
fn partner_worth(w: &World, p: PersonId, kept: (f32, f32)) -> f32 {
    let (with, without) = kept;
    if with <= without { return 0.0; }
    let per = &w.persons[p.ix()];
    let wt = crate::npu::weights(&per.prefs);
    let slope = crate::life::part_slope_at(w, p, Want::Intimacy, 0.5 * (with + without));
    let day: f32 = (0..N_PARTS).map(|k| wt[k] * slope[k]).sum::<f32>() * (with - without);
    let v = day / (1.0 - crate::npu::delta(w, p)).max(1e-6);
    if v.is_finite() { v } else { 0.0 }
}

/// See `demography::marriage_gain`.
pub(super) fn marriage_gain(w: &World, a: PersonId, b: PersonId) -> f32 { marriage_gain_with(w, a, b, intimacy_kept(w)) }

fn marriage_gain_with(w: &World, a: PersonId, b: PersonId, kept: (f32, f32)) -> f32 {
    if a.ix() >= w.persons.len() || b.ix() >= w.persons.len() || close_kin_or_self(w, a, b) { return -1.0; }
    let (pa, pb) = (&w.persons[a.ix()], &w.persons[b.ix()]);
    let partner = partner_worth(w, a, kept);
    // Pooled under one roof: what the two houses hold, shared among all of them (nothing changes for a married pair).
    let pool = if pa.household == pb.household { 0.0 } else {
        let (ha, hb) = (pa.household, pb.household);
        let heads = present_heads(w, ha) + present_heads(w, hb);
        holdings_worth(w, a, &pooled(w, &[(ha, 1.0), (hb, 1.0)], heads))
    };
    partner + pool
}

fn close_kin_or_self(w: &World, a: PersonId, b: PersonId) -> bool { super::close_kin(w, a, b) }

fn free_to_marry(p: &Person, day: i32) -> bool { can_act(p) && p.spouse.is_none() && p.age_on(day) >= ADULT_AGE }

/// Each morning: unmarried adults who are friends (or acquaintances), not close kin, and would each be better
/// off married may marry, law permitting. Each looks only at their own friends. Walks the people once.
pub(super) fn courtship(w: &mut World) {
    let day = w.day();
    let mut pairs: Vec<(PersonId, PersonId)> = Vec::new();
    let mut spoken = vec![false; w.persons.len()];
    for a in &w.persons {
        if spoken[a.id.ix()] || !free_to_marry(a, day) { continue; }
        // The dearest friend who feels the same.
        let mut best: Option<(f32, PersonId)> = None;
        for f in &a.friends {
            if f.affinity <= 0.0 || spoken.get(f.id.ix()).copied().unwrap_or(true) { continue; }
            let Some(b) = w.persons.get(f.id.ix()) else { continue };
            if b.sex == a.sex || !free_to_marry(b, day) { continue; }
            let mutual = f.affinity.min(b.affinity(a.id));
            if mutual <= 0.0 || super::close_kin(w, a.id, b.id) { continue; }
            if best.is_none_or(|x| mutual > x.0) { best = Some((mutual, b.id)); }
        }
        if let Some((_, b)) = best {
            pairs.push((a.id, b));
            spoken[a.id.ix()] = true;
            spoken[b.ix()] = true;
        }
    }
    let kept = intimacy_kept(w);
    for (a, b) in pairs {
        let (gain_a, gain_b) = (marriage_gain_with(w, a, b, kept), marriage_gain_with(w, b, a, kept));
        if gain_a <= 0.0 || gain_b <= 0.0 { continue; }
        let mut act = Act::new(Action::Marry, w.persons[a.ix()].loc, in_coins(w, a, gain_a));
        act.other = Some(b);
        if !law::attempt(w, a, &act).proceeds() { continue; }
        let mut act = Act::new(Action::Marry, w.persons[b.ix()].loc, in_coins(w, b, gain_b));
        act.other = Some(a);
        if !law::attempt(w, b, &act).proceeds() { continue; }
        marry(w, a, b);
    }
}

/// Is `p` banished from where household `h` lives?
fn barred(w: &World, p: PersonId, h: HouseholdId) -> bool {
    let Some(j) = w.persons[p.ix()].legal.banished else { return false };
    w.home_place_of(h).is_some_and(|pl| w.polity.within(w.jur_of_place(pl), j))
}

/// Does this adult have a household of their own (they do not live under a parent's roof)?
fn own_household(w: &World, p: PersonId) -> bool { !with_parent(w, p) }

/// `mover` goes to live in household `into`. If they leave other adults behind they take their share of the purse
/// and those of their own children not grown whose other parent stays; if they were the only adult, their whole
/// household comes with them.
fn join_household(w: &mut World, mover: PersonId, into: HouseholdId) {
    let day = w.day();
    let from = w.persons[mover.ix()].household;
    if from == into { return; }
    let adults = w.adults_of(from);
    if adults.iter().all(|a| *a == mover) { merge_households(w, from, into); return; }
    let share = w.households[from.ix()].money.max(0.0) / adults.len().max(1) as f32;
    w.transfer(Owner::Household(from), Owner::Household(into), share);
    move_goods(w, from, into, 1.0 / adults.len().max(1) as f32);
    let kids = own_young(w, mover, from, day);
    move_person(w, mover, into);
    for k in kids { move_person(w, k, into); }
}

/// The children of `p` not grown who live in `h` and whose other parent does not.
fn own_young(w: &World, p: PersonId, h: HouseholdId, day: i32) -> Vec<PersonId> {
    w.persons[p.ix()].children.iter().copied().filter(|c| {
        let c = &w.persons[c.ix()];
        let other_stays = [c.mother, c.father].into_iter().flatten().any(|q| q != p && w.persons[q.ix()].present && w.persons[q.ix()].household == h);
        c.present && c.household == h && c.age_on(day) < ADULT_AGE && !other_stays
    }).collect()
}

/// Two people marry. If each has a household of their own, the worse-housed moves in with the other and their
/// purses become one; if neither has (both live with their parents), they set up a household together, each
/// bringing a share of their family's purse, and look for a home (`housing::seek`).
pub(super) fn marry(w: &mut World, a: PersonId, b: PersonId) {
    let day = w.day();
    w.persons[a.ix()].spouse = Some(b);
    w.persons[b.ix()].spouse = Some(a);
    let (ha, hb) = (w.persons[a.ix()].household, w.persons[b.ix()].household);
    if ha != hb {
        if !own_household(w, a) && !own_household(w, b) {
            let surname = w.persons[a.ix()].surname.clone();
            let share_a = 0.5 / w.adults_of(ha).len().max(1) as f32;
            let kids_a = own_young(w, a, ha, day);
            let mut people = vec![a];
            people.extend(kids_a);
            let new = split_off(w, &people, &surname, share_a);
            join_household(w, b, new);
            housing::seek(w, new);
        } else {
            let a_hosts = own_household(w, a) && (!own_household(w, b) || housing_rank(w, ha) >= housing_rank(w, hb));
            // A banishment holds: one barred from where the other lives is not the one who moves.
            let a_hosts = if a_hosts { !barred(w, b, ha) || barred(w, a, hb) } else { barred(w, a, hb) };
            let (stays, mover) = if a_hosts { (a, b) } else { (b, a) };
            let into = w.persons[stays.ix()].household;
            // (Each barred from the other's place, they live apart.)
            if !barred(w, mover, into) { join_household(w, mover, into); }
        }
    }
    w.demo.marriages += 1;
    w.demo.marriages_today += 1;
    if !w.is_fork() {
        let (name_a, name_b) = (w.persons[a.ix()].full_name(), w.persons[b.ix()].full_name());
        w.note(a, "family", format!("{name_b} and I were married today."));
        w.note(b, "family", format!("{name_a} and I were married today."));
        w.chronicle_about("people", format!("{name_a} and {name_b} were married."), vec![a, b], None);
    }
    law::emit(w, EventKind::Marriage, a);
    law::emit(w, EventKind::Marriage, b);
}

/// Each morning a few married people weigh their marriage afresh (what it is worth to them now, as `marriage_gain`
/// reckons it); one who would be better out of it, by more than the bar, leaves - if the law allows (put to it as
/// `Divorce`, the spouse as `subject`). They take their share of the purse, and a mother takes the children not grown; the
/// one who goes looks for a roof. Walks the people once.
pub(super) fn divorces(w: &mut World) {
    let mut out: Vec<(PersonId, PersonId, f32)> = Vec::new();
    for p in &w.persons {
        let Some(s) = p.spouse else { continue };
        if !can_act(p) || s < p.id { continue; }
        out.push((p.id, s, 0.0));
    }
    let kept = intimacy_kept(w);
    for (a, b, _) in out {
        if !reconsiders(w, a) { continue; }
        let (ga, gb) = (marriage_gain_with(w, a, b, kept), marriage_gain_with(w, b, a, kept));
        let (leaver, other, g) = if ga <= gb { (a, b, ga) } else { (b, a, gb) };
        if g >= 0.0 { continue; }
        let mut act = Act::new(Action::Divorce, w.persons[leaver.ix()].loc, in_coins(w, leaver, -g));
        act.other = Some(other);
        if !law::attempt(w, leaver, &act).proceeds() { continue; }
        divorce(w, leaver, other);
    }
}

fn divorce(w: &mut World, leaver: PersonId, other: PersonId) {
    let day = w.day();
    w.persons[leaver.ix()].spouse = None;
    w.persons[other.ix()].spouse = None;
    w.demo.divorces += 1;
    w.demo.divorces_today += 1;
    let h = w.persons[leaver.ix()].household;
    if w.persons[other.ix()].household == h {
        // The children stay with their mother.
        let mother = if w.persons[leaver.ix()].sex == Sex::Female { leaver } else { other };
        let mut people = vec![leaver];
        if mother == leaver { people.extend(w.persons[leaver.ix()].children.iter().copied().filter(|c| { let c = &w.persons[c.ix()]; c.present && c.household == h && c.age_on(day) < ADULT_AGE })); }
        let share = 1.0 / w.adults_of(h).len().max(1) as f32;
        let surname = w.persons[leaver.ix()].surname.clone();
        let new = split_off(w, &people, &surname, share);
        housing::seek(w, new);
    }
    if !w.is_fork() {
        let (na, nb) = (w.persons[leaver.ix()].full_name(), w.persons[other.ix()].full_name());
        w.note(leaver, "family", format!("I have left {nb}."));
        w.note(other, "family", format!("{na} has left me."));
        w.chronicle_about("people", format!("{na} and {nb} have parted."), vec![leaver, other], None);
    }
}

// ------------------------------------------------------------ growing up

/// Sixteenth birthdays. Walks the people once.
pub(super) fn coming_of_age(w: &mut World) {
    let day = w.day();
    let sixteen = (ADULT_AGE * DAYS_PER_YEAR as f32) as i32;
    let grown: Vec<PersonId> = w.persons.iter().filter(|p| p.present && day - p.birth_day == sixteen).map(|p| p.id).collect();
    for p in grown {
        w.note(p, "family", "I came of age today.");
        law::emit(w, EventKind::ComingOfAge, p);
    }
}

/// The cheapest of a few dwellings on offer (drawn at random from the list, never all of it), and its asking rent.
fn a_home_on_offer(w: &mut World) -> Option<f32> {
    let mut best: Option<f32> = None;
    for _ in 0..4 {
        if w.housing.to_let.is_empty() { break; }
        let u = w.housing.to_let[w.rng.index(w.housing.to_let.len())];
        let Some(unit) = w.units.get(u.ix()) else { continue };
        if unit.tenure != Tenure::Vacant || unit.kind != UnitKind::Dwelling || !w.buildings[unit.building.ix()].standing { continue; }
        if best.is_none_or(|b| unit.ask < b) { best = Some(unit.ask); }
    }
    best
}

/// Whether `p` looks again today at a standing choice of their life (whom they live with): every
/// `Foresight::cadence_days`, on a day of their own.
fn reconsiders(w: &World, p: PersonId) -> bool {
    let c = w.settings.foresight.cadence_days.max(1) as i64;
    (w.day() as i64 + p.0 as i64).rem_euclid(c) == 0
}

/// Grown children under a parent's roof set up on their own (with a spouse and their children, if they have them)
/// when it is worth it to them: what the house's holdings would come to a head, taking their share with them,
/// against what they come to now, and the rent of a home on offer at what a coin is worth to them, held as long as
/// they look ahead. They take an equal share of purse and larder for each going, and look for a home through
/// `housing::seek`; if they find no roof of their own, they stay. Walks the people once.
pub(super) fn leaving_home(w: &mut World) {
    let day = w.day();
    let mut candidates: Vec<Vec<PersonId>> = Vec::new();
    let mut counted = vec![false; w.persons.len()];
    for p in &w.persons {
        if counted[p.id.ix()] || !can_act(p) || p.age_on(day) < ADULT_AGE || !with_parent(w, p.id) || !reconsiders(w, p.id) { continue; }
        // Those who would go together: a spouse under the same roof, and their young children.
        let mut unit = vec![p.id];
        if let Some(s) = p.spouse { if w.persons[s.ix()].present && w.persons[s.ix()].household == p.household { unit.push(s); } }
        let grown = unit.len();
        for i in 0..grown { unit.extend(own_young(w, unit[i], p.household, day)); }
        unit.sort();
        unit.dedup();
        for q in &unit { counted[q.ix()] = true; }
        candidates.push(unit);
    }
    for unit in candidates {
        let first = unit[0];
        let old = w.persons[first.ix()].household;
        let (n, k) = (present_heads(w, old).max(1.0), unit.len() as f32);
        if k >= n { continue; }
        let rent = a_home_on_offer(w).unwrap_or(0.0);
        let share = k / n;
        let mine = holdings_worth(w, first, &pooled(w, &[(old, share)], k));
        let d = crate::npu::delta(w, first);
        let worth = mine - rent * crate::npu::mv(w, first, crate::npu::Kind::Coin, 0.0) / (1.0 - d).max(1e-6);
        if worth <= 0.0 { continue; }
        let surname = w.persons[first.ix()].surname.clone();
        let new = split_off(w, &unit, &surname, share);
        housing::seek(w, new);
        if !matches!(w.households[new.ix()].housing, Housing::Unit { .. }) {
            // Nothing to be had after all: they stay where they were.
            merge_households(w, new, old);
            continue;
        }
        if !w.is_fork() {
            let place = w.home_place_of(new).map(|p| w.places[p.ix()].name.clone()).unwrap_or_default();
            w.note(first, "home", format!("Moved out of my parents' house, into {place}."));
            let name = w.persons[first.ix()].name.clone();
            for parent in w.adults_of(old) { w.note(parent, "family", format!("{name} has moved out to a home of their own.")); }
        }
    }
}
