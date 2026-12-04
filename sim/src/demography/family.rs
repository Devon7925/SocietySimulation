//! Children, courtship and marriage, divorce, coming of age, the young leaving home.
//!
//! Every choice here is the chooser's own arithmetic over the parts of their wellbeing (`super::worth_of`), put
//! to the law (`law::attempt`) with its worth in coins (`super::in_coins`), and done only if the law allows or
//! they are willing to defy it.
use super::kin::*;
use super::{in_coins, worth_of};
use crate::statute::{Act, Action, Clause, EventKind, Pick, Purse, Trigger};
use crate::types::*;
use crate::{housing, law, life, scope};

/// A woman can bear children from this age until `MOTHER_MAX_AGE`, most readily before `PRIME_END`.
pub const MOTHER_MIN_AGE: f32 = 17.0;
pub const MOTHER_MAX_AGE: f32 = 44.0;
const PRIME_END: f32 = 32.0;
/// Chance a day that a woman who keenly wants a child (and is free to) conceives one. Calibrated so that a
/// marriage of middling tastes, in a decent town, has two or three over its fertile years.
const CONCEPTION: f32 = 0.02;
/// How much a child must be worth (in wellbeing) for its parents to want one keenly; less, and they leave it more to chance.
const KEEN: f32 = 0.03;
/// A mother with no husband at home has a child this much less readily.
const LONE: f32 = 0.15;
/// What a first child adds to the family part of wellbeing, and how fast that falls with each child they have.
const FAMILY_JOY: f32 = 1.0;
const CHILD_FADE: f32 = 0.6;
/// What minding a small child takes from the leisure part.
const MINDING: f32 = 0.08;
/// A child's keep as a share of an adult's day's living, over a childhood.
const KEEP_SHARE: f32 = 0.5;
/// How hard going short to keep a child bears on the comfort part, when nothing they hold can make it up.
const HARDSHIP: f32 = 0.8;
/// Share of a child's keep that, even when their spare income covers it, they count as coin they would otherwise
/// have put by.
const PUT_BY: f32 = 0.1;
const CHILDHOOD_DAYS: f32 = ADULT_AGE * DAYS_PER_YEAR as f32;

/// Friends court once each holds the other at least this dear ("friends or acquaintances").
pub const COURT_AFFINITY: f32 = 0.4;
/// Chance a day that a pair who would each gain by marrying get round to it.
const PROPOSAL_CHANCE: f32 = 0.05;
/// What the company of a spouse adds to the family part, for one held entirely dear; and the freedom given up.
const COMPANY: f32 = 0.6;
const FREEDOM: f32 = 0.15;
/// The least fondness a marriage holds whatever the friendship records: what a spouse is to someone until `life`
/// says otherwise (it tends friendships, a marriage's among them).
const MARRIED_BOND: f32 = 0.5;
/// Chance a day that a married person weighs their marriage afresh, and how far below nothing it must have
/// fallen for them to end it.
const RECONSIDER: f32 = 0.02;
const DIVORCE_BAR: f32 = 0.01;
/// Chance a day that a grown child who would be better off in a home of their own sets about finding one.
const LEAVE_URGE: f32 = 0.05;

/// Free to act on their own account: here, not jailed, not on their way out of town.
fn can_act(w: &World, p: &Person) -> bool { p.present && p.jailed_until.is_none() && !w.demo.is_leaving(p.household) }

