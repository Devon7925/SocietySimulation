//! The search for a roof, guests and their hosts, lodgers, and rooms by the night.
//!
//! A household that looks round weighs a handful of ways of being housed by its own arithmetic
//! (`value::option_worth`): staying as it is; a few units on offer, drawn from the list and from what it
//! remembers; its own empty dwellings; a room by the night; kin and friends who might take it in; a building for
//! sale it could buy; the street. It moves when something is enough better to be worth the bother. Each other
//! party decides for itself: a landlord whether to let to it (`tenancy::would_let`), a host whether to have it
//! (`would_host`), the law whether it may (`law::attempt`).
use super::value::{self, option_worth, people_under, quality_for, shelter_worth};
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

/// Units on offer a household draws when it looks round, besides the few it remembers.
const DRAWS: usize = 5;
/// Units it remembers.
const MEMORY: usize = 4;
/// Households it asks to take it in, at most.
const ASK_HOSTS: usize = 6;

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

/// What keeping a dwelling of one's own costs a day: its share of the building's upkeep (weighed in buying one).
fn own_cost(w: &World, unit: UnitId) -> f32 {
    let b = w.units[unit.ix()].building;
    upkeep_cost(w, b).coins / w.buildings[b.ix()].units.len().max(1) as f32
}

/// Would `host` have `guest` under its roof, and for what board a day (0: as guests, for nothing)? Hosts weigh
/// what the guests would gain by it, as far as they care for them (`decide::regard`, the warmest tie between the
/// host's head and any of the guests), against what crowding their own home costs them, and grow wearier the
/// longer it has been. Those they will not keep for nothing they may keep as lodgers, for board that more than
/// makes up the crowding, if the room will bear it. None: not at all.
pub fn would_host(w: &World, host: HouseholdId, guest: HouseholdId) -> Option<f32> {
    if host == guest { return None; }
    let (Some(hh), Some(gh)) = (w.households.get(host.ix()), w.households.get(guest.ix())) else { return None };
    let Housing::Unit { unit } = hh.housing else { return None };
    let head = w.head_of(host)?;
    if gh.members.is_empty() { return None; }
    let staying = matches!(gh.housing, Housing::Guest { host: x, .. } if x == host);
    let since = match gh.housing { Housing::Guest { host: x, since } if x == host => (w.day() - since).max(0) as f32, _ => 0.0 };
    let regard = gh.members.iter().map(|m| crate::decide::regard(w, head, *m)).fold(0.0f32, f32::max);
    let now = people_under(w, host);
    let (before, after) = if staying { (now - gh.members.len(), now) } else { (now, now + gh.members.len()) };
    let worth = shelter_worth(w, host);
    let burden = worth * (quality_for(w, unit, before) - quality_for(w, unit, after)).max(0.0) + worth * value::GUEST_BOTHER * gh.members.len() as f32;
    let their_gain = shelter_worth(w, guest) * quality_for(w, unit, after) * value::UNDER_ANOTHERS_ROOF;
    let weariness = 1.0 + since / 14.0;
    if regard * their_gain >= (burden + 0.02 * w.day_wage()) * weariness { return Some(0.0); }
    // As lodgers: only where there is room, and for board worth the trouble.
    if after as f32 / 4.0 > 2.0 { return None; }
    Some((burden * 1.3).max(0.1 * w.day_wage()))
}

/// The households a household would think to ask: those of its members' kin and closest friends. Short.
fn hosts_to_ask(w: &World, h: HouseholdId) -> Vec<HouseholdId> {
    let mut out: Vec<HouseholdId> = Vec::new();
    let add = |o: HouseholdId, out: &mut Vec<HouseholdId>| { if o != h && !out.contains(&o) && out.len() < ASK_HOSTS * 2 { out.push(o); } };
    for m in &w.households[h.ix()].members {
        let p = &w.persons[m.ix()];
        if !p.present { continue; }
        for k in [p.spouse, p.mother, p.father].into_iter().flatten().chain(p.children.iter().copied()) {
            if let Some(x) = w.persons.get(k.ix()).filter(|x| x.present) { add(x.household, &mut out); }
        }
        let mut friends: Vec<&Friend> = p.friends.iter().collect();
        friends.sort_by(|a, b| b.affinity.total_cmp(&a.affinity).then(a.id.cmp(&b.id)));
        for f in friends.into_iter().take(3) { if let Some(x) = w.persons.get(f.id.ix()).filter(|x| x.present) { add(x.household, &mut out); } }
    }
    out.retain(|o| matches!(w.households[o.ix()].housing, Housing::Unit { .. }));
    out.truncate(ASK_HOSTS);
    out
}

