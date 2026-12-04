//! Letting: what owners ask, how they learn it, rent day, arrears and eviction.
//!
//! Each owner reckons what a unit ought to earn (its `anchor`: its share of what the building and land are worth,
//! at the owner's own rate of return, plus upkeep) and asks a multiple of that (`Landlord::level`). A unit that
//! stands empty is marked down day by day. Once a week each landlord looks at what it took in (for each household
//! renting in the town, so that a market growing or shrinking moves nobody): if that rose after
//! its last change it goes on the same way, if it fell it turns back. Nothing here looks at how many units the
//! owner holds or what anyone else charges: an owner with most of a district's units who finds that raising its
//! rents raises its takings goes on raising them.
use super::*;
use crate::law;
use crate::statute::Priced;

/// The owner's book for a unit, grown as units are added.
pub(super) fn book_mut(w: &mut World, unit: UnitId) -> &mut UnitBook {
    let n = w.units.len().max(unit.ix() + 1);
    if w.housing.book.len() < n { w.housing.book.resize(n, UnitBook::default()); }
    &mut w.housing.book[unit.ix()]
}
pub(super) fn book(w: &World, unit: UnitId) -> UnitBook { w.housing.book.get(unit.ix()).copied().unwrap_or_default() }

/// What rate of return a year an owner wants on what it has in a building: households by their patience, firms
/// as a trade, the state only its upkeep and a little over.
pub(super) fn owner_rate(w: &World, o: Owner) -> f32 {
    match o {
        Owner::Household(h) => { let patience = w.head_of(h).map(|p| w.person(p).prefs[Pref::Patience]).unwrap_or(0.5); 0.04 + 0.1 * (1.0 - patience) }
        Owner::Firm(_) => 0.12,
        Owner::State(_) => 0.03,
        Owner::None => 0.1,
    }
}

/// What the owner reckons a unit of this building ought to earn a day (see the module comment).
pub(super) fn anchor_of(w: &World, b: BuildingId) -> f32 {
    let bd = &w.buildings[b.ix()];
    let t = w.codex.building(bd.kind);
    let n = bd.units.len().max(1) as f32;
    let full = build_cost(w, bd.kind, bd.rect.area() as f32 * bd.storeys as f32).coins;
    let land = w.parcels.get(bd.parcel.ix()).map(|p| p.land_value).unwrap_or(0.0);
    let worth = full * (0.3 + 0.7 * bd.condition.clamp(0.0, 1.0)) + land;
    let per_year = worth * (owner_rate(w, bd.owner) + t.upkeep);
    // A room let by the night turns over and stands empty some nights: its keeper asks more a night.
    let nightly = if t.class == crate::codex::BuildingClass::Lodging { 1.6 } else { 1.0 };
    (per_year / DAYS_PER_YEAR as f32 / n * nightly).max(0.05)
}

/// The owner reckons its units afresh (after a sale, a building finished, a repair).
pub(super) fn anchor_building(w: &mut World, b: BuildingId) {
    let a = anchor_of(w, b);
    let units = w.buildings[b.ix()].units.clone();
    for u in units { book_mut(w, u).anchor = a; }
}

/// The landlord record of an owner, made if it has none.
fn landlord_ix(w: &mut World, o: Owner) -> usize {
    if let Some(i) = w.housing.landlords.iter().position(|l| l.owner == o) { return i; }
    w.housing.landlords.push(Landlord { owner: o, level: 1.0, step: 0.04, earned: 0.0, last: 0.0 });
    w.housing.landlords.len() - 1
}
pub(super) fn level_of(w: &World, o: Owner) -> f32 { w.housing.landlords.iter().find(|l| l.owner == o).map(|l| l.level).unwrap_or(1.0) }

/// What the owner asks for a unit just now: anchor times its level, less its markdown for standing empty.
pub(super) fn ask_now(w: &World, unit: UnitId) -> f32 {
    anchor(w, unit) * level_of(w, w.unit_owner(unit)) * (1.0 - book(w, unit).cut)
}

/// What the owner asks of household `h` for a unit on offer: its asking rent, except that a household already
/// renting from the same owner is not given the markdown meant to fill an empty unit (moving it would only empty
/// the one it pays full rent for).
pub(super) fn ask_of(w: &World, unit: UnitId, h: HouseholdId) -> f32 {
    let ask = w.units[unit.ix()].ask;
    let Housing::Unit { unit: cur } = w.households[h.ix()].housing else { return ask };
    let (owner, tenant) = (w.unit_owner(cur), Owner::Household(h));
    let renting = matches!(w.units[cur.ix()].tenure, Tenure::Lease { tenant: t, .. } if t == tenant);
    if renting && owner == w.unit_owner(unit) && owner != tenant { ask.max(anchor(w, unit) * level_of(w, owner)) } else { ask }
}