fn living_children(w: &World, p: PersonId) -> (usize, f32) {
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

/// Her husband, if he lives with her and could father a child.
fn husband_at_home(w: &World, m: PersonId) -> Option<PersonId> {
    let me = &w.persons[m.ix()];
    let s = me.spouse?;
    let f = w.persons.get(s.ix())?;
    (f.present && f.household == me.household && f.sex == Sex::Male && !f.sterile).then_some(s)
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

/// See `demography::child_worth`.
pub(super) fn child_worth(w: &World, mother: PersonId) -> f32 {
    let Some(m) = w.get_person(mother) else { return 0.0 };
    if !m.present { return 0.0; }
    let day = w.day();
    let father = husband_at_home(w, mother);
    let n = living_children(w, mother).0.max(father.map(|f| living_children(w, f).0).unwrap_or(0)) as f32;
    let h = m.household;
    let hh = &w.households[h.ix()];
    let (mut adults, mut young, mut income) = (0.0f32, 0.0f32, 0.0f32);
    for id in &hh.members {
        let q = &w.persons[id.ix()];
        if !q.present { continue; }
        if q.age_on(day) >= ADULT_AGE { adults += 1.0 } else { young += 1.0 }
        income += q.income.avg.max(0.0);
    }
    let adults = adults.max(1.0);
    let cost = w.stats.cost_of_living.max(0.1);
    let rent = match hh.housing { Housing::Unit { unit } => match w.units.get(unit.ix()).map(|u| u.tenure) { Some(Tenure::Lease { rent, .. }) => rent, _ => 0.0 }, _ => 0.0 };
    let spare = income - cost * (adults + 0.5 * young) - rent;
    let keep = KEEP_SHARE * cost;
    // How much of a childhood's keep they weigh, as patient people weigh more of it; what their spare income does
    // not cover comes out of what they hold, and even what it covers is coin they would otherwise have put by.
    let patience = 0.5 * (m.prefs[Pref::Patience] + father.map(|f| w.persons[f.ix()].prefs[Pref::Patience]).unwrap_or(m.prefs[Pref::Patience]));
    let days = CHILDHOOD_DAYS * (0.3 + 0.7 * patience);
    let deficit = (keep - spare.max(0.0)).max(0.0);
    let drawn = (deficit + PUT_BY * keep.min(spare.max(0.0))) * days;
    let law_coin = birth_rules(w, mother, father);
    let held = hh.wealth.max(hh.money).max(0.0);
    let wealth = life::wealth_part((held - drawn + law_coin).max(0.0) / adults, cost) - life::wealth_part(held / adults, cost);
    // What they hold cannot cover comes off everyone's table: hardship for the share of the childhood it cannot
    // be met, as deep as the shortfall is against their whole keep.
    let uncovered = if drawn > 0.0 { ((drawn - (held + law_coin).max(0.0)) / drawn).clamp(0.0, 1.0) } else { 0.0 };
    let hardship = HARDSHIP * uncovered * (deficit / (cost * (adults + 0.5 * young))).min(1.0);
    // Room: a crowded home is worse for one more; a borrowed roof or none worse still.
    let room = match hh.housing {
        Housing::Rough => -0.4,
        Housing::Guest { .. } | Housing::Nightly { .. } => -0.2,
        Housing::Unit { unit } => {
            let people = housing::crowding(w, unit) * 4.0;
            let q = |k: f32| 1.0 / (k / 4.0).max(1.0).sqrt();
            0.5 * (q(people + 1.0) - q(people))
        }
    };
    let family = FAMILY_JOY / (1.0 + CHILD_FADE * n);
    let delta = [(Pref::Family, family), (Pref::Wealth, wealth), (Pref::Leisure, -MINDING), (Pref::Comfort, room - hardship)];
    let mine = worth_of(w, mother, &delta);
    match father { Some(f) => 0.5 * (mine + worth_of(w, f, &delta)), None => mine }
}

/// How readily a woman of this age conceives, 0..1.
fn fertility(age: f32) -> f32 {
    if !(MOTHER_MIN_AGE..MOTHER_MAX_AGE).contains(&age) { return 0.0; }
    if age <= PRIME_END { 1.0 } else { (1.0 - 0.85 * (age - PRIME_END) / (MOTHER_MAX_AGE - PRIME_END)).max(0.0) }
}

/// Each morning, each woman for whom another child is worth it (with her husband, or alone) has a chance of one -
/// if the law allows, or they are willing to defy it, or a licence can be had and is worth its fee. Walks the
/// people once; the reckoning is for women of an age to bear.
pub(super) fn births(w: &mut World) {
    let day = w.day();
    let mut mothers: Vec<(PersonId, Option<PersonId>, f32)> = Vec::new();
    for m in &w.persons {
        if m.sex != Sex::Female || m.sterile || !can_act(w, m) { continue; }
        let f = fertility(m.age_on(day)) * m.fertility(w.slot);
        if f <= 0.0 { continue; }
        // Still nursing the last.
        if living_children(w, m.id).1 < 1.0 { continue; }
        mothers.push((m.id, husband_at_home(w, m.id), f));
    }
    for (m, f, fert) in mothers {
        let worth = child_worth(w, m);
        if worth <= 0.0 { continue; }
        let p = CONCEPTION * fert * (worth / KEEN).min(1.0) * if f.is_some() { 1.0 } else { LONE };
        if !w.rng.chance(p) { continue; }
        let place = w.home_of(m).unwrap_or(w.persons[m.ix()].loc);
        let mut act = Act::new(Action::HaveChild, place, in_coins(w, m, worth));
        act.other = f;
        if law::binding_ban(w, m, &act).is_some() {
            if let Some(l) = law::licence_for(w, m, &act) { if l.fee < act.value { law::buy_licence(w, m, &l); } }
        }
        if !law::attempt(w, m, &act).proceeds() { continue; }
        super::birth(w, m, f);
    }
}

// ---------------------------------------------------------------- marriage

/// Wealth per adult a household holds (as `stats` last reckoned it, or its purse if more).
fn per_adult(w: &World, h: HouseholdId) -> f32 {
    let hh = &w.households[h.ix()];
    hh.wealth.max(hh.money).max(0.0) / w.adults_of(h).len().max(1) as f32
}

/// See `demography::marriage_gain`.
pub(super) fn marriage_gain(w: &World, a: PersonId, b: PersonId) -> f32 {
    if a.ix() >= w.persons.len() || b.ix() >= w.persons.len() || close_kin_or_self(w, a, b) { return -1.0; }
    let day = w.day();
    let (pa, pb) = (&w.persons[a.ix()], &w.persons[b.ix()]);
    let cost = w.stats.cost_of_living.max(0.1);
    let gap = ((pa.age_on(day) - pb.age_on(day)).abs() - 8.0).max(0.0);
    // Husband and wife are fond of each other at least as `MARRIED_BOND`, whatever their friendship says.
    let fond = if pa.spouse == Some(b) { pa.affinity(b).max(MARRIED_BOND) } else { pa.affinity(b) };
    let family = COMPANY * fond - 0.02 * gap;
    let (wealth, comfort) = if pa.household == pb.household { (0.0, 0.0) } else {
        let (mine, theirs) = (per_adult(w, pa.household), per_adult(w, pb.household));
        // The children the other brings, and keeps under the shared roof.
        let brought = pb.children.iter().filter(|c| w.persons.get(c.ix()).is_some_and(|c| c.present && c.household == pb.household && c.age_on(day) < ADULT_AGE && !pa.children.contains(&c.id))).count() as f32;
        let keep = brought * KEEP_SHARE * cost * CHILDHOOD_DAYS * 0.25;
        let pooled = 0.5 * (mine + theirs) - 0.5 * keep;
        let wealth = life::wealth_part(pooled, cost) - life::wealth_part(mine, cost);
        // They would live under the better roof of the two.
        let better = if housing_rank(w, pb.household) > housing_rank(w, pa.household) { pb.household } else { pa.household };
        let comfort = 0.4 * (housing::home_quality(w, better) - housing::home_quality(w, pa.household)).clamp(-1.0, 1.0);
        (wealth, comfort)
    };
    worth_of(w, a, &[(Pref::Family, family), (Pref::Autonomy, -FREEDOM), (Pref::Wealth, wealth), (Pref::Comfort, comfort)])
}

fn close_kin_or_self(w: &World, a: PersonId, b: PersonId) -> bool { super::close_kin(w, a, b) }

fn free_to_marry(w: &World, p: &Person, day: i32) -> bool { can_act(w, p) && p.spouse.is_none() && p.age_on(day) >= ADULT_AGE }

/// Each morning: unmarried adults who are friends (or acquaintances), not close kin, and would each be better
/// off married may marry, law permitting. Each looks only at their own friends. Walks the people once.
pub(super) fn courtship(w: &mut World) {
    let day = w.day();
    let mut pairs: Vec<(PersonId, PersonId)> = Vec::new();
    let mut spoken = vec![false; w.persons.len()];
    for a in &w.persons {
        if spoken[a.id.ix()] || !free_to_marry(w, a, day) { continue; }
        // The dearest friend who feels the same.
        let mut best: Option<(f32, PersonId)> = None;
        for f in &a.friends {
            if f.affinity < COURT_AFFINITY || spoken.get(f.id.ix()).copied().unwrap_or(true) { continue; }
            let Some(b) = w.persons.get(f.id.ix()) else { continue };
            if b.sex == a.sex || !free_to_marry(w, b, day) { continue; }
            let mutual = f.affinity.min(b.affinity(a.id));
            if mutual < COURT_AFFINITY || super::close_kin(w, a.id, b.id) { continue; }
            if best.is_none_or(|x| mutual > x.0) { best = Some((mutual, b.id)); }
        }
        if let Some((_, b)) = best {
            pairs.push((a.id, b));
            spoken[a.id.ix()] = true;
            spoken[b.ix()] = true;
        }
    }
    for (a, b) in pairs {
        if !w.rng.chance(PROPOSAL_CHANCE) { continue; }
        let (gain_a, gain_b) = (marriage_gain(w, a, b), marriage_gain(w, b, a));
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
            let (stays, mover) = if a_hosts { (a, b) } else { (b, a) };
            let into = w.persons[stays.ix()].household;
            join_household(w, mover, into);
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
/// `Marry` with quantity -1). They take their share of the purse, and a mother takes the children not grown; the
/// one who goes looks for a roof. Walks the people once.
pub(super) fn divorces(w: &mut World) {
    let mut out: Vec<(PersonId, PersonId, f32)> = Vec::new();
    for p in &w.persons {
        let Some(s) = p.spouse else { continue };
        if !can_act(w, p) || s < p.id { continue; }
        out.push((p.id, s, 0.0));
    }
    for (a, b, _) in out {
        if !w.rng.chance(RECONSIDER) { continue; }
        let (ga, gb) = (marriage_gain(w, a, b), marriage_gain(w, b, a));
        let (leaver, other, g) = if ga <= gb { (a, b, ga) } else { (b, a, gb) };
        if g >= -DIVORCE_BAR { continue; }
        let mut act = Act::new(Action::Marry, w.persons[leaver.ix()].loc, in_coins(w, leaver, -g));
        act.other = Some(other);
        act.quantity = -1.0;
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

/// Grown children under a parent's roof set up on their own (with a spouse and their children, if they have them)
/// once it would better their lives: the freedom of a home of their own and room to live, against leaving the
/// family hearth and paying rent out of what they earn - and only while what they earn would keep them. They take
/// half an equal share of the purse for each adult going, and look for a home through `housing::seek`; if they
/// find no roof of their own, they stay. Walks the people once.
pub(super) fn leaving_home(w: &mut World) {
    let day = w.day();
    let cost = w.stats.cost_of_living.max(0.1);
    let mut candidates: Vec<(Vec<PersonId>, f32)> = Vec::new();
    let mut counted = vec![false; w.persons.len()];
    for p in &w.persons {
        if counted[p.id.ix()] || !can_act(w, p) { continue; }
        let age = p.age_on(day);
        if !(ADULT_AGE + 1.0..40.0).contains(&age) || !with_parent(w, p.id) { continue; }
        // Those who would go together: a spouse under the same roof, and their young children.
        let mut unit = vec![p.id];
        if let Some(s) = p.spouse { if w.persons[s.ix()].present && w.persons[s.ix()].household == p.household { unit.push(s); } }
        let grown = unit.len();
        for i in 0..grown { unit.extend(own_young(w, unit[i], p.household, day)); }
        unit.sort();
        unit.dedup();
        let income: f32 = unit.iter().map(|q| w.persons[q.ix()].income.avg.max(0.0)).sum();
        let needs = cost * (grown as f32 + 0.5 * (unit.len() - grown) as f32);
        if income < 1.1 * needs { continue; }
        for q in &unit { counted[q.ix()] = true; }
        candidates.push((unit, income));
    }
    for (unit, income) in candidates {
        if !w.rng.chance(LEAVE_URGE) { continue; }
        let Some(rent) = a_home_on_offer(w) else { continue };
        if rent > 0.4 * income { continue; }
        let first = unit[0];
        let old = w.persons[first.ix()].household;
        let grown = unit.iter().filter(|q| w.persons[q.ix()].age_on(day) >= ADULT_AGE).count() as f32;
        let adults_before = w.adults_of(old).len().max(1) as f32;
        // What it is worth to them: a home of their own and room, against the family hearth and the rent.
        let crowd = |k: f32| 1.0 / (k / 4.0).max(1.0).sqrt();
        let under = (w.households[old.ix()].members.len() + w.households[old.ix()].home.guests.len()) as f32;
        let room = 0.5 * (crowd(unit.len() as f32) - crowd(under));
        let held = per_adult(w, old) * 0.5;
        let wealth = life::wealth_part(held - rent * DAYS_PER_YEAR as f32 * 0.5, cost) - life::wealth_part(held, cost);
        let worth = worth_of(w, first, &[(Pref::Autonomy, 0.25), (Pref::Family, -0.08), (Pref::Comfort, room), (Pref::Wealth, wealth)]);
        if worth <= 0.0 { continue; }
        let surname = w.persons[first.ix()].surname.clone();
        let new = split_off(w, &unit, &surname, 0.5 * grown / adults_before);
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
