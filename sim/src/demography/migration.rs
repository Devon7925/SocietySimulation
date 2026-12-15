//! Arriving from elsewhere. Strangers come when the town looks better from outside than the life they have; nobody
//! living leaves the world (death is the only way out of it). Every coin that crosses the gates goes through
//! `World::mint` at `Door::Gate`.
use super::in_coins;
use crate::statute::{Act, Action, EventKind};
use crate::types::*;
use crate::{housing, law};

/// How people fare, on the whole, in an ordinary town elsewhere: the bar this town is set against from outside.
const OUTSIDE_WELLBEING: f32 = 0.0;
/// Households a day that turn up at the gates per hundred of the town, when it looks as good as it can (about one
/// a year).
const ARRIVALS_PER_HUNDRED: f32 = 1.12 / DAYS_PER_YEAR as f32;
/// A share of vacant dwellings (of households) at which newcomers count on finding a roof.
const ROOM_TO_SPARE: f32 = 0.03;
/// Unemployment ordinary anywhere.
const ORDINARY_IDLE: f32 = 0.08;

fn valid_gates(w: &World) -> Vec<PlaceId> { w.map.gates.iter().copied().filter(|g| g.ix() < w.places.len()).collect() }

/// What a day's work pays beyond the gates: the founding wage for the usual working day.
pub fn outside_day_wage(w: &World) -> f32 {
    let c = &w.codex.culture;
    w.codex.base_wage * (c.work_to - c.work_from - 1.0).clamp(4.0, 12.0)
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