/// Gather the ways of being housed a household would weigh, each with what it is worth to it.
fn options(w: &mut World, h: HouseholdId) -> Vec<(HomeOption, f32)> {
    let mut out = vec![(HomeOption::Stay, current_worth(w, h)), (HomeOption::Rough, 0.0)];
    let members = w.households[h.ix()].members.len();
    // A handful of units on offer: some it remembers, some drawn fresh.
    let mut seen: Vec<UnitId> = w.households[h.ix()].home.known.clone();
    for _ in 0..DRAWS {
        if w.housing.to_let.is_empty() { break; }
        let u = w.housing.to_let[w.rng.index(w.housing.to_let.len())];
        if !seen.contains(&u) { seen.push(u); }
    }
    let current = match w.households[h.ix()].housing { Housing::Unit { unit } => Some(unit), _ => None };
    let mut remembered: Vec<(f32, UnitId)> = Vec::new();
    for u in seen {
        let Some(unit) = w.units.get(u.ix()) else { continue };
        if unit.tenure != Tenure::Vacant || unit.kind != UnitKind::Dwelling || Some(u) == current || !w.buildings[unit.building.ix()].standing { continue; }
        let o = if w.unit_owner(u) == Owner::Household(h) { HomeOption::Own { unit: u } } else { HomeOption::Lease { unit: u, rent: tenancy::ask_of(w, u, h) } };
        let cost = match o { HomeOption::Own { .. } => 0.0, HomeOption::Lease { rent, .. } => rent, _ => unit.ask };
        let worth = option_worth(w, h, Some(u), members, cost);
        if let HomeOption::Lease { .. } = o { if worth > out[0].1 { tenancy::note_looker(w, u); } }
        remembered.push((worth, u));
        out.push((o, worth));
    }
    remembered.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    w.households[h.ix()].home.known = remembered.iter().take(MEMORY).map(|(_, u)| *u).collect();
    // Dwellings of its own standing empty.
    let own: Vec<UnitId> = w.households[h.ix()].holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing)
        .flat_map(|b| b.units.iter().copied()).filter(|u| w.units[u.ix()].kind == UnitKind::Dwelling && matches!(w.units[u.ix()].tenure, Tenure::Vacant | Tenure::Held) && occupant(w, *u).is_none()).take(3).collect();
    for u in own { out.push((HomeOption::Own { unit: u }, option_worth(w, h, Some(u), members, 0.0))); }
    // A room for the night or two, for those with no lasting roof: a single night is not worth giving one up for.
    let housed = matches!(w.households[h.ix()].housing, Housing::Unit { .. } | Housing::Guest { .. });
    for _ in 0..if housed { 0 } else { 2 } {
        if w.housing.rooms.is_empty() { break; }
        let u = w.housing.rooms[w.rng.index(w.housing.rooms.len())];
        if w.units[u.ix()].tenure != Tenure::Nightly || w.housing.rooms_taken.iter().any(|(r, _)| *r == u) { continue; }
        let price = w.units[u.ix()].ask;
        out.push((HomeOption::Room { unit: u, price }, option_worth(w, h, Some(u), members, price)));
    }
    // Kin and friends who might take them in.
    let current_host = match w.households[h.ix()].housing { Housing::Guest { host, .. } => Some(host), _ => None };
    for host in hosts_to_ask(w, h) {
        if Some(host) == current_host { continue; }
        let Some(board) = would_host(w, host, h) else { continue };
        let Some(unit) = w.home_unit_of(host) else { continue };
        let worth = value::guest_worth(w, h, unit, people_under(w, host) + members, board);
        out.push((HomeOption::Guest { host, board }, worth));
    }
    // Something to buy, for those who could pay or borrow for it.
    for _ in 0..2 {
        if w.housing.for_sale.is_empty() { break; }
        let p = w.housing.for_sale[w.rng.index(w.housing.for_sale.len())];
        let Some(price) = w.parcels[p.ix()].ext.ask else { continue };
        let Some(b) = w.parcels[p.ix()].building else { continue };
        if w.parcels[p.ix()].owner == Owner::Household(h) { continue; }
        let Some(u) = w.buildings[b.ix()].units.iter().copied().find(|u| w.units[u.ix()].kind == UnitKind::Dwelling && occupant(w, *u).is_none()) else { continue };
        let purse = w.households[h.ix()].money;
        if purse < price && crate::economy::loan_offer(w, Owner::Household(h), price - purse, Some(b)).is_none() { continue; }
        // A price paid now is weighed against the days to come; the other units would let.
        let others = (w.buildings[b.ix()].units.len() - 1) as f32 * tenancy::anchor_of(w, b);
        let per_day = price / value::horizon_days(w, h) + own_cost(w, u) - others;
        out.push((HomeOption::Buy { parcel: p, unit: u, price }, option_worth(w, h, Some(u), members, per_day)));
    }
    out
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

