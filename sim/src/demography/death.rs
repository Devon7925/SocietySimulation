//! Mortality and everyday sickness; dying and leaving; what a person leaves behind; children left alone.
use super::kin::*;
use crate::codex::{Capability, Effect};
use crate::public::{self, PlaceEffect};
use crate::statute::{Act, Action, EventKind};
use crate::types::*;
use crate::{decide, economy, housing, law, life};

// The species' biology. The codex says nothing of how long its people live, so these are the constants of the
// one kind of body there is. Years are short (28 days): a day's hazard at 60 of 0.003 is about 8% a year.

/// Chance a day of dying of nothing in particular, at any age.
pub const BACKGROUND_HAZARD: f32 = 0.00012;
/// Extra chance a day for a newborn, falling away over the first years (`INFANT_YEARS`).
pub const INFANT_HAZARD: f32 = 0.0012;
const INFANT_YEARS: f32 = 0.8;
/// The hazard of age at sixty, and how fast it grows (doubling about every six years).
pub const SENESCENCE_AT_60: f32 = 0.003;
pub const GOMPERTZ_RATE: f32 = 0.12;
/// Health a sound body keeps; below it the hazard is multiplied by 1 + `FRAILTY` x (shortfall / `SOUND_HEALTH`)^2,
/// so at death's door (health 0) by 1 + `FRAILTY`.
const SOUND_HEALTH: f32 = 75.0;
pub const FRAILTY: f32 = 3.0;
/// Starving (Sustenance near nothing) and going without shelter (Comfort near nothing) add to the hazard at most
/// these shares. (Most of what hunger and exposure do to a body they do through health, which `life` keeps.)
const HUNGER: f32 = 0.5;
const EXPOSURE: f32 = 0.3;
const WANTING: f32 = 25.0;

/// Chance a day that someone in their prime falls ill of the ordinary run of sickness: more with age, more where
/// sickness passes easily (`PlaceEffect::Contagion` at home), less with the town's healing.
pub const ILLNESS_RATE: f32 = 0.004;
/// Share of their value an emigrating household's property fetches when they cannot wait for a buyer.
pub const HURRIED_SALE: f32 = 0.5;

fn healing(w: &World) -> f32 { 1.0 + 0.5 * w.codex.level(Capability::Healing) as f32 }

/// See `demography::death_hazard`.
pub(super) fn hazard(w: &World, p: PersonId) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    if !per.present { return 0.0; }
    let age = per.age_on(w.day()).max(0.0);
    let base = BACKGROUND_HAZARD + INFANT_HAZARD * (-age / INFANT_YEARS).exp() + SENESCENCE_AT_60 * (GOMPERTZ_RATE * (age - 60.0)).exp();
    let health = life::want_now(w, p, Want::Health);
    let frail = ((SOUND_HEALTH - health) / SOUND_HEALTH).clamp(0.0, 1.0);
    let short = |want: Want| ((WANTING - life::want_now(w, p, want)) / WANTING).clamp(0.0, 1.0);
    let (hunger, exposure) = (short(Want::Sustenance), short(Want::Comfort));
    let h = base * (1.0 + FRAILTY * frail * frail) * (1.0 + HUNGER * hunger * hunger) * (1.0 + EXPOSURE * exposure * exposure) / healing(w) * per.mortality(w.slot);
    if h.is_finite() { h.clamp(0.0, 1.0) } else { 0.0 }
}

