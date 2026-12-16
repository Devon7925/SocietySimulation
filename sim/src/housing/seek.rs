//! The search for a roof, guests and their hosts, lodgers, and rooms by the night.
//!
//! A household that looks round weighs a handful of ways of being housed by its own arithmetic
//! (`value::option_worth`): staying as it is; a few units on offer, drawn from the list and from what it
//! remembers; its own empty dwellings; a room by the night; kin and friends who might take it in; a building for
//! sale it could buy; the street. It moves when something is enough better to be worth the bother. Each other
//! party decides for itself: a landlord whether to let to it (`tenancy::would_let`), a host whether to have it
//! (`would_host`), the law whether it may (`law::attempt`).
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
    /// Stay with another household (paying board, if they ask it).
    Guest { host: HouseholdId, board: f32 },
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
        Housing::Guest { host, .. } => {
            let board = w.households.get(host.ix()).and_then(|x| x.home.lodgers.iter().find(|(g, _)| *g == h)).map(|(_, b)| *b).unwrap_or(0.0);
            match w.home_unit_of(h) { Some(u) => value::guest_worth(w, h, u, people_under(w, h), board), None => 0.0 }
        }
        Housing::Nightly { unit } => option_worth(w, h, Some(unit), hh.members.len(), w.units[unit.ix()].ask),
        Housing::Rough => 0.0,
    }
}

/// What a roof of home quality `q` adds to a person's wellbeing a day against none, weighed by their own
/// preferences (`life::roof_slope`).
fn roof_flow(w: &World, m: PersonId, q: f32) -> f32 {
    let wt = crate::npu::weights(&w.persons[m.ix()].prefs);
    let g = crate::life::roof_slope(w, m, q);
    let v: f32 = (0..N_PARTS).map(|j| wt[j] * g[j]).sum();
    if v.is_finite() { v } else { 0.0 }
}

/// The home quality of `unit` with `people` sleeping in it (`housing::quality_of`).
fn quality_with(w: &World, unit: UnitId, people: usize) -> f32 {
    let u = &w.units[unit.ix()];
    let b = &w.buildings[u.building.ix()];
    if !b.standing { return 0.0; }
    quality_of(u.quality, b.condition, people as f32 / crate::codex::gen::planner::HOUSEHOLD)
}

/// Would `host` have `guest` under its roof, and for what board a day (0: as guests, for nothing)? The host's head
/// weighs what it does to everyone under the roof a day, each as they care for them (`decide::regard`: their own
/// household by their care for family, others by their care for the community and their liking): the guests'
/// roof against none, and the crowding of the house's own. Where that is a gain, they are taken in for nothing;
/// where it is a loss, only for board that makes it up, at what a coin is worth to the head (`npu::mv`); where it
/// is neither, or coin is worth nothing to them, not at all.
pub fn would_host(w: &World, host: HouseholdId, guest: HouseholdId) -> Option<f32> {
    if host == guest { return None; }
    let (Some(hh), Some(gh)) = (w.households.get(host.ix()), w.households.get(guest.ix())) else { return None };
    let Housing::Unit { unit } = hh.housing else { return None };
    let head = w.head_of(host)?;
    if gh.members.is_empty() { return None; }
    let staying = matches!(gh.housing, Housing::Guest { host: x, .. } if x == host);
    let now = people_under(w, host);
    let (before, after) = if staying { (now - gh.members.len(), now) } else { (now, now + gh.members.len()) };
    let (qb, qa) = (quality_with(w, unit, before), quality_with(w, unit, after));
    let present = |m: &&PersonId| w.persons[m.ix()].present;
    let own: f32 = hh.members.iter().filter(present).map(|m| crate::decide::regard(w, head, *m) * (roof_flow(w, *m, qa) - roof_flow(w, *m, qb))).sum();
    let theirs: f32 = gh.members.iter().filter(present).map(|m| crate::decide::regard(w, head, *m) * roof_flow(w, *m, qa)).sum();
    let net = own + theirs;
    if !net.is_finite() { return None; }
    if net > 0.0 { return Some(0.0); }
    let coin = crate::npu::mv(w, head, crate::npu::Kind::Coin, 0.0);
    if net < 0.0 && coin > 0.0 { Some(-net / coin) } else { None }
}

