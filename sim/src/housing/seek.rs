//! The search for a roof, and rooms by the night.
//!
//! A household that looks round weighs a handful of ways of being housed by its own arithmetic
//! (`value::option_worth`): staying as it is; a few units on offer, drawn from the list and from what it
//! remembers; its own empty dwellings; a room by the night; a building for sale it could buy; the street. It moves
//! when something is enough better to be worth the bother. Each other party decides for itself: a landlord whether
//! to let to it (`tenancy::would_let`), the law whether it may (`law::attempt`). Being taken in by kin and friends,
//! for board or for nothing, is an agreement like any other (`agree::seek_host`).
use super::value::{self, option_worth, people_under, shelter_worth};
use super::*;
use crate::law;
use crate::statute::{Act, Action};

/// A way of being housed, as a household weighs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HomeOption {
    /// As they are.
    Stay,
    /// Lease a unit on offer at its asking rent.
    Lease { unit: UnitId, rent: f32 },
    /// Live in a dwelling of their own that stands empty.
    Own { unit: UnitId },
    /// Take a room for tonight.
    Room { unit: UnitId, price: f32 },
    /// Buy a parcel with a dwelling on it and live in one of its units.
    Buy { parcel: ParcelId, unit: UnitId, price: f32 },
    Rough,
}

/// What the way a household is housed now is worth to it a day (see `value::option_worth`).
pub(super) fn current_worth(w: &World, h: HouseholdId) -> f32 {
    let hh = &w.households[h.ix()];
    match hh.housing {
        Housing::Unit { unit } => {
            // (A home of one's own wears whether they live in it or not: its upkeep is no cost of living there.)
            let cost = match w.units[unit.ix()].tenure { Tenure::Lease { rent, .. } => rent, _ => 0.0 };
            option_worth(w, h, Some(unit), people_under(w, h), cost)
        }
        // (What staying is worth to guests, board and all, is the agreement's: `agree::seek_host`.)
        Housing::Guest { .. } => 0.0,
        Housing::Nightly { unit } => option_worth(w, h, Some(unit), hh.members.len(), w.units[unit.ix()].ask),
        Housing::Rough => 0.0,
    }
}

/// May the household's head make its home at this place, as the law has it? (They decide to obey or not.)
fn may_dwell(w: &mut World, h: HouseholdId, unit: UnitId) -> bool {
    let Some(head) = w.head_of(h) else { return true };
    let mut act = Act::new(Action::Dwell, w.unit_place(unit), shelter_worth(w, h));
    act.unit = Some(unit);
    act.building = Some(w.units[unit.ix()].building);
    law::attempt(w, head, &act).proceeds()
}

/// Try to take up an option; true if it was done. Every other party consents or not.
pub(super) fn take(w: &mut World, h: HouseholdId, o: HomeOption) -> bool {
    match o {
        HomeOption::Stay => false,
        HomeOption::Rough => { sleep_rough(w, h); true }
        HomeOption::Own { unit } => may_dwell(w, h, unit) && {
            if w.units[unit.ix()].tenure == Tenure::Vacant { w.units[unit.ix()].tenure = Tenure::Held; }
            move_in(w, h, unit, None)
        },
        HomeOption::Lease { unit, rent } => {
            if !tenancy::would_let(w, unit, h, rent) || !may_dwell(w, h, unit) { return false; }
            let ok = move_in(w, h, unit, Some(rent));
            if ok { tenancy::let_done(w, unit); }
            ok
        }
        HomeOption::Room { unit, .. } => take_room(w, h, unit),
        HomeOption::Buy { parcel, unit, price } => buy_home(w, h, parcel, unit, price),
    }
}

/// Buy a parcel to live on it: borrowing what the purse lacks where a lender will lend on the building.
fn buy_home(w: &mut World, h: HouseholdId, parcel: ParcelId, unit: UnitId, price: f32) -> bool {
    let me = Owner::Household(h);
    let Some(head) = w.head_of(h) else { return false };
    let b = w.units[unit.ix()].building;
    let mut act = Act::new(Action::OwnProperty, w.unit_place(unit), price);
    act.parcel = Some(parcel);
    act.building = Some(b);
    act.units_owned = units_owned(w, me) + w.buildings[b.ix()].units.len() as u32;
    if !law::attempt(w, head, &act).proceeds() { return false; }
    let short = price - w.households[h.ix()].money;
    if short > 0.0 {
        let Some((lender, rate)) = crate::economy::loan_offer(w, me, short, Some(b)) else { return false };
        let weekly = short * (rate * DAYS_PER_WEEK as f32 + 1.0 / (value::horizon_days(w, h) / DAYS_PER_WEEK as f32).max(1.0));
        if crate::economy::lend(w, lender, me, short, rate, weekly, Some(b)).is_none() { return false; }
    }
    let seller = w.parcels[parcel.ix()].owner;
    if !convey(w, parcel, me, price) { return false; }
    w.housing.tally.sales += 1;
    if let Some(s) = w.answerable(seller) { w.note(s, "money", format!("Sold {} for {price:.0}.", w.place(w.unit_place(unit)).name)); }
    if w.units[unit.ix()].tenure == Tenure::Vacant { w.units[unit.ix()].tenure = Tenure::Held; }
    move_in(w, h, unit, None)
}