/// Keep the book as long as the units, anchoring units never reckoned. Cheap when nothing is new.
pub(super) fn sync_book(w: &mut World) {
    let day = w.day();
    if w.housing.book.len() < w.units.len() {
        let old = w.housing.book.len();
        w.housing.book.resize(w.units.len(), UnitBook::default());
        for u in old..w.units.len() { w.housing.book[u].vacant_since = day; }
    }
    // Units never reckoned (new, or their book grown by another door). Walks the book once.
    let mut seen: Vec<BuildingId> = Vec::new();
    for u in 0..w.units.len() {
        if w.housing.book[u].anchor > 0.0 { continue; }
        let b = w.units[u].building;
        if seen.last() != Some(&b) { seen.push(b); }
    }
    for b in seen { if w.buildings[b.ix()].standing { anchor_building(w, b); } }
}

/// What the owner reckons a unit ought to earn a day (its book, or reckoned now).
pub(super) fn anchor(w: &World, unit: UnitId) -> f32 {
    let a = book(w, unit).anchor;
    if a > 0.0 { a } else { anchor_of(w, w.units[unit.ix()].building) }
}

/// The furthest an owner marks down a unit for standing empty.
const MAX_CUT: f32 = 0.3;

/// Owners offer what stands empty: a dwelling held by an owner who does not live in it goes on the list to let,
/// rooms of a lodging are let by the night; and every unit on offer is asked for afresh, marked down for each day
/// it has stood empty. Walks the list of units on offer daily, and all buildings weekly (`refresh_offers`).
pub(super) fn offer_empty(w: &mut World) {
    let day = w.day();
    let list = std::mem::take(&mut w.housing.to_let);
    let mut keep = Vec::with_capacity(list.len());
    let mut seen = vec![false; w.units.len()];
    for u in list {
        let Some(unit) = w.units.get(u.ix()) else { continue };
        if seen[u.ix()] || unit.tenure != Tenure::Vacant || !w.buildings[unit.building.ix()].standing { continue; }
        seen[u.ix()] = true;
        let days = (day - book(w, u).vacant_since).max(0) as f32;
        // At most by MAX_CUT: an empty unit costs its owner little more than its upkeep, and one let far below what
        // the owner asks only drags its other rents down (the asking level is what the owner learns; see `weekly`).
        book_mut(w, u).cut = (0.012 * days).min(MAX_CUT);
        let ask = ask_now(w, u);
        w.units[u.ix()].ask = ask;
        keep.push(u);
    }
    w.housing.to_let = keep;
}

/// Weekly, over all buildings: owners put units they do not use on the market, lodgings' rooms are let by the
/// night, and the list of rooms is made afresh. Walks buildings and their units once.
pub(super) fn refresh_offers(w: &mut World) {
    let day = w.day();
    w.housing.rooms.clear();
    let mut listed = vec![false; w.units.len()];
    for u in &w.housing.to_let { if let Some(x) = listed.get_mut(u.ix()) { *x = true; } }
    for b in 0..w.buildings.len() {
        if !w.buildings[b].standing { continue; }
        let class = w.codex.building(w.buildings[b].kind).class;
        let owner = w.buildings[b].owner;
        let has_firm = !w.buildings[b].firms.is_empty();
        for k in 0..w.buildings[b].units.len() {
            let u = w.buildings[b].units[k];
            match (class, w.units[u.ix()].tenure) {
                (crate::codex::BuildingClass::Dwelling, Tenure::Held) if occupant(w, u).is_none() && owner != Owner::None => {
                    w.units[u.ix()].tenure = Tenure::Vacant;
                    let bk = book_mut(w, u);
                    bk.vacant_since = day;
                    bk.cut = 0.0;
                    if !listed[u.ix()] { listed[u.ix()] = true; w.housing.to_let.push(u); }
                    landlord_ix(w, owner);
                }
                (crate::codex::BuildingClass::Dwelling, Tenure::Vacant) if owner != Owner::None => {
                    if !listed[u.ix()] { listed[u.ix()] = true; w.housing.to_let.push(u); }
                }
                (crate::codex::BuildingClass::Lodging, Tenure::Held | Tenure::Vacant) if owner != Owner::None && !has_firm => {
                    w.units[u.ix()].tenure = Tenure::Nightly;
                    landlord_ix(w, owner);
                }
                _ => {}
            }
            if w.units[u.ix()].tenure == Tenure::Nightly {
                w.housing.rooms.push(u);
                let ask = ask_now(w, u);
                if !has_firm { w.units[u.ix()].ask = ask; }
            }
        }
    }
}

