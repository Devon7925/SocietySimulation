//! Land: what the spot would fetch, land and buildings put up for sale, and the town growing at its edge.
//!
//! A parcel's `land_value` is reckoned weekly from what land near it has lately fetched (less what stood on it)
//! and from what the units standing near it let for over what their walls cost to keep (the part of a rent that
//! is the spot's, not the building's), worth more where the place is pleasant and the roads good. It is what an
//! owner asks for bare land, what a builder weighs, what `law` may tax. Reckoned afresh from `Parcel::jur` and
//! positions each time: a redistricting changes nothing it depends on.
use super::*;

/// Land values are reckoned over squares of this many tiles a side.
const CELL: i32 = 16;
/// Sales remembered.
const SALES_KEPT: usize = 240;
/// What a tile of bare land is worth at the least, as hours of common labour (what it takes to clear and claim it).
const FLOOR_HOURS_PER_TILE: f32 = 0.5;
/// The rate at which what a spot earns a year is turned into what it would fetch.
const CAP_RATE: f32 = 0.12;

pub fn land_value_per_tile(w: &World, parcel: ParcelId) -> f32 {
    w.parcels.get(parcel.ix()).map(|p| p.land_value / p.rect.area().max(1) as f32).unwrap_or(0.0)
}

/// What an owner asks for a parcel and what stands on it: the price they named (`offer_for_sale`), or else its
/// land value and the building's value with something over; marked down a little for each week it has stood
/// unsold (to half at most).
pub fn asking_price(w: &World, parcel: ParcelId) -> f32 {
    let Some(p) = w.parcels.get(parcel.ix()) else { return 0.0 };
    let walls = p.building.and_then(|b| w.buildings.get(b.ix())).filter(|b| b.standing).map(|b| b.value).unwrap_or(0.0);
    let weeks = p.ext.idle_days as f32 / DAYS_PER_WEEK as f32;
    p.ext.named_ask.unwrap_or((p.land_value + walls) * 1.1) * (1.0 - 0.03 * weeks).max(0.5)
}

pub(super) fn record_sale(w: &mut World, parcel: ParcelId, price: f32) {
    let p = &w.parcels[parcel.ix()];
    let walls = p.building.and_then(|b| w.buildings.get(b.ix())).map(|b| b.value).unwrap_or(0.0);
    let per_tile = ((price - walls) / p.rect.area().max(1) as f32).max(0.0);
    let day = w.day();
    w.housing.sales.push(Sale { parcel, day, per_tile });
    if w.housing.sales.len() > SALES_KEPT { let cut = w.housing.sales.len() - SALES_KEPT; w.housing.sales.drain(0..cut); }
}

/// Weekly: land values reckoned (see the module comment); idle land put up for sale by owners who would rather
/// have the coin; and the edge subdivided if land inside is dear and none stands free. Walks buildings and parcels
/// once.
pub(super) fn weekly(w: &mut World) {
    if w.parcels.is_empty() { return; }
    let (cw, ch) = ((w.map.w.max(1) + CELL - 1) / CELL, (w.map.h.max(1) + CELL - 1) / CELL);
    let cells = (cw * ch).max(1) as usize;
    let cell_of = |x: i32, y: i32| -> usize { ((y.clamp(0, w.map.h.max(1) - 1) / CELL) * cw + (x.clamp(0, w.map.w.max(1) - 1) / CELL)).max(0) as usize };
    // What the spot earns: rents over the cost of the walls, per tile, by cell.
    let mut earn = vec![(0.0f32, 0.0f32); cells];
    for b in &w.buildings {
        if !b.standing { continue; }
        let class = w.codex.building(b.kind).class;
        if !matches!(class, crate::codex::BuildingClass::Dwelling | crate::codex::BuildingClass::Lodging) { continue; }
        let rents: f32 = b.units.iter().map(|u| match w.units[u.ix()].tenure { Tenure::Lease { rent, .. } => rent, Tenure::Nightly | Tenure::Vacant => w.units[u.ix()].ask * 0.7, Tenure::Held => w.housing.book.get(u.ix()).map(|k| k.anchor).unwrap_or(0.0) }).sum();
        let t = w.codex.building(b.kind);
        let walls = b.value * (0.08 + t.upkeep) / DAYS_PER_YEAR as f32;
        let area = b.rect.area().max(1) as f32;
        let c = cell_of(b.rect.x, b.rect.y).min(cells - 1);
        earn[c].0 += ((rents - walls) / area).max(0.0);
        earn[c].1 += 1.0;
    }
    let day = w.day();
    let floor = FLOOR_HOURS_PER_TILE * w.codex.base_wage.max(0.01);
    let mut sales_by_cell = vec![(0.0f32, 0.0f32); cells];
    for s in w.housing.sales.iter().filter(|s| day - s.day < 4 * DAYS_PER_YEAR as i32) {
        let r = w.parcels[s.parcel.ix()].rect;
        let c = cell_of(r.x, r.y).min(cells - 1);
        sales_by_cell[c].0 += s.per_tile;
        sales_by_cell[c].1 += 1.0;
    }
    // Each parcel: the mean over its cell and the eight around it.
    let mut newv = Vec::with_capacity(w.parcels.len());
    for p in &w.parcels {
        let (cx, cy) = (p.rect.x.clamp(0, w.map.w.max(1) - 1) / CELL, p.rect.y.clamp(0, w.map.h.max(1) - 1) / CELL);
        let (mut e, mut en, mut s, mut sn) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for dy in -1..=1 { for dx in -1..=1 {
            let (x, y) = (cx + dx, cy + dy);
            if x < 0 || y < 0 || x >= cw || y >= ch { continue; }
            let c = (y * cw + x) as usize;
            e += earn[c].0; en += earn[c].1; s += sales_by_cell[c].0; sn += sales_by_cell[c].1;
        } }
        let from_rents = if en > 0.0 { e / en * DAYS_PER_YEAR as f32 / CAP_RATE } else { 0.0 };
        let mut per_tile = if sn > 0.0 { 0.5 * from_rents + 0.5 * s / sn } else { from_rents };
        let place = p.building.map(|b| w.buildings[b.ix()].place);
        let amenity = place.map(|pl| crate::public::effect_at(w, pl, crate::public::PlaceEffect::Amenity)).unwrap_or(1.0);
        per_tile *= amenity.clamp(0.3, 3.0) * (0.8 + 0.4 * w.map.road_near(p.door.0, p.door.1));
        per_tile = per_tile.max(floor);
        newv.push(per_tile * p.rect.area().max(1) as f32);
    }
    for (i, v) in newv.into_iter().enumerate() {
        let old = w.parcels[i].land_value;
        w.parcels[i].land_value = if old > 0.0 { 0.7 * old + 0.3 * v } else { v };
    }
    list_idle(w);
    grow(w);
}

