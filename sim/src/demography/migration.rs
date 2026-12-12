//! Leaving town for good, and arriving from elsewhere.
//!
//! Households leave when how they fare here has fallen, for a while, below what they think the road would give
//! them, by more than holds them (kin and friends under other roofs, the pull of the familiar, property they
//! would sell at a loss). The unattached jobless go to seek work elsewhere when an outside wage beats what holds
//! them. Strangers come when the town looks better from outside than the life they have. Every coin that crosses
//! the gates goes through `World::mint` / `World::sink` at `Door::Gate`.
use super::death::HURRIED_SALE;
use super::kin::kin_elsewhere;
use super::{in_coins, Leaving};
use crate::statute::{Act, Action, EventKind};
use crate::types::*;
use crate::{decide, economy, housing, law, life};

/// What a household weighs the road at, in wellbeing: life on the move and starting again elsewhere, before
/// anything holds them. They think of going once they have fared worse than this for `MISERY_DAYS`.
pub const ROAD_WELLBEING: f32 = -0.15;
/// How people fare, on the whole, in an ordinary town elsewhere: the bar this town is set against from outside.
pub const OUTSIDE_WELLBEING: f32 = 0.0;
/// Days of faring worse than the road before a household thinks of leaving.
pub const MISERY_DAYS: u16 = 10;
/// Chance a day that a household minded to go sets out.
const SET_OUT: f32 = 0.25;
/// Chance a week that someone minded to seek work elsewhere goes.
const SEEK_CHANCE: f32 = 0.12;
/// Households a day that turn up at the gates per hundred of the town, when it looks as good as it can.
const ARRIVALS_PER_HUNDRED: f32 = 0.04;
/// A share of vacant dwellings (of households) at which newcomers count on finding a roof.
const ROOM_TO_SPARE: f32 = 0.03;
/// Unemployment ordinary anywhere.
const ORDINARY_IDLE: f32 = 0.08;

fn valid_gates(w: &World) -> Vec<PlaceId> { w.map.gates.iter().copied().filter(|g| g.ix() < w.places.len()).collect() }

fn nearest_gate(w: &World, from: PlaceId) -> Option<PlaceId> { valid_gates(w).into_iter().min_by_key(|g| w.travel_slots(from, *g)) }

/// What a day's work pays beyond the gates: the founding wage for the usual working day.
pub fn outside_day_wage(w: &World) -> f32 {
    let c = &w.codex.culture;
    w.codex.base_wage * (c.work_to - c.work_from - 1.0).clamp(4.0, 12.0)
}

/// What holds one person here, in wellbeing: kin and friends under other roofs, the familiar. Not counting what
/// they own.
fn hold_of(w: &World, p: &Person, h: HouseholdId) -> f32 {
    let friends: f32 = p.friends.iter().filter(|f| w.persons.get(f.id.ix()).is_some_and(|q| q.present && q.household != h)).map(|f| f.affinity).sum();
    0.06 * kin_elsewhere(w, p.id) as f32 * p.prefs[Pref::Family]
        + 0.03 * friends.min(6.0) * (0.3 + 0.7 * p.prefs[Pref::Sociability])
        + 0.1 * p.prefs[Pref::Continuity]
}

/// What a household would lose on its land and buildings by selling in haste, as a share of its wealth part.
fn property_loss(w: &World, h: HouseholdId, adults: f32) -> f32 {
    let hh = &w.households[h.ix()];
    let value: f32 = hh.holdings.parcels.iter().map(|pc| {
        let pc = &w.parcels[pc.ix()];
        pc.land_value + pc.building.and_then(|b| w.buildings.get(b.ix())).map(|b| b.value).unwrap_or(0.0)
    }).sum();
    if value <= 0.0 { return 0.0; }
    let cost = w.stats.cost_of_living.max(0.1);
    let held = hh.money.max(hh.wealth).max(0.0) / adults;
    life::wealth_part(held, cost) - life::wealth_part((held - value * (1.0 - HURRIED_SALE) / adults).max(0.0), cost)
}