/// Each morning: some fall ill (a dose of lost health), some die. Walks the people once.
pub(super) fn mortality(w: &mut World) {
    let day = w.day();
    let heal = healing(w);
    let mut ill: Vec<(PersonId, f32)> = Vec::new();
    let mut dying: Vec<(PersonId, &'static str)> = Vec::new();
    for i in 0..w.persons.len() {
        if !w.persons[i].present { continue; }
        let id = PersonId(i as u32);
        // The same draws for everyone, whatever befalls them, so that one fate does not shift the next.
        let (r_ill, severity, r_death) = (w.rng.f32(), w.rng.range(8.0, 30.0), w.rng.f32());
        let age = w.persons[i].age_on(day);
        let home = w.home_of(id).unwrap_or(w.persons[i].loc);
        let contagion = public::effect_at(w, home, PlaceEffect::Contagion).clamp(0.2, 5.0);
        let p_ill = ILLNESS_RATE * (1.0 + (age - 40.0).max(0.0) / 15.0 + if age < 5.0 { 0.5 } else { 0.0 }) * contagion / heal;
        if r_ill < p_ill { ill.push((id, severity)); }
        if r_death < hazard(w, id) {
            let health = life::want_now(w, id, Want::Health);
            let cause = if life::want_now(w, id, Want::Sustenance) < 5.0 && health < 40.0 { "hunger" }
                else if health < 40.0 { "illness" }
                else if age >= ELDER_AGE { "old age" }
                else if age < 3.0 { "a childhood fever" }
                else { "a sudden fever" };
            dying.push((id, cause));
        }
    }
    for (id, severity) in ill {
        life::dose(w, id, Effect::Heal { points: -severity });
        w.note(id, "health", "Woke feeling ill.");
    }
    for (id, cause) in dying { die(w, id, cause); }
}

/// How `q` would speak of `p`.
fn spoken_of(w: &World, q: PersonId, p: PersonId) -> String {
    let (me, them) = (w.person(q), w.person(p));
    let female = them.sex == Sex::Female;
    let siblings = [me.mother, me.father].iter().flatten().any(|x| [them.mother, them.father].contains(&Some(*x)));
    let tie = if me.spouse == Some(p) { if female { "My wife" } else { "My husband" } }
        else if me.mother == Some(p) { "My mother" }
        else if me.father == Some(p) { "My father" }
        else if me.children.contains(&p) { if female { "My daughter" } else { "My son" } }
        else if siblings { if female { "My sister" } else { "My brother" } }
        else if me.affinity(p) >= 0.3 { "My friend" }
        else { "" };
    if tie.is_empty() { them.full_name() } else { format!("{tie} {}", them.name) }
}

/// Those in town who care what becomes of `p`, how much, and how they speak of them: their household, their kin
/// and their friends (nobody else cares as much as `at_least`). Bounded by those ties.
fn those_who_care(w: &World, p: PersonId, at_least: f32) -> Vec<(PersonId, f32, String)> {
    let me = w.person(p);
    let mut near: Vec<PersonId> = w.households[me.household.ix()].members.clone();
    near.extend([me.spouse, me.mother, me.father].into_iter().flatten());
    near.extend(me.children.iter().copied());
    for par in [me.mother, me.father].into_iter().flatten() { if let Some(x) = w.persons.get(par.ix()) { near.extend(x.children.iter().copied()); } }
    near.extend(me.friends.iter().map(|f| f.id));
    near.sort();
    near.dedup();
    let mut out = Vec::new();
    for q in near {
        if q == p || !w.persons.get(q.ix()).is_some_and(|x| x.present) { continue; }
        let r = decide::regard(w, q, p);
        if r >= at_least { out.push((q, r, spoken_of(w, q, p))); }
    }
    out
}

/// See `demography::die`.
pub(super) fn die(w: &mut World, p: PersonId, cause: &str) {
    if p.ix() >= w.persons.len() || !w.persons[p.ix()].alive { return; }
    if !w.persons[p.ix()].present {
        // Died somewhere else: there is nothing in town left to settle.
        w.persons[p.ix()].alive = false;
        return;
    }
    let day = w.day();
    let (name, age, h) = { let q = &w.persons[p.ix()]; (q.full_name(), q.age_on(day), q.household) };
    let mourners = those_who_care(w, p, 0.2);
    let adults_before = w.adults_of(h).len().max(1) as f32;
    // The law hears of it while they are still of the town.
    law::emit(w, EventKind::Death, p);
    if !w.persons[p.ix()].present { w.persons[p.ix()].alive = false; return; }
    super::gone(w, p, "died");
    w.persons[p.ix()].alive = false;
    w.demo.deaths += 1;
    w.demo.deaths_today += 1;

    // Grief, in proportion to how much each cared.
    let unnatural = !matches!(cause, "old age" | "illness" | "a sudden fever" | "a childhood fever");
    for (q, regard, spoken) in mourners {
        life::add_want(w, q, Want::Company, -25.0 * regard);
        life::add_want(w, q, Want::Diversion, -35.0 * regard);
        if unnatural { w.persons[q.ix()].felt.disorder += regard; }
        w.note(q, "grief", format!("{spoken} has died."));
    }
    if !w.is_fork() { w.chronicle_about("people", format!("{name}, aged {}, died of {cause}.", age.floor().max(0.0) as i32), vec![p], None); }

    if w.households[h.ix()].members.is_empty() {
        pass_estate(w, h, Some(p));
    } else {
        // Their share of the common purse is their estate; the law takes its part of it from the purse. The rest
        // stays where it was, with those they lived with.
        let share = if age >= ADULT_AGE { w.households[h.ix()].money.max(0.0) / adults_before } else { 0.0 };
        let tax = if share > 0.0 { law::inheritance_tax(w, p, share) } else { 0.0 };
        if tax > 0.05 { if let Some(heir) = w.head_of(h) { w.note(heir, "money", format!("The town took {tax:.1} of what {name} left.")); } }
        after_loss(w, h);
    }
}

/// A household has lost a member and still has some: if only children are left, someone takes them in.
fn after_loss(w: &mut World, h: HouseholdId) {
    if w.adults_of(h).is_empty() && !w.members(h).is_empty() { foster(w, h); }
}

/// Whom what `d` left should go to: the households of their children in town; failing them, of their parents,
/// brothers and sisters, grandchildren, nieces and nephews; failing kin, of the friend they held dearest. Empty if
/// there is nobody. Bounded by the family and the friends of one person.
fn heirs_of(w: &World, d: PersonId, h: HouseholdId) -> Vec<HouseholdId> {
    let day = w.day();
    let me = w.person(d);
    let ok = |q: PersonId| w.persons.get(q.ix()).is_some_and(|x| x.present && x.household != h && !w.demo.is_leaving(x.household));
    let grown = |q: PersonId| ok(q) && w.persons[q.ix()].age_on(day) >= ADULT_AGE;
    let mut heirs: Vec<HouseholdId> = Vec::new();
    let add = |q: PersonId, heirs: &mut Vec<HouseholdId>| { let x = w.persons[q.ix()].household; if !heirs.contains(&x) { heirs.push(x); } };
    for c in &me.children { if ok(*c) { add(*c, &mut heirs); } }
    if !heirs.is_empty() { return heirs; }
    let mut kin: Vec<PersonId> = Vec::new();
    let mut siblings: Vec<PersonId> = Vec::new();
    for par in [me.mother, me.father].into_iter().flatten() {
        kin.push(par);
        if let Some(x) = w.persons.get(par.ix()) { siblings.extend(x.children.iter().copied().filter(|s| *s != d)); }
    }
    for c in me.children.iter().chain(siblings.iter()) { if let Some(x) = w.persons.get(c.ix()) { kin.extend(x.children.iter().copied()); } }
    kin.extend(siblings);
    for q in kin { if grown(q) { add(q, &mut heirs); } }
    if !heirs.is_empty() { return heirs; }
    let dearest = me.friends.iter().filter(|f| f.affinity >= 0.3 && grown(f.id)).max_by(|a, b| a.affinity.total_cmp(&b.affinity).then(b.id.cmp(&a.id)));
    if let Some(f) = dearest { add(f.id, &mut heirs); }
    heirs
}

/// An emptied household's coin (deposits brought home first), stores, land and shares go to the heirs of the last
/// of it, less what the law takes of an estate; with no heirs, to the town. Its roof is given up.
fn pass_estate(w: &mut World, h: HouseholdId, lost: Option<PersonId>) {
    withdraw_all(w, h);
    if let Some(d) = lost { let estate = w.households[h.ix()].money.max(0.0); if estate > 0.0 { law::inheritance_tax(w, d, estate); } }
    let heirs = lost.map(|d| heirs_of(w, d, h)).unwrap_or_default();
    // integration: its debts pass to the heirs in turn (`economy::assign_loan`); with none, they stay with the
    // estate for the lender to call in.
    if !heirs.is_empty() {
        let debts: Vec<LoanId> = w.households[h.ix()].loans.iter().copied().filter(|l| w.loans.get(l.ix()).is_some_and(|x| !x.closed && x.borrower == Owner::Household(h))).collect();
        for (i, l) in debts.into_iter().enumerate() { economy::assign_loan(w, l, Owner::Household(heirs[i % heirs.len()])); }
    }
    let who = lost.map(|d| w.persons[d.ix()].full_name()).unwrap_or_else(|| format!("the {} household", w.households[h.ix()].name));
    let money = w.households[h.ix()].money.max(0.0);
    if heirs.is_empty() {
        let town = w.polity.town;
        if town.ix() < w.polity.jurisdictions.len() {
            law::treasury_collect(w, town, Owner::Household(h), money, None);
            let had = !w.households[h.ix()].holdings.parcels.is_empty();
            pass_holdings(w, h, &[Owner::State(town)]);
            if (money > 0.05 || had) && !w.is_fork() { w.chronicle_about("people", format!("With no heirs in town, what {who} left passed to the town."), lost.into_iter().collect(), None); }
        }
    } else {
        let each = money / heirs.len() as f32;
        for heir in &heirs { w.transfer(Owner::Household(h), Owner::Household(*heir), each); }
        let owners: Vec<Owner> = heirs.iter().map(|x| Owner::Household(*x)).collect();
        pass_holdings(w, h, &owners);
        for heir in heirs { if let Some(head) = w.head_of(heir) { w.note(head, "money", format!("We inherited {each:.0} and what else {who} left.")); } }
    }
    close_up(w, h, "the last of them is gone");
}

/// Who should take in these children: a living parent elsewhere, grown brothers and sisters, grandparents, aunts
/// and uncles; failing kin, the closest friends of their parents; failing those, their own friends. Bounded by
/// the family and friends of the children.
fn find_guardians(w: &World, h: HouseholdId, kids: &[PersonId]) -> Option<HouseholdId> {
    let day = w.day();
    let able = |q: PersonId| w.persons.get(q.ix()).is_some_and(|x| x.present && x.age_on(day) >= ADULT_AGE && x.household != h && !w.demo.is_leaving(x.household));
    let mut offers: Vec<(f32, PersonId)> = Vec::new();
    for &k in kids {
        let kid = w.person(k);
        for par in [kid.mother, kid.father].into_iter().flatten() {
            let Some(parent) = w.persons.get(par.ix()) else { continue };
            offers.push((10.0, par));
            for s in &parent.children { offers.push((8.0, *s)); }
            for g in [parent.mother, parent.father].into_iter().flatten() {
                offers.push((7.0, g));
                if let Some(grand) = w.persons.get(g.ix()) { for u in &grand.children { offers.push((6.0, *u)); } }
            }
            for f in &parent.friends { offers.push((f.affinity, f.id)); }
        }
        for f in &kid.friends { offers.push((0.5 * f.affinity, f.id)); }
    }
    let mut best: Option<(f32, PersonId)> = None;
    for (score, q) in offers {
        if able(q) && best.is_none_or(|b| score > b.0 || (score == b.0 && q < b.1)) { best = Some((score, q)); }
    }
    best.map(|b| w.person(b.1).household)
}

/// Children left with no adult go to live with kin or friends, taking what their household had with them.
fn foster(w: &mut World, h: HouseholdId) -> bool {
    let kids = w.members(h);
    let Some(to) = find_guardians(w, h, &kids) else { return false };
    let (from_name, to_name) = (w.households[h.ix()].name.clone(), w.households[to.ix()].name.clone());
    let hosts = w.adults_of(to);
    merge_households(w, h, to);
    for k in &kids { w.note(*k, "family", format!("We have gone to live with the {to_name} household.")); }
    for a in &hosts { w.note(*a, "family", format!("We have taken in the {from_name} children.")); }
    if !w.is_fork() { w.chronicle_about("people", format!("The orphaned {from_name} children were taken in by the {to_name} household."), kids, None); }
    true
}

/// A household leaving for good disposes of what it owns: to kin staying behind, as a gift; else sold in haste to
/// whichever of a few households with the coin would have it at half its worth (the coin goes in the purse they
/// carry away; the buyer's `law::attempt(OwnProperty)` is asked); else left to the town.
fn dispose(w: &mut World, h: HouseholdId, last: PersonId) {
    if w.households[h.ix()].holdings.parcels.is_empty() && w.households[h.ix()].firms.is_empty() { return; }
    let kin = heirs_of(w, last, h);
    if !kin.is_empty() {
        let owners: Vec<Owner> = kin.iter().map(|x| Owner::Household(*x)).collect();
        pass_holdings(w, h, &owners);
        return;
    }
    let parcels = w.households[h.ix()].holdings.parcels.clone();
    for pc in parcels {
        let worth = w.parcels[pc.ix()].land_value + w.parcels[pc.ix()].building.and_then(|b| w.buildings.get(b.ix())).map(|b| b.value).unwrap_or(0.0);
        let price = (worth * HURRIED_SALE).max(0.0);
        let mut sold = false;
        for _ in 0..4 {
            if w.households.is_empty() { break; }
            let buyer = HouseholdId(w.rng.index(w.households.len()) as u32);
            if buyer == h || w.households[buyer.ix()].members.is_empty() || w.demo.is_leaving(buyer) { continue; }
            if w.households[buyer.ix()].money < price + decide::cushion(w, &w.households[buyer.ix()]) { continue; }
            let Some(head) = w.head_of(buyer) else { continue };
            let mut act = Act::new(Action::OwnProperty, w.home_of(head).unwrap_or(w.map.heart), worth - price);
            act.parcel = Some(pc);
            act.building = w.parcels[pc.ix()].building;
            act.price = price;
            act.units_owned = housing::units_owned(w, Owner::Household(buyer)) + w.parcels[pc.ix()].building.map(|b| w.buildings[b.ix()].units.len() as u32).unwrap_or(0);
            if !law::attempt(w, head, &act).proceeds() { continue; }
            if housing::convey(w, pc, Owner::Household(buyer), price) {
                w.note(head, "money", format!("Bought from the departing {} household for {price:.0}.", w.households[h.ix()].name));
                sold = true;
                break;
            }
        }
        if !sold {
            let town = w.polity.town;
            let to = if town.ix() < w.polity.jurisdictions.len() { Owner::State(town) } else { Owner::None };
            housing::convey(w, pc, to, 0.0);
        }
    }
    // Shares nobody here would take with them go to the town.
    let town = w.polity.town;
    if town.ix() < w.polity.jurisdictions.len() { pass_holdings(w, h, &[Owner::State(town)]); }
}

/// See `demography::depart`.
pub(super) fn depart(w: &mut World, p: PersonId, why: &str) {
    if p.ix() >= w.persons.len() || !w.persons[p.ix()].present { return; }
    let day = w.day();
    let (name, adult, h) = { let q = &w.persons[p.ix()]; (q.full_name(), q.age_on(day) >= ADULT_AGE, q.household) };
    let together = w.demo.is_leaving(h);
    let adults_before = w.adults_of(h).len().max(1) as f32;
    let left_behind: Vec<(PersonId, f32, String)> = those_who_care(w, p, 0.25).into_iter().filter(|(q, _, _)| !(together && w.persons[q.ix()].household == h)).collect();
    let last = w.households[h.ix()].members.iter().all(|m| *m == p || !w.persons[m.ix()].present);
    if last { dispose(w, h, p); }

    super::gone(w, p, why);
    w.demo.departures += 1;
    w.demo.departures_today += 1;
    for (q, regard, spoken) in left_behind {
        life::add_want(w, q, Want::Company, -12.0 * regard);
        w.note(q, "grief", format!("{spoken} has left town for good."));
    }
    let reason = if why.trim().is_empty() { String::new() } else { format!(" ({})", why.trim()) };
    let from = if w.town_name.is_empty() { "town".to_string() } else { w.town_name.clone() };

    if w.households[h.ix()].members.is_empty() {
        // The last of the household to go: the purse leaves with them, coin going out of the town.
        withdraw_all(w, h);
        let carried = w.households[h.ix()].money.max(0.0);
        let out = w.sink(Owner::Household(h), carried, Door::Gate);
        w.demo.coin_out += out;
        let stock: Vec<(usize, f32)> = w.households[h.ix()].stock.iter().enumerate().filter(|(_, q)| **q > 0.0).map(|(g, q)| (g, *q)).collect();
        for (g, q) in stock { crate::economy::take_stock(w, h, GoodId(g as u16), q); }
        let hh_name = w.households[h.ix()].name.clone();
        close_up(w, h, "left town");
        if !w.is_fork() {
            let text = if together { format!("The {hh_name} household left {from} for good{reason}.") } else { format!("{name} left {from} for good{reason}.") };
            w.chronicle_about("people", text, vec![p], None);
        }
    } else if !together {
        // One person going alone takes a purse for the road: their share of what the house has put by, up to
        // what a month's living costs.
        if adult {
            let road = DAYS_PER_YEAR as f32 * w.stats.cost_of_living.max(0.5);
            let share = (w.households[h.ix()].money.max(0.0) / adults_before).min(road);
            let out = w.sink(Owner::Household(h), share, Door::Gate);
            w.demo.coin_out += out;
        }
        if !w.is_fork() { w.chronicle_about("people", format!("{name} left {from} for good{reason}."), vec![p], None); }
        after_loss(w, h);
    }
}