/// A household with no roof moves into a dwelling of its own standing empty, if it has one. (Leasing, renting a
/// room, buying, lodging with others and moving house are decisions of the housing market, not yet rebuilt on
/// `npu`: inert until its step.) True if it moved.
pub(super) fn seek(w: &mut World, h: HouseholdId) -> bool {
    if h.ix() >= w.households.len() || w.members(h).is_empty() || !matches!(w.households[h.ix()].housing, Housing::Rough) { return false; }
    w.households[h.ix()].home.looked_day = w.day();
    let banished = |w: &World, u: UnitId| w.members(h).iter().filter_map(|m| w.persons[m.ix()].legal.banished).any(|j| w.polity.within(w.jur_of_place(w.unit_place(u)), j));
    let own: Vec<UnitId> = w.households[h.ix()].holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing)
        .flat_map(|b| b.units.iter().copied()).filter(|u| w.units[u.ix()].kind == UnitKind::Dwelling && matches!(w.units[u.ix()].tenure, Tenure::Vacant | Tenure::Held) && occupant(w, *u).is_none()).collect();
    for u in own {
        if banished(w, u) || !take(w, h, HomeOption::Own { unit: u }) { continue; }
        let line = format!("We have made our home at {}, which is ours.", w.place(w.unit_place(u)).name);
        for m in w.members(h) { w.note(m, "home", line.clone()); }
        return true;
    }
    false
}

/// Morning: those without a roof look for one of their own, then to be taken in by kin or friends
/// (`agree::seek_host`), and failing that set about raising one (`works::raise`). Walks households once.
pub(super) fn morning(w: &mut World) {
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        if w.households[h].members.is_empty() || !matches!(w.households[h].housing, Housing::Rough) { continue; }
        if !seek(w, hid) { crate::agree::seek_host(w, hid); }
        if matches!(w.households[h].housing, Housing::Rough) { super::works::raise(w, hid); }
    }
}

/// A household takes a room for tonight (see `housing::take_room`).
pub(super) fn take_room(w: &mut World, h: HouseholdId, unit: UnitId) -> bool {
    let (Some(u), true) = (w.get_unit(unit), h.ix() < w.households.len()) else { return false };
    if u.kind != UnitKind::Room || u.tenure != Tenure::Nightly || w.housing.rooms_taken.iter().any(|(r, _)| *r == unit) { return false; }
    let b = u.building;
    if !w.buildings[b.ix()].standing || crate::public::overrun(w, w.buildings[b.ix()].place) { return false; }
    let price = u.ask;
    let place = w.buildings[b.ix()].place;
    if let Some(head) = w.head_of(h) {
        let mut act = Act::new(Action::Lodge, place, shelter_worth(w, h));
        act.unit = Some(unit);
        act.building = Some(b);
        act.price = price;
        if !law::attempt(w, head, &act).proceeds() { return false; }
    }
    // The night is the keeper's to sell: a firm running the lodging sells it as its service; an owner letting rooms
    // of their own takes the asking price as rent.
    let firms = w.buildings[b.ix()].firms.clone();
    let mut had = false;
    let mut sold_by_firm = false;
    for f in firms {
        let Some(good) = lodging_service(w, f, b) else { continue };
        sold_by_firm = true;
        if let Some(head) = w.head_of(h) { if crate::economy::buy_service(w, head, f, good) { had = true; break; } }
    }
    if !sold_by_firm {
        let owner = w.buildings[b.ix()].owner;
        if w.households[h.ix()].money + 1e-3 < price { return false; }
        had = tenancy::pay_owner(w, Owner::Household(h), owner, price) + 1e-3 >= price;
    }
    if !had { return false; }
    vacate(w, h, "took a room");
    w.housing.rooms_taken.push((unit, h));
    w.households[h.ix()].housing = Housing::Nightly { unit };
    w.housing.tally.rooms_let += 1;
    true
}

/// The service good a firm sells at a lodging it runs, if it runs one there.
fn lodging_service(w: &World, f: FirmId, b: BuildingId) -> Option<GoodId> {
    let firm = w.firms.get(f.ix())?;
    firm.lines.iter().filter(|l| l.site == b).find_map(|l| w.codex.recipes.get(l.recipe.ix())?.outputs.iter().map(|(g, _)| *g).find(|g| w.codex.good(*g).class == crate::codex::GoodClass::Service))
}
