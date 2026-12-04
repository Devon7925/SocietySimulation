//! Zoning as law: the `Zone` clauses in force, folded into each parcel's
//! cache (`Parcel::zone`), which `may_build` and `may_use` read. Where zones
//! overlap (a district's and the town's) every one binds: a type may stand
//! only where every zone covering the parcel allows it, the lowest height and
//! unit limits and the strictest nuisance limit hold, and the largest
//! smallest-lot. What already stands is left standing.
use super::ctx::*;
use super::index::idx;
use super::*;
use crate::codex::{BuildingClass, BuildingTypeId};
use crate::scope;

/// Does a zone allow a building type (by its allow and forbid lists)?
pub(crate) fn zone_allows(w: &World, z: &ZoneDef, t: BuildingTypeId) -> bool {
    let Some(def) = w.codex.buildings.get(t.ix()) else { return true };
    let names = |list: &[String], by_type: bool| list.iter().any(|n| if by_type { w.codex.building_named(n) == Some(t) } else { BuildingClass::from_name(n) == Some(def.class) });
    if names(&z.forbid, true) { return false; }
    if names(&z.allow, true) { return true; }
    if names(&z.forbid, false) { return false; }
    z.allow.is_empty() || names(&z.allow, false)
}

/// The rules that bind on one parcel, from every zone in force that covers it.
fn rules_for(w: &World, zones: &[(super::index::Ref, &ZoneDef)], parcel: ParcelId) -> ZoneRules {
    let Some(pc) = w.parcels.get(parcel.ix()) else { return ZoneRules::default() };
    let mut out = ZoneRules::default();
    let mut depth_best: Option<usize> = None;
    let mut forbidden: Vec<bool> = vec![false; w.codex.buildings.len()];
    let mut any = false;
    for (r, z) in zones {
        if !within(w, pc.jur, r.jur) || !scope::parcel_bool(w, &z.where_, parcel, false) { continue; }
        any = true;
        for (i, f) in forbidden.iter_mut().enumerate() { if !zone_allows(w, z, BuildingTypeId(i as u16)) { *f = true; } }
        let tighter_u8 = |a: Option<u8>, b: Option<u32>| match (a, b) { (Some(x), Some(y)) => Some(x.min(y.min(255) as u8)), (None, Some(y)) => Some(y.min(255) as u8), (x, None) => x };
        out.max_storeys = tighter_u8(out.max_storeys, z.max_storeys);
        out.max_units = match (out.max_units, z.max_units) { (Some(x), Some(y)) => Some(x.min(y.min(u16::MAX as u32) as u16)), (None, Some(y)) => Some(y.min(u16::MAX as u32) as u16), (x, None) => x };
        out.min_lot = match (out.min_lot, z.min_lot) { (Some(x), Some(y)) => Some(x.max(y.min(u16::MAX as u32) as u16)), (None, Some(y)) => Some(y.min(u16::MAX as u32) as u16), (x, None) => x };
        out.nuisance_max = match (out.nuisance_max, z.nuisance_max) { (Some(x), Some(y)) => Some(x.min(y.max(0.0))), (None, Some(y)) => Some(y.max(0.0)), (x, None) => x };
        // The zone that names the parcel: the most local, and of those the first.
        let depth = w.polity.depth(r.jur);
        if depth_best.is_none_or(|d| depth > d) {
            depth_best = Some(depth);
            out.zone = z.name.trim().to_string();
            out.by = Some((r.statute, r.clause));
        }
    }
    if !any { return ZoneRules::default(); }
    out.forbid_types = forbidden.iter().enumerate().filter(|(_, f)| **f).map(|(i, _)| BuildingTypeId(i as u16)).collect();
    out
}

/// Which zone in force over a parcel refuses something (the first whose rules `refuses` says no): the statute and
/// clause a refusal should name. Evaluates the zones over one parcel: for refusals, not for every question.
pub(crate) fn culprit(w: &World, parcel: ParcelId, refuses: impl Fn(&ZoneDef) -> bool) -> Option<(StatuteId, usize)> {
    let pc = w.parcels.get(parcel.ix())?;
    let ix = idx(w);
    ix.zones.iter().filter_map(|r| match r.get(w) { Some(Clause::Zone(z)) => Some((*r, z)), _ => None })
        .find(|(r, z)| within(w, pc.jur, r.jur) && scope::parcel_bool(w, &z.where_, parcel, false) && refuses(z))
        .map(|(r, _)| (r.statute, r.clause as usize))
}

/// See `law::may_build`.
pub(crate) fn may_build(w: &World, parcel: ParcelId, kind: BuildingTypeId, storeys: u8, units: u32) -> Result<(), (StatuteId, usize)> {
    let (Some(pc), Some(t)) = (w.get_parcel(parcel), w.codex.buildings.get(kind.ix())) else { return Ok(()) };
    if pc.zone.permits(kind, t.class, storeys, units, pc.rect.area()) { return Ok(()); }
    let lot = pc.rect.area().max(0) as u32;
    let blame = culprit(w, parcel, |z| !zone_allows(w, z, kind) || z.max_storeys.is_some_and(|m| storeys as u32 > m) || z.max_units.is_some_and(|m| units > m) || z.min_lot.is_some_and(|m| lot < m));
    Err(blame.or(pc.zone.by.map(|(s, c)| (s, c as usize))).unwrap_or((StatuteId(0), 0)))
}

/// See `law::may_use`.
pub(crate) fn may_use(w: &World, parcel: ParcelId, recipe: crate::codex::RecipeId) -> Result<(), (StatuteId, usize)> {
    let Some(pc) = w.get_parcel(parcel) else { return Ok(()) };
    let n = w.codex.nuisance_of(recipe);
    match pc.zone.nuisance_max {
        Some(m) if n > m => Err(culprit(w, parcel, |z| z.nuisance_max.is_some_and(|x| n > x)).or(pc.zone.by.map(|(s, c)| (s, c as usize))).unwrap_or((StatuteId(0), 0))),
        _ => Ok(()),
    }
}

/// See `law::rezone`.
pub fn rezone(w: &mut World, only: Option<&[ParcelId]>) {
    let new: Vec<(ParcelId, ZoneRules)> = {
        let w0: &World = w;
        let ix = idx(w0);
        let zones: Vec<(super::index::Ref, &ZoneDef)> = ix.zones.iter().filter_map(|r| match r.get(w0) { Some(Clause::Zone(z)) => Some((*r, z)), _ => None }).collect();
        let all: Vec<ParcelId>;
        let list: &[ParcelId] = match only { Some(l) => l, None => { all = w0.parcels.iter().map(|p| p.id).collect(); &all } };
        list.iter().filter(|p| p.ix() < w0.parcels.len()).map(|p| (*p, if zones.is_empty() { ZoneRules::default() } else { rules_for(w0, &zones, *p) })).collect()
    };
    for (p, z) in new { w.parcels[p.ix()].zone = z; }
}