/// What the road would do for a household: a season of what its adults could look to earn elsewhere (the outside
/// day's wage, at the odds of work in an ordinary town) over what they earn here - each earner's income by the
/// working day (rest days are not counted against it), and for those earning next to nothing (under a quarter of
/// their keep, as `seeking_fortune` has it) the going wage at the odds of work the town's unemployment gives - on
/// top of the coin they hold, as their wealth part would feel it and as much as they care for wealth. The jobless,
/// the ill-paid and the penniless feel it most; nothing for a house that does as well here.
fn prospect(w: &World, adults: &[PersonId], held: f32, cost: f32) -> f32 {
    let n = adults.len().max(1) as f32;
    let outside = outside_day_wage(w);
    let s = &w.stats;
    let going = if s.median_wage > 0.0 { outside * s.median_wage / w.codex.base_wage.max(0.01) } else { outside };
    let rest = w.codex.culture.rest_days.iter().filter(|d| **d < DAYS_PER_WEEK as u8).count().min(DAYS_PER_WEEK as usize - 1);
    let per_working_day = DAYS_PER_WEEK as f32 / (DAYS_PER_WEEK as usize - rest) as f32;
    let here = adults.iter().map(|a| {
        let e = w.persons[a.ix()].income.avg.max(0.0);
        if e < 0.25 * cost { (1.0 - s.unemployment.clamp(0.0, 1.0)) * going } else { e * per_working_day }
    }).sum::<f32>() / n;
    let road = (1.0 - ORDINARY_IDLE) * outside;
    let care = adults.iter().map(|a| w.persons[a.ix()].prefs[Pref::Wealth]).sum::<f32>() / n;
    (life::wealth_part(held + 28.0 * road, cost) - life::wealth_part(held + 28.0 * here, cost)).max(0.0) * care
}

/// Each morning: those who set out days ago and are still here are counted gone; then each household whose adults
/// have fared worse than the road (plus what holds them) for `MISERY_DAYS` has a chance of setting out - law
/// permitting. They walk to the nearest gate; `life` calls `depart` for each as they pass through it. Walks the
/// households once.
pub(super) fn emigration(w: &mut World) {
    let day = w.day();
    // Anyone who set out a day ago and is still here has surely reached the road by now.
    let stale: Vec<HouseholdId> = w.demo.leaving.iter().filter(|l| day - l.since >= 1).map(|l| l.household).collect();
    for h in stale {
        for m in w.households[h.ix()].members.clone() {
            let p = &w.persons[m.ix()];
            if p.present && p.jailed_until.is_none() { super::depart(w, m, "emigrated"); }
        }
        w.demo.leaving.retain(|l| l.household != h || !w.households[h.ix()].members.iter().any(|m| w.persons[m.ix()].present));
    }
    let gone: Vec<PersonId> = w.demo.seekers.iter().filter(|(_, since)| day - since >= 1).map(|(p, _)| *p).collect();
    w.demo.seekers.retain(|(_, since)| day - since < 1);
    for p in gone {
        let q = &w.persons[p.ix()];
        if q.present && q.jailed_until.is_none() { super::depart(w, p, "went to seek work elsewhere"); }
    }
        if w.demo.low_days.len() < w.households.len() { w.demo.low_days.resize(w.households.len(), 0); }
    let cost = w.stats.cost_of_living.max(0.1);
    let mut going: Vec<(HouseholdId, PersonId, f32)> = Vec::new();
    for i in 0..w.households.len() {
        let h = HouseholdId(i as u32);
        let hh = &w.households[i];
        if hh.members.is_empty() || w.demo.is_leaving(h) { continue; }
        let adults = w.adults_of(h);
        if adults.is_empty() { continue; }
        let n = adults.len() as f32;
        let (mut fare, mut hold) = (0.0f32, 0.0f32);
        for a in &adults {
            let p = &w.persons[a.ix()];
            fare += p.wellbeing.total;
            hold += hold_of(w, p, h);
        }
        let (fare, hold) = (fare / n, hold / n + property_loss(w, h, n));
        // What they carry would ease the road a little.
        let held = hh.money.max(0.0) / n;
        let purse = 0.1 * life::wealth_part(held, cost);
        let gap = ROAD_WELLBEING + purse + prospect(w, &adults, held, cost) - fare - hold;
        let low = &mut w.demo.low_days[i];
        *low = if gap > 0.0 { (*low + 1).min(10_000) } else { low.saturating_sub(2) };
        let low = *low;
        let played = w.polity.player.possessing.filter(|p| adults.contains(p));
        let wish = if played.is_some() { w.polity.player.overrides.emigrate } else { None };
        if wish == Some(false) { continue; }
        let forced = wish == Some(true);
        if !forced && low < MISERY_DAYS { continue; }
        if adults.iter().any(|a| w.persons[a.ix()].jailed_until.is_some()) { continue; }
        let Some(head) = played.or_else(|| w.head_of(h)) else { continue };
        going.push((h, head, if forced { gap.max(0.05) } else { gap }));
    }
    for (h, head, gap) in going {
        let forced = w.polity.player.possessing == Some(head) && w.polity.player.overrides.emigrate == Some(true);
        if !forced && !w.rng.chance(SET_OUT) { continue; }
        let from = w.home_of(head).unwrap_or(w.persons[head.ix()].loc);
        let Some(gate) = nearest_gate(w, from) else { continue };
        if forced { w.polity.player.overrides.emigrate = None; }
        let value = in_coins(w, head, gap).max(decide::daily_scale(w, head));
        if !law::attempt(w, head, &Act::new(Action::Emigrate, gate, value)).proceeds() {
            // Kept in: they will think of it again before long.
            w.demo.low_days[h.ix()] = MISERY_DAYS / 2;
            continue;
        }
        w.demo.leaving.push(Leaving { household: h, since: day });
        for m in w.households[h.ix()].members.clone() {
            let p = &w.persons[m.ix()];
            if !p.present || p.jailed_until.is_some() { continue; }
            if p.age_on(day) >= ADULT_AGE { w.note(m, "hardship", "There is nothing left for us here. We are leaving town."); }
            life::go(w, m, gate, Plan { activity: Activity::Leaving, slots: 1, doing: "Leaving town".to_string(), arg: 0 });
        }
    }
}