/// What staying under `host`'s roof for `board` a day is worth to the guests' head a day: each of them under that
/// roof against none, as the head cares for them, less the board at what a coin is worth to the head.
fn guest_gain(w: &World, guest: HouseholdId, host: HouseholdId, board: f32) -> f32 {
    let (Some(gh), Some(hh)) = (w.households.get(guest.ix()), w.households.get(host.ix())) else { return f32::NEG_INFINITY };
    let (Housing::Unit { unit }, Some(head)) = (hh.housing, w.head_of(guest)) else { return f32::NEG_INFINITY };
    let q = quality_with(w, unit, people_under(w, host) + gh.members.len());
    let gain: f32 = gh.members.iter().filter(|m| w.persons[m.ix()].present).map(|m| crate::decide::regard(w, head, *m) * roof_flow(w, *m, q)).sum();
    gain - board * crate::npu::mv(w, head, crate::npu::Kind::Coin, 0.0)
}

/// A household without a roof asks those it knows - its members' kin and friends - and goes to whichever would
/// have it whose roof is worth most to it over the board asked, if any is worth anything. Bounded by its members'
/// kin and friends.
fn seek_host(w: &mut World, h: HouseholdId) -> bool {
    let mut hosts: Vec<HouseholdId> = Vec::new();
    for &m in &w.households[h.ix()].members {
        let p = &w.persons[m.ix()];
        let kin = [p.mother, p.father, p.spouse].into_iter().flatten().chain(p.children.iter().copied());
        for o in kin.chain(p.friends.iter().map(|f| f.id)) {
            let Some(x) = w.persons.get(o.ix()).filter(|x| x.present) else { continue };
            if x.household != h && !hosts.contains(&x.household) { hosts.push(x.household); }
        }
    }
    // Nobody is taken in under a roof in a jurisdiction one of them is banished from.
    let banished = |w: &World, u: UnitId| w.members(h).iter().filter_map(|m| w.persons[m.ix()].legal.banished).any(|j| w.polity.within(w.jur_of_place(w.unit_place(u)), j));
    hosts.retain(|x| matches!(w.households[x.ix()].housing, Housing::Unit { unit } if !banished(w, unit)));
    let best = hosts.into_iter().filter_map(|x| { let b = would_host(w, x, h)?; let g = guest_gain(w, h, x, b); (g > 0.0).then_some((x, b, g)) }).max_by(|a, b| a.2.total_cmp(&b.2));
    let Some((host, board, _)) = best else { return false };
    if !take(w, h, HomeOption::Guest { host, board }) { return false; }
    let line = format!("We are staying with the household of {}.", w.head_of(host).map(|p| w.persons[p.ix()].name.clone()).unwrap_or_default());
    for m in w.members(h) { w.note(m, "home", line.clone()); }
    true
}

/// Each morning, every household staying with another: kept on as long as the hosts would still have them for
/// what they pay and they would still stay; otherwise they go (and look again).
fn guests_morning(w: &mut World) {
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        let Housing::Guest { host, .. } = w.households[h].housing else { continue };
        let board = w.households.get(host.ix()).and_then(|x| x.home.lodgers.iter().find(|(g, _)| *g == hid)).map(|(_, b)| *b).unwrap_or(0.0);
        let kept = would_host(w, host, hid).is_some_and(|b| b <= board + 1e-3) && guest_gain(w, hid, host, board) > 0.0;
        if !kept { sleep_rough(w, hid); }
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
        HomeOption::Guest { host, board } => {
            if would_host(w, host, h).is_none_or(|b| b > board + 1e-3) { return false; }
            if !take_in(w, host, h) { return false; }
            if board > 0.0 { w.households[host.ix()].home.lodgers.push((h, board)); }
            w.housing.tally.guests_taken += 1;
            true
        }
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

/// Morning: guests kept on or not; those without a roof look for one of their own, then to be taken in by kin or
/// friends (`seek_host`), and failing that set about raising one (`works::raise`). Walks households once.
pub(super) fn morning(w: &mut World) {
    guests_morning(w);
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        if w.households[h].members.is_empty() || !matches!(w.households[h].housing, Housing::Rough) { continue; }
        if !seek(w, hid) { seek_host(w, hid); }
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