/// Weekly: each landlord looks at what it took in and keeps or turns its course; sitting tenants' rents are
/// brought toward what is now asked (by a tenth at most), and the tenants weigh that at their next look round.
pub(super) fn weekly(w: &mut World) {
    refresh_offers(w);
    // What each took in is weighed against how many households rent in the town: a market that grows or shrinks
    // (a town settling after its founding, renters buying homes of their own, leaving) moves everyone's takings
    // alike and says nothing about one's own asking. Walks units once.
    let renting = w.units.iter().filter(|u| matches!(u.tenure, Tenure::Lease { tenant: Owner::Household(_), .. })).count().max(1) as f32;
    for l in w.housing.landlords.iter_mut() {
        l.earned /= renting;
        if matches!(l.owner, Owner::State(_)) { l.last = l.earned; l.earned = 0.0; continue; }
        if l.last > 0.0 || l.earned > 0.0 {
            if l.earned < l.last * 0.97 { l.step = -l.step * 0.8; } else if l.earned > l.last * 1.03 { l.step = (l.step * 1.1).clamp(-0.08, 0.08); }
            if l.step.abs() < 0.01 { l.step = 0.01f32.copysign(l.step); }
            l.level = (l.level * (1.0 + l.step)).clamp(0.2, 8.0);
        }
        l.last = l.earned;
        l.earned = 0.0;
    }
    // Sitting rents follow the asking rent, a step at a time. Walks units once.
    for u in 0..w.units.len() {
        let Tenure::Lease { tenant: Owner::Household(_), rent, since, arrears } = w.units[u].tenure else { continue };
        let uid = UnitId(u as u32);
        if !w.buildings[w.units[u].building.ix()].standing { continue; }
        let target = anchor(w, uid) * level_of(w, w.unit_owner(uid));
        let new = rent + (target - rent).clamp(-0.1 * rent, 0.1 * rent);
        if let Tenure::Lease { tenant, .. } = w.units[u].tenure { w.units[u].tenure = Tenure::Lease { tenant, rent: new, since, arrears }; }
        w.units[u].ask = target;
    }
}

/// Pay what is owed for a roof from one purse to its owner by the proper door: to a household's head as rent
/// (`law::pay_income`), into a firm's till, into a treasury (`law::treasury_collect`). Returns what moved.
pub(super) fn pay_owner(w: &mut World, from: Owner, to: Owner, amount: f32) -> f32 {
    if amount <= 0.0 { return 0.0; }
    let paid = match to {
        Owner::Household(o) => match w.head_of(o) { Some(head) => law::pay_income(w, from, head, amount, IncomeKind::Rent), None => w.transfer(from, to, amount) },
        Owner::Firm(f) => { let p = w.transfer(from, to, amount); if let Some(x) = w.firms.get_mut(f.ix()) { x.today.revenue += p; } p }
        Owner::State(j) => law::treasury_collect(w, j, from, amount, None),
        Owner::None => 0.0,
    };
    if let Owner::Firm(f) = from { if let Some(x) = w.firms.get_mut(f.ix()) { x.today.rent += paid; } }
    paid
}