/// Once a week: someone grown, unattached, without work and with no opening to be had, weighs what a day's labour
/// would bring them beyond the gates against what they have here and what holds them - kin under their own roof
/// and others, friends, the familiar - and, if the road wins, goes alone to seek their living elsewhere. (A
/// household leaves together only when it fares badly; see `emigration`.) The law may forbid it.
pub(super) fn seeking_fortune(w: &mut World) {
    if w.weekday() != 3 { return; }
    let day = w.day();
    let cost = w.stats.cost_of_living.max(0.1);
    let outside = outside_day_wage(w);
    let mut going: Vec<(PersonId, f32)> = Vec::new();
    for p in &w.persons {
        if !p.present || p.jailed_until.is_some() || !p.jobs.is_empty() || p.spouse.is_some() || p.activity == Activity::Leaving { continue; }
        if w.demo.seekers.iter().any(|(q, _)| *q == p.id) { continue; }
        let age = p.age_on(day);
        if !(ADULT_AGE + 1.0..45.0).contains(&age) || w.demo.is_leaving(p.household) || w.polity.player.possessing == Some(p.id) { continue; }
        // Only the destitute: those earning less than a quarter of their keep.
        if p.income.avg > 0.25 * cost { continue; }
        if p.children.iter().any(|c| w.persons.get(c.ix()).is_some_and(|c| c.present && c.age_on(day) < ADULT_AGE)) { continue; }
        // Nor whoever answers alone for others under the roof.
        let hh = &w.households[p.household.ix()];
        let others = hh.members.iter().filter(|m| **m != p.id && w.persons[m.ix()].present).count() as f32;
        let other_adults = hh.members.iter().filter(|m| **m != p.id && w.persons[m.ix()].present && w.persons[m.ix()].age_on(day) >= ADULT_AGE).count();
        if other_adults == 0 && others > 0.0 { continue; }
        // What a wage would do for them, as their wealth part would feel a season of it.
        let gain = life::wealth_part((outside - p.income.avg.max(0.0)) * 28.0, cost) * (0.5 + p.prefs[Pref::Wealth]);
        let hold = hold_of(w, p, p.household) + 0.06 * others * p.prefs[Pref::Family];
        if gain > hold { going.push((p.id, gain - hold)); }
    }
    for (p, gap) in going {
        if !w.rng.chance(SEEK_CHANCE) { continue; }
        // One who could be taken on here stays to be.
        if economy::best_opening(w, p).is_some() { continue; }
        let from = w.persons[p.ix()].loc;
        let Some(gate) = nearest_gate(w, from) else { continue };
        let value = in_coins(w, p, gap);
        if !law::attempt(w, p, &Act::new(Action::Emigrate, gate, value)).proceeds() { continue; }
        w.note(p, "hardship", "There is no work for me here. I am going to look for it elsewhere.");
        w.demo.seekers.push((p, w.day()));
        life::go(w, p, gate, Plan { activity: Activity::Leaving, slots: 1, doing: "Leaving town".to_string(), arg: 0 });
    }
}

/// See `demography::town_appeal`: the going wage against the founding wage, whether there is work, whether there
/// are homes to be had, and how the people there fare against an ordinary town.
pub(super) fn town_appeal(w: &World) -> f32 {
    let s = &w.stats;
    let base = w.codex.base_wage.max(0.01);
    let wage = if s.median_wage > 0.0 { (s.median_wage / base - 1.0).clamp(-1.0, 1.0) } else { 0.0 };
    let work = -2.0 * (s.unemployment - ORDINARY_IDLE).max(0.0);
    let room = (s.vacant_dwellings as f32 / (ROOM_TO_SPARE * s.households.max(1) as f32)).min(1.0);
    let homes = 0.4 * room - 0.3;
    let fare = s.mean_wellbeing.clamp(-1.0, 1.0) - OUTSIDE_WELLBEING;
    wage + work + homes + fare
}

