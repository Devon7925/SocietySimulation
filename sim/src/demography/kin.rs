//! Bookkeeping shared by deaths, marriages, leaving home and migration: who lives in which household, folding
//! one household into another, splitting one off, passing on what an emptied household held, who is kin to whom.
//! Every coin moves by `World::transfer`, every parcel by `housing::convey`, every share by `economy::set_owners`.
use crate::types::*;
use crate::{economy, housing};

/// Move one person to another household's roll. If they stood at the old home (and were not walking) they now
/// stand at the new one, if it has one.
pub(super) fn move_person(w: &mut World, p: PersonId, to: HouseholdId) {
    let from = w.persons[p.ix()].household;
    if from == to || to.ix() >= w.households.len() { return; }
    let (old_home, new_home) = (w.home_place_of(from), w.home_place_of(to));
    w.households[from.ix()].members.retain(|m| *m != p);
    if !w.households[to.ix()].members.contains(&p) { w.households[to.ix()].members.push(p); }
    w.persons[p.ix()].household = to;
    let per = &w.persons[p.ix()];
    if let (Some(old), Some(new)) = (old_home, new_home) {
        if per.present && per.loc == old && per.travel.is_none() { w.set_loc(p, new); }
    }
}

/// Bring a household's deposits home to its purse (as far as its banks will pay).
pub(super) fn withdraw_all(w: &mut World, h: HouseholdId) {
    let deposits = w.households[h.ix()].deposits.clone();
    for (bank, v) in deposits { if v > 0.0 { economy::withdraw(w, Owner::Household(h), bank, v); } }
}

/// Hand what a household owns - land and what stands on it, shares in firms, its stores - to others, in turn
/// (coin is the caller's). `to` empty: nothing moves.
pub(super) fn pass_holdings(w: &mut World, from: HouseholdId, to: &[Owner]) {
    if to.is_empty() { return; }
    let me = Owner::Household(from);
    let parcels = w.households[from.ix()].holdings.parcels.clone();
    for (i, pc) in parcels.into_iter().enumerate() { housing::convey(w, pc, to[i % to.len()], 0.0); }
    // Buildings it owns on land it does not.
    let buildings = w.households[from.ix()].holdings.buildings.clone();
    for (i, b) in buildings.into_iter().enumerate() { w.set_building_owner(b, to[i % to.len()]); }
    // Shares, divided among the heirs.
    let firms = w.households[from.ix()].firms.clone();
    for f in firms {
        let Some(firm) = w.firms.get(f.ix()) else { continue };
        let kind = firm.kind;
        let mut shares: Vec<(Owner, f32)> = Vec::new();
        for (o, s) in firm.shares.clone() {
            if o != me { shares.push((o, s)); continue; }
            for heir in to { shares.push((*heir, s / to.len() as f32)); }
        }
        // Folded: one heir's several pieces are one holding.
        let mut merged: Vec<(Owner, f32)> = Vec::new();
        for (o, s) in shares { match merged.iter_mut().find(|(x, _)| *x == o) { Some(e) => e.1 += s, None => merged.push((o, s)) } }
        economy::set_owners(w, f, kind, merged);
    }
    // Stores go to the first heir that is a household; a jurisdiction keeps no larder.
    if let Some(Owner::Household(heir)) = to.iter().copied().find(|o| matches!(o, Owner::Household(_))) {
        let stock: Vec<(usize, f32)> = w.households[from.ix()].stock.iter().enumerate().filter(|(_, q)| **q > 0.0).map(|(g, q)| (g, *q)).collect();
        for (g, q) in stock {
            let took = economy::take_stock(w, from, GoodId(g as u16), q);
            economy::give_stock(w, heir, GoodId(g as u16), took);
        }
    }
}

/// A household is left empty: those it put up must look elsewhere, and its roof is given up.
pub(super) fn close_up(w: &mut World, h: HouseholdId, why: &str) {
    let guests = w.households[h.ix()].home.guests.clone();
    for g in guests { housing::vacate(w, g, "the hosts are gone"); }
    housing::vacate(w, h, why);
    w.demo.leaving.retain(|l| l.household != h);
}

/// Fold one household into another: its people, its purse, deposits and stores, and whatever it owns. Its roof
/// is given up. No coin is made or lost.
pub(super) fn merge_households(w: &mut World, from: HouseholdId, into: HouseholdId) {
    if from == into || from.ix() >= w.households.len() || into.ix() >= w.households.len() { return; }
    for m in w.households[from.ix()].members.clone() { move_person(w, m, into); }
    withdraw_all(w, from);
    let money = w.households[from.ix()].money;
    w.transfer(Owner::Household(from), Owner::Household(into), money);
    pass_holdings(w, from, &[Owner::Household(into)]);
    close_up(w, from, "moved in with others");
}

/// A new household for these people, split off from the one the first of them lives in, taking `share` of its
/// purse. It starts with no roof: the caller has it look for one (`housing::seek`).
pub(super) fn split_off(w: &mut World, people: &[PersonId], surname: &str, share: f32) -> HouseholdId {
    let old = w.persons[people[0].ix()].household;
    let new = super::new_household(w, surname);
    let purse = w.households[old.ix()].money.max(0.0) * share.clamp(0.0, 1.0);
    w.transfer(Owner::Household(old), Owner::Household(new), purse);
    for p in people { move_person(w, *p, new); }
    new
}

/// How well housed a household is, for deciding who moves in with whom: 3 in a home of its own, 2 leasing,
/// 1 as guests or by the night, 0 on the street; then by its purse.
pub(super) fn housing_rank(w: &World, h: HouseholdId) -> (u8, f32) {
    let hh = &w.households[h.ix()];
    let tier = match hh.housing {
        Housing::Unit { unit } => if matches!(w.units.get(unit.ix()).map(|u| u.tenure), Some(Tenure::Held)) { 3 } else { 2 },
        Housing::Guest { .. } | Housing::Nightly { .. } => 1,
        Housing::Rough => 0,
    };
    (tier, hh.money)
}

/// Parents, children and brothers and sisters of `p` who live in town under another roof. Bounded by the family.
pub fn kin_elsewhere(w: &World, p: PersonId) -> u32 {
    let Some(me) = w.persons.get(p.ix()) else { return 0 };
    let elsewhere = |q: PersonId| w.persons.get(q.ix()).is_some_and(|x| x.present && x.household != me.household);
    let mut kin: Vec<PersonId> = Vec::new();
    for q in [me.mother, me.father].into_iter().flatten() {
        kin.push(q);
        if let Some(par) = w.persons.get(q.ix()) { kin.extend(par.children.iter().copied().filter(|s| *s != p)); }
    }
    kin.extend(me.children.iter().copied());
    kin.sort();
    kin.dedup();
    kin.into_iter().filter(|q| elsewhere(*q)).count() as u32
}

/// Is this adult living with a parent of theirs (under the parent's roof, as far as the roll shows)?
pub(super) fn with_parent(w: &World, p: PersonId) -> bool {
    let me = &w.persons[p.ix()];
    [me.mother, me.father].into_iter().flatten().any(|q| w.persons.get(q.ix()).is_some_and(|q| q.present && q.household == me.household))
}