/// The day's close: every lease's rent falls due (within the law's bounds, less any subsidy the treasury pays the
/// landlord), and what the tenant cannot pay is added to its arrears; arrears are paid off when there is coin.
/// Lodgers pay their board. Walks units once and the households that keep lodgers.
pub(super) fn collect_rents(w: &mut World) {
    for u in 0..w.units.len() {
        let Tenure::Lease { tenant, rent, since, arrears } = w.units[u].tenure else { continue };
        let uid = UnitId(u as u32);
        let b = w.units[u].building;
        if !w.buildings[b.ix()].standing { continue; }
        let owner = w.buildings[b.ix()].owner;
        if owner == tenant || owner == Owner::None { continue; }
        let place = w.buildings[b.ix()].place;
        let payer = match tenant { Owner::Household(h) => w.head_of(h), Owner::Firm(f) => w.firms.get(f.ix()).and_then(|x| x.manager), _ => None };
        let mut due = rent;
        if let Some(p) = payer {
            if let Some(bd) = law::price_bounds(w, Priced::Rent, p, rent, place) {
                if rent > bd.max {
                    // Over what the law allows: the landlord takes the lawful sum, unless they choose to defy it.
                    let lord = w.answerable(owner);
                    let defied = lord.is_some_and(|l| law::price_breach(w, l, &bd, Priced::Rent, rent, rent - bd.max, place).proceeds());
                    if !defied { due = bd.max.max(0.0); }
                } else if rent < bd.min { due = bd.min; }
            }
        }
        let sub = match payer { Some(p) => law::subsidy(w, p, Priced::Rent, due, owner).clamp(0.0, due), None => 0.0 };
        let owed = (due - sub).max(0.0) + arrears;
        let paid = pay_owner(w, tenant, owner, owed);
        let i = landlord_ix(w, owner);
        w.housing.landlords[i].earned += paid + sub;
        w.units[u].tenure = Tenure::Lease { tenant, rent, since, arrears: (owed - paid).max(0.0) };
        let _ = uid;
    }
    // Board: lodgers pay their hosts.
    for h in 0..w.households.len() {
        if w.households[h].home.lodgers.is_empty() { continue; }
        let host = HouseholdId(h as u32);
        let lodgers = w.households[h].home.lodgers.clone();
        for (g, board) in lodgers {
            let owed = board + w.households[g.ix()].home.owing;
            let paid = pay_owner(w, Owner::Household(g), Owner::Household(host), owed);
            w.households[g.ix()].home.owing = (owed - paid).max(0.0);
        }
    }
}

/// Morning: landlords with tenants in arrears decide whether to put them out. A household landlord is the more
/// patient the more its head cares for the tenants (`decide::regard`) and the less it needs the coin; a firm or
/// the state waits a set while. Eviction emits `EventKind::Eviction` (the law may answer it) and the tenants are
/// without a roof. Walks households once.
pub(super) fn evictions(w: &mut World) {
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        let Housing::Unit { unit } = w.households[h].housing else { continue };
        let Tenure::Lease { rent, arrears, .. } = w.units[unit.ix()].tenure else { continue };
        if arrears <= 0.0 { continue; }
        let owner = w.unit_owner(unit);
        let tenant = w.head_of(hid);
        let patience = match (owner, w.answerable(owner), tenant) {
            (Owner::Household(o), Some(lord), Some(t)) => (3.0 + 14.0 * crate::decide::regard(w, lord, t)) / value::dearness(w, o).max(1.0),
            (Owner::Household(_), _, _) => 4.0,
            _ => 7.0,
        };
        if arrears <= rent.max(0.01) * patience { continue; }
        if let Some(t) = tenant { law::emit(w, crate::statute::EventKind::Eviction, t); }
        let name = w.households[h].name.clone();
        let place = w.unit_place(unit);
        vacate(w, hid, "evicted");
        w.housing.tally.evictions += 1;
        for m in w.members(hid) { w.note(m, "home", format!("We were put out of our home at {} for the rent we owed.", w.place(place).name)); }
        w.chronicle_about("land", format!("The {name} household was evicted for {arrears:.0} owed in rent."), tenant.into_iter().collect(), None);
    }
}

/// A landlord's consent to a tenant: it lets to those whose household can pay - an income that covers the rent
/// with something over, or a purse that would carry it for some weeks - and whom its manager or head may lawfully
/// let to (`law::attempt(Let)`).
pub(super) fn would_let(w: &mut World, unit: UnitId, h: HouseholdId, rent: f32) -> bool {
    let income: f32 = w.adults_of(h).iter().map(|p| w.person(*p).income.avg).sum();
    let purse = w.households[h.ix()].money;
    if income * 0.6 < rent && purse < rent * 21.0 { return false; }
    let owner = w.unit_owner(unit);
    if let Some(lord) = w.answerable(owner) {
        let mut act = crate::statute::Act::new(crate::statute::Action::Let, w.unit_place(unit), rent * 7.0);
        act.price = rent;
        act.unit = Some(unit);
        act.building = Some(w.units[unit.ix()].building);
        act.other = w.head_of(h);
        if !law::attempt(w, lord, &act).proceeds() { return false; }
    }
    true
}

/// A looker would have taken the unit at its asking rent: the owner hears of it.
pub(super) fn note_looker(w: &mut World, unit: UnitId) { let b = book_mut(w, unit); b.lookers = b.lookers.saturating_add(1); }

/// A unit has been let: the owner's markdown is forgotten.
pub(super) fn let_done(w: &mut World, unit: UnitId) {
    let owner = w.unit_owner(unit);
    landlord_ix(w, owner);
    let b = book_mut(w, unit);
    b.cut = 0.0;
    b.lookers = 0;
}