/// Each day, if the town looks better than the world outside and has a roof to be had, households may turn up at a
/// gate hoping to settle: more the better it looks and the bigger it is.
pub(super) fn immigration(w: &mut World) {
    if !w.settings.immigration { return; }
    let gates = valid_gates(w);
    if gates.is_empty() { return; }
    // Nobody settles in a town with no roof to be had (they might lodge, but they would not come for that).
    if w.stats.vacant_dwellings == 0 && w.housing.to_let.is_empty() { return; }
    let appeal = town_appeal(w);
    if appeal <= 0.0 { return; }
    let expected = ARRIVALS_PER_HUNDRED * appeal.min(1.0) * w.stats.population as f32 / 100.0;
    let mut n = expected.floor() as u32;
    if w.rng.chance(expected.fract()) { n += 1; }
    for _ in 0..n {
        let gate = gates[w.rng.index(gates.len())];
        arrive(w, gate, appeal);
    }
}

/// A household of strangers reaches `gate`: a single person, a couple, a family or a lone parent, with what coin
/// they carry (minted at the gate). Returns the household if they were let in (or came in regardless).
pub fn arrive(w: &mut World, gate: PlaceId, appeal: f32) -> Option<HouseholdId> {
    let surname = super::family_name(w);
    let h = super::new_household(w, &surname);
    let kind = w.rng.f32();
    let mut adults: Vec<PersonId> = Vec::new();
    let mut kids = 0;
    if kind < 0.40 {
        let age = w.rng.range(18.0, 40.0);
        adults.push(super::new_person(w, h, None, age, &surname));
    } else {
        let lone = kind >= 0.95;
        let age = w.rng.range(20.0, 42.0);
        if lone {
            adults.push(super::new_person(w, h, None, age.max(19.0), &surname));
        } else {
            let (her, his) = (age + w.rng.range(-3.0, 3.0), age + w.rng.range(-3.0, 4.0));
            let a = super::new_person(w, h, Some(Sex::Female), her.max(17.0), &surname);
            let b = super::new_person(w, h, Some(Sex::Male), his.max(17.0), &surname);
            w.persons[a.ix()].spouse = Some(b);
            w.persons[b.ix()].spouse = Some(a);
            adults.push(a);
            adults.push(b);
        }
        if kind >= 0.65 { kids = if lone { w.rng.int(1, 2) } else { w.rng.int(1, 3) }; }
    }
    // A household eats at one table: their tastes are near one another's.
    let mut table = [0.0; TASTE_DIMS];
    for t in table.iter_mut() { *t = w.rng.range(-1.0, 1.0); }
    for a in &adults {
        let mut t = table;
        for x in t.iter_mut() { *x = (*x + w.rng.gauss(0.0, 0.2)).clamp(-1.0, 1.0); }
        w.persons[a.ix()].taste = t;
    }
    let day = w.day();
    let youngest = adults.iter().map(|a| w.persons[a.ix()].age_on(day)).fold(f32::MAX, f32::min);
    let mother = adults.iter().copied().find(|a| w.persons[a.ix()].sex == Sex::Female);
    let father = adults.iter().copied().find(|a| w.persons[a.ix()].sex == Sex::Male);
    let mut members = adults.clone();
    for _ in 0..kids {
        let oldest = (youngest - 18.0).min(15.5);
        if oldest < 0.5 { break; }
        let age = w.rng.range(0.5, oldest);
        let c = super::new_person(w, h, None, age, &surname);
        let (parent, other) = match (mother, father) { (Some(m), f) => (m, f), (None, Some(f)) => (f, None), (None, None) => (c, None) };
        if parent != c {
            let (genes, prefs) = super::inherit(w, parent, other);
            let taste = super::inherit_taste(w, parent, other);
            let child = &mut w.persons[c.ix()];
            child.genes = genes;
            child.prefs = prefs;
            child.taste = taste;
        }
        let child = &mut w.persons[c.ix()];
        child.mother = mother;
        child.father = father;
        for parent in &adults { w.persons[parent.ix()].children.push(c); }
        members.push(c);
    }
    for m in &members {
        w.persons[m.ix()].immigrant = true;
        w.set_loc(*m, gate);
    }
    let head = adults[0];
    let value = in_coins(w, head, appeal.clamp(0.02, 1.0) * 0.2);
    if !law::attempt(w, head, &Act::new(Action::Immigrate, gate, value)).proceeds() {
        // Turned back, or unwilling to enter against the law: they go on down the road and were never of the town.
        for m in &members {
            w.unplace(*m);
            w.persons[m.ix()].present = false;
        }
        w.households[h.ix()].members.clear();
        w.demo.turned_back += 1;
        return None;
    }
    // What they carry is coin coming into the town from outside.
    let purse = outside_day_wage(w) * w.rng.range(4.0, 12.0) * adults.len() as f32;
    let came = w.mint(Owner::Household(h), purse, Door::Gate);
    w.demo.coin_in += came;
    housing::seek(w, h);
    w.stats.population += members.len() as u32;
    w.demo.arrivals += members.len() as u32;
    w.demo.arrivals_today += members.len() as u32;
    if !w.is_fork() {
        let town = if w.town_name.is_empty() { "town".to_string() } else { w.town_name.clone() };
        let gate_name = w.places[gate.ix()].name.clone();
        for a in &adults { w.note(*a, "home", format!("Arrived in {town} hoping to make a life here.")); }
        let text = if members.len() > 1 { format!("The {surname} household arrived at the {gate_name}, hoping to settle.") }
            else { format!("{} arrived at the {gate_name}, hoping to settle.", w.persons[head.ix()].full_name()) };
        w.chronicle_about("people", text, members.clone(), None);
    }
    for m in &members { law::emit(w, EventKind::Immigration, *m); }
    Some(h)
}

