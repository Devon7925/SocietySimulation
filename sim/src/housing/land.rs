//! Land: what the spot would fetch, land and buildings put up for sale, and the town growing at its edge.
//!
//! A parcel's `land_value` is reckoned weekly from what land near it has lately fetched (less what stood on it)
//! and from what the units standing near it let for over what their walls cost to keep (the part of a rent that
//! is the spot's, not the building's), worth more where the place is pleasant and the roads good. It is what an
//! owner asks for bare land, what a builder weighs, what `law` may tax. Reckoned afresh from `Parcel::jur` and
//! positions each time: a redistricting changes nothing it depends on.
use super::*;

/// Sales remembered.
const SALES_KEPT: usize = 240;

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

/// Daily: what is for sale is asked for afresh (marked down as it stands unsold); what has been built on or has
/// changed hands is taken off. Bounded by what is for sale.
#[cfg_attr(not(test), allow(dead_code))] // Inert until its step brings it back; its tests still run it.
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