/// The household looks round (see the module comment). True if it moved.
pub(super) fn seek(w: &mut World, h: HouseholdId) -> bool {
    if h.ix() >= w.households.len() || w.members(h).is_empty() { return false; }
    w.households[h.ix()].home.looked_day = w.day();
    let mut opts = options(w, h);
    // One banished from a jurisdiction may make no home within it (`demography::banish`).
    let barred = |w: &World, u: UnitId| w.members(h).iter().filter_map(|m| w.persons[m.ix()].legal.banished).any(|j| w.polity.within(w.jur_of_place(w.unit_place(u)), j));
    opts.retain(|(o, _)| match *o {
        HomeOption::Lease { unit, .. } | HomeOption::Own { unit } | HomeOption::Room { unit, .. } | HomeOption::Buy { unit, .. } => !barred(w, unit),
        HomeOption::Guest { host, .. } => w.home_unit_of(host).is_none_or(|u| !barred(w, u)),
        _ => true,
    });
    let stay = opts[0].1;
    let housed = matches!(w.households[h.ix()].housing, Housing::Unit { .. } | Housing::Guest { .. });
    let worth = shelter_worth(w, h);
    // Moving is worth it only if the gain, over the days they look to, outweighs the bother.
    let bar = if housed { (value::MOVE_BOTHER_DAYS * worth / value::horizon_days(w, h)).max(0.05 * worth) } else { 0.0 };
    opts.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (o, v) in opts {
        if o == HomeOption::Stay { return false; }
        if v <= stay + bar { return false; }
        // Leaving a roof for the street is only for those whose roof costs more than it is worth to them.
        if take(w, h, o) {
            let name = w.households[h.ix()].name.clone();
            let line = match o {
                HomeOption::Lease { unit, rent } => format!("We have taken a home at {} for {rent:.1} a day.", w.place(w.unit_place(unit)).name),
                HomeOption::Own { unit } | HomeOption::Buy { unit, .. } => format!("We have made our home at {}, which is ours.", w.place(w.unit_place(unit)).name),
                HomeOption::Room { unit, price } => format!("We took a room at {} for the night ({price:.1}).", w.place(w.unit_place(unit)).name),
                HomeOption::Guest { host, board } => format!("We are staying with the {} household{}.", w.households[host.ix()].name, if board > 0.0 { format!(" for {board:.1} a day") } else { String::new() }),
                HomeOption::Rough | HomeOption::Stay => "We have nowhere to sleep but the street.".to_string(),
            };
            let _ = name;
            if !matches!(o, HomeOption::Room { .. }) { for m in w.members(h) { w.note(m, "home", line.clone()); } }
            return true;
        }
    }
    false
}

/// Morning: those without a roof look for one; of the rest, each looks round about once a fortnight (by turns, so
/// that the work is spread). Walks households once; the looking itself is over short lists.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        let hh = &w.households[h];
        if hh.members.is_empty() { continue; }
        let roofless = matches!(hh.housing, Housing::Rough);
        let turn = (h as i32 + day).rem_euclid(14) == 0;
        if roofless || turn { seek(w, hid); }
        // Still with no lasting roof: they set about raising one of their own.
        if matches!(w.households[h].housing, Housing::Rough | Housing::Nightly { .. }) { super::works::raise(w, hid); }
    }
}

/// Morning: hosts weigh their guests. Those they would no longer keep for nothing they ask board of, if there is
/// room; those they would not keep at all, and lodgers far behind with their board, they put out. Bounded by the
/// guests there are.
pub(super) fn hosts_review(w: &mut World) {
    for h in 0..w.households.len() {
        if w.households[h].home.guests.is_empty() { continue; }
        let host = HouseholdId(h as u32);
        let guests = w.households[h].home.guests.clone();
        for g in guests {
            let lodger = w.households[h].home.lodgers.iter().find(|(x, _)| *x == g).map(|(_, b)| *b);
            let out = match (lodger, would_host(w, host, g)) {
                (Some(board), _) => w.households[g.ix()].home.owing > 3.0 * board || w.head_of(host).is_none(),
                (None, Some(0.0)) => false,
                (None, Some(board)) => { w.households[h].home.lodgers.push((g, board)); false }
                (None, None) => true,
            };
            if out {
                vacate(w, g, "put out");
                w.housing.tally.guests_put_out += 1;
                let name = w.households[h].name.clone();
                for m in w.members(g) { w.note(m, "home", format!("The {name} household could keep us no longer.")); }
            }
        }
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