/// Diagnostic: of households under a day's living in coin, how many, their adults' mean fare, hold, purse and gap
/// against the road, how many have been low for `MISERY_DAYS`; and of jobless adults, how many pass each of
/// `seeking_fortune`'s tests in turn.
pub fn why_stay(w: &World) -> String {
    let cost = w.stats.cost_of_living.max(0.1);
    let (mut n, mut fare, mut hold, mut purse, mut gap, mut low) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0u32);
    for hh in w.households.iter().filter(|h| !h.members.is_empty() && h.money < cost * h.members.len() as f32) {
        let adults = w.adults_of(hh.id);
        if adults.is_empty() { continue; }
        let k = adults.len() as f32;
        let f = adults.iter().map(|a| w.persons[a.ix()].wellbeing.total).sum::<f32>() / k;
        let ho = adults.iter().map(|a| hold_of(w, &w.persons[a.ix()], hh.id)).sum::<f32>() / k + property_loss(w, hh.id, k);
        let pu = 0.1 * life::wealth_part(hh.money.max(0.0) / k, cost) + prospect(w, &adults, hh.money.max(0.0) / k, cost);
        n += 1.0; fare += f; hold += ho; purse += pu; gap += ROAD_WELLBEING + pu - f - ho;
        if w.demo.low_days.get(hh.id.ix()).is_some_and(|d| *d >= MISERY_DAYS) { low += 1; }
    }
    let day = w.day();
    let mut c = [0u32; 6]; // jobless adults; unattached; age; destitute; no young children; gain > hold
    for p in w.persons.iter().filter(|p| p.present && p.jobs.is_empty() && p.age_on(day) >= ADULT_AGE + 1.0 && p.age_on(day) < 60.0) {
        c[0] += 1;
        if p.spouse.is_some() { continue; } c[1] += 1;
        if p.age_on(day) >= 45.0 { continue; } c[2] += 1;
        if p.income.avg > 0.25 * cost { continue; } c[3] += 1;
        if p.children.iter().any(|ch| w.persons.get(ch.ix()).is_some_and(|ch| ch.present && ch.age_on(day) < ADULT_AGE)) { continue; } c[4] += 1;
        let hh = &w.households[p.household.ix()];
        let others = hh.members.iter().filter(|m| **m != p.id && w.persons[m.ix()].present).count() as f32;
        let gain = life::wealth_part((outside_day_wage(w) - p.income.avg.max(0.0)) * 28.0, cost) * (0.5 + p.prefs[Pref::Wealth]);
        if gain > hold_of(w, p, p.household) + 0.06 * others * p.prefs[Pref::Family] { c[5] += 1; }
    }
    let k = n.max(1.0);
    format!("poor households {n:.0}: fare {:.3} hold {:.3} purse+prospect {:.3} gap {:.3}, low {low} | jobless 18-59 {} unattached {} <45 {} destitute {} childless {} road wins {} | departures {} arrivals {} appeal {:.2}",
        fare / k, hold / k, purse / k, gap / k, c[0], c[1], c[2], c[3], c[4], c[5], w.demo.departures, w.demo.arrivals, town_appeal(w))
}