/// Owners put up for sale land they are not using and would rather have the coin for: the town its empty parcels
/// (so that anyone may build), a household that is hard up its land and the buildings it does not live in.
fn list_idle(w: &mut World) {
    let mut busy = vec![false; w.parcels.len()];
    for p in &w.housing.for_sale { if let Some(b) = busy.get_mut(p.ix()) { *b = true; } }
    for s in &w.housing.sites { if let Some(b) = busy.get_mut(s.parcel.ix()) { *b = true; } }
    for i in 0..w.parcels.len() {
        let pid = ParcelId(i as u32);
        if busy[i] { continue; }
        let p = &w.parcels[i];
        let sell = match p.owner {
            Owner::State(_) => p.building.is_none(),
            Owner::Household(h) => {
                let hard_up = super::value::dearness(w, h) >= 3.0;
                let home = w.home_unit_of(h).map(|u| w.units[u.ix()].building);
                hard_up && p.building.is_none_or(|b| Some(b) != home && w.buildings[b.ix()].units.iter().all(|u| occupant(w, *u).is_none_or(|o| o == h)))
            }
            _ => false,
        };
        if sell {
            w.housing.for_sale.push(pid);
            w.parcels[i].ext.idle_days = 0;
            let a = asking_price(w, pid);
            w.parcels[i].ext.ask = Some(a);
        }
    }
}

/// Daily: what is for sale is asked for afresh (marked down as it stands unsold); what has been built on or has
/// changed hands is taken off. Bounded by what is for sale.
pub(super) fn market(w: &mut World) {
    let list = std::mem::take(&mut w.housing.for_sale);
    let mut keep = Vec::with_capacity(list.len());
    for p in list {
        let pc = &w.parcels[p.ix()];
        if keep.contains(&p) { continue; }
        if pc.owner == Owner::None || w.housing.sites.iter().any(|s| s.parcel == p) { w.parcels[p.ix()].ext.ask = None; w.parcels[p.ix()].ext.named_ask = None; continue; }
        w.parcels[p.ix()].ext.idle_days += 1;
        let a = asking_price(w, p);
        w.parcels[p.ix()].ext.ask = Some(a);
        keep.push(p);
    }
    w.housing.for_sale = keep;
}

/// When nothing inside stands free to build on and land is dear - dearer a tile than a third of what a plain
/// house costs a tile to raise - the edge is subdivided (`worldgen::subdivide`), beside a dear spot, in parcels of
/// the town's usual size, which the town then offers like any other land. At most two a week.
fn grow(w: &mut World) {
    let free = w.housing.for_sale.iter().filter(|p| w.parcels[p.ix()].building.is_none()).count();
    if free > 0 || w.parcels.is_empty() { return; }
    let house = w.codex.landmarks.house;
    let house_per_tile = w.codex.build_cost(house) / 10.0;
    let mut dear: Vec<(f32, ParcelId)> = w.parcels.iter().map(|p| (p.land_value / p.rect.area().max(1) as f32, p.id)).collect();
    dear.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mid = dear[dear.len() / 2].0;
    if mid < house_per_tile / 3.0 { return; }
    let mut sizes: Vec<(i32, i32)> = w.parcels.iter().filter(|p| p.building.is_some()).map(|p| (p.rect.w, p.rect.h)).collect();
    sizes.sort();
    let size = sizes.get(sizes.len() / 2).copied().unwrap_or((5, 5));
    for k in 0..2 {
        let near = w.parcels[dear[k.min(dear.len() - 1)].1.ix()].door;
        let Some(p) = crate::worldgen::subdivide(w, near, size) else { break };
        crate::law::rezone(w, Some(&[p]));
        if w.parcels[p.ix()].land_value <= 0.0 { w.parcels[p.ix()].land_value = mid * w.parcels[p.ix()].rect.area().max(1) as f32 * 0.8; }
        w.chronicle("land", "The town has laid out new land at its edge.");
    }
}
