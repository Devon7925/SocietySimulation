//! Space: the map, the parcels land is divided into, the buildings standing
//! on them, the units buildings are let in, and the places people are at.
//!
//! * The **map** is tiles: height, ground, which parcel each tile belongs to,
//!   and how good a road runs over it. It is as large as the town needs and is
//!   laid out by `worldgen`; nothing here assumes its size.
//! * A **parcel** is a rectangle of land with one owner, in exactly one
//!   lowest-level district. It may hold deposits of the codex's resources and
//!   at most one building.
//! * A **building** is of a codex type, stands on one parcel, and is divided
//!   into **units**: dwellings, rooms let by the night, work stations, stalls,
//!   offices. Units are let singly; the building is owned whole.
//! * A **place** is somewhere a person can be. A building is one place however
//!   many units it has. Out of doors there are squares and greens, one street
//!   place per district, gates, and the wilds where resources are gathered.
//!
//! Ids are indices into the `World` vectors and are never reused: a fallen
//! building stays in `World::buildings` with `standing == false`.
use crate::codex::{BuildingClass, BuildingTypeId, ResourceId};
use crate::types::{id_type, FirmId, HouseholdId, JurId, StatuteId};
use serde::{Deserialize, Serialize};

id_type!(ParcelId);
id_type!(BuildingId);
id_type!(UnitId);
id_type!(PlaceId);

/// `Map::parcel_at` for a tile that is in no parcel (streets, water, the open country).
pub const NO_PARCEL: u32 = u32::MAX;

/// Kinds of ground (`Map::ground`), for the renderer and for where things may be built or grown.
/// These are kinds of terrain, not particular features: what grows or lies on it is the codex's resources.
pub mod ground {
    /// Open, dry, buildable land.
    pub const OPEN: u8 = 0;
    /// Standing or running water: nothing is built on it and nobody walks through it.
    pub const WATER: u8 = 1;
    /// Low wet ground.
    pub const WET: u8 = 2;
    /// High, broken or stony ground.
    pub const ROUGH: u8 = 3;
    /// Ground under tall growth of whatever grows tall here.
    pub const COVER: u8 = 4;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect { Rect { x, y, w, h } }
    pub fn area(&self) -> i32 { self.w.max(0) * self.h.max(0) }
    pub fn contains(&self, x: i32, y: i32) -> bool { x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h }
    pub fn centre(&self) -> (i32, i32) { (self.x + self.w / 2, self.y + self.h / 2) }
    pub fn overlaps(&self, o: &Rect) -> bool { self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Map {
    pub w: i32,
    pub h: i32,
    /// Row-major from here on. Height of each tile, -128..=127 (the codex's -1..1 scaled by 127).
    pub height: Vec<i8>,
    /// `ground::*`.
    pub ground: Vec<u8>,
    /// The parcel each tile is in (`ParcelId.0`), or `NO_PARCEL`.
    pub parcel_at: Vec<u32>,
    /// 0 where no road runs; else the road's quality 1..=255.
    pub road: Vec<u8>,
    /// The street place of each lowest-level district (see `World::street_of`). Kept by `worldgen` and, when
    /// districts are redrawn, by `law`.
    #[serde(default)]
    pub streets: Vec<(JurId, PlaceId)>,
    /// The gates: where roads leave the map, and people and traders come and go.
    #[serde(default)]
    pub gates: Vec<PlaceId>,
    /// The first crossing, about which the town grew, and the open place there: where a crowd gathers when it has
    /// something to say, and where anyone is taken to be when nowhere better is known.
    #[serde(default)]
    pub centre: (i32, i32),
    #[serde(default)]
    pub heart: PlaceId,
}
impl Map {
    /// A map of open flat ground with no parcels or roads.
    pub fn blank(w: i32, h: i32) -> Map {
        let n = (w.max(0) * h.max(0)) as usize;
        Map { w, h, height: vec![0; n], ground: vec![ground::OPEN; n], parcel_at: vec![NO_PARCEL; n], road: vec![0; n], streets: Vec::new(), gates: Vec::new(), centre: (w / 2, h / 2), heart: PlaceId(0) }
    }
    #[inline]
    pub fn ix(&self, x: i32, y: i32) -> Option<usize> { if x >= 0 && y >= 0 && x < self.w && y < self.h { Some((y * self.w + x) as usize) } else { None } }
    pub fn parcel_at(&self, x: i32, y: i32) -> Option<ParcelId> { self.ix(x, y).and_then(|i| self.parcel_at.get(i)).filter(|p| **p != NO_PARCEL).map(|p| ParcelId(*p)) }
    pub fn ground_at(&self, x: i32, y: i32) -> u8 { self.ix(x, y).and_then(|i| self.ground.get(i)).copied().unwrap_or(ground::OPEN) }
    /// Height at a tile on the codex's scale, -1..=1.
    pub fn height_at(&self, x: i32, y: i32) -> f32 { self.ix(x, y).and_then(|i| self.height.get(i)).map(|h| *h as f32 / 127.0).unwrap_or(0.0) }
    /// The best road on a tile or any of the eight around it, 0..=1 (a door stands beside its road, not on it).
    pub fn road_near(&self, x: i32, y: i32) -> f32 {
        // (Asked for every walk weighed, three times: well inside the map, the three rows are read as slices.)
        if x >= 1 && y >= 1 && x + 1 < self.w && y + 1 < self.h && ((y + 2) * self.w) as usize <= self.road.len() {
            let w = self.w as usize;
            let i = (y as usize - 1) * w + x as usize - 1;
            let r = &self.road[i..i + 2 * w + 3];
            let best = r[0].max(r[1]).max(r[2]).max(r[w]).max(r[w + 1]).max(r[w + 2]).max(r[2 * w]).max(r[2 * w + 1]).max(r[2 * w + 2]);
            return best as f32 / 255.0;
        }
        let mut best = 0u8;
        for dy in -1..=1 { for dx in -1..=1 { if let Some(i) = self.ix(x + dx, y + dy) { best = best.max(self.road.get(i).copied().unwrap_or(0)); } } }
        best as f32 / 255.0
    }
    /// Mark a rectangle of tiles as belonging to a parcel.
    pub fn stamp_parcel(&mut self, id: ParcelId, r: Rect) {
        for y in r.y..r.y + r.h { for x in r.x..r.x + r.w { if let Some(i) = self.ix(x, y) { if i < self.parcel_at.len() { self.parcel_at[i] = id.0; } } } }
    }
    /// Lay a road of a given quality along a straight run of tiles (horizontal or vertical), keeping any better road already there.
    pub fn lay_road(&mut self, from: (i32, i32), to: (i32, i32), quality: u8) {
        let (dx, dy) = ((to.0 - from.0).signum(), (to.1 - from.1).signum());
        let (mut x, mut y) = from;
        loop {
            if let Some(i) = self.ix(x, y) { if i < self.road.len() { self.road[i] = self.road[i].max(quality); } }
            if (x, y) == to || (dx == 0 && dy == 0) { break; }
            if x != to.0 { x += dx; }
            if y != to.1 { y += dy; }
        }
    }
}

/// Who owns a thing: a parcel, a building, a share of a firm, a loan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum Owner {
    #[default]
    None,
    Household(HouseholdId),
    Firm(FirmId),
    /// Public property of a jurisdiction.
    State(JurId),
}
impl crate::rng::Who for Owner {
    fn who(&self) -> u64 {
        match self { Owner::None => 0, Owner::Household(h) => h.who(), Owner::Firm(f) => f.who(), Owner::State(j) => j.who() }
    }
}
impl Owner {
    /// As statutes name it: "none", "private" (a household), "firm", "state".
    pub fn kind_name(self) -> &'static str { match self { Owner::None => "none", Owner::Household(_) => "private", Owner::Firm(_) => "firm", Owner::State(_) => "state" } }
}

/// The land and buildings one owner holds. Lives on each household, firm and
/// jurisdiction; kept true by `World::set_parcel_owner` / `set_building_owner`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Holdings {
    pub parcels: Vec<ParcelId>,
    pub buildings: Vec<BuildingId>,
}

/// A resource lying in a parcel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Deposit {
    pub res: ResourceId,
    /// What is there now, and the most it holds (it regains `ResourceDef::renewal` a day up to `cap`; a seam never does).
    pub amount: f32,
    pub cap: f32,
}

/// What may stand on a parcel, as the zoning statutes in force leave it: a
/// cache written by `law` whenever zones, districts or parcels change, and
/// read by `housing` and `economy` through `law::may_build` / `law::may_use`.
/// The default forbids nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoneRules {
    /// Name of the zone that binds here ("" = unzoned).
    pub zone: String,
    /// Building classes allowed (bit `ZoneRules::bit(class)`) and particular types allowed. Both empty: anything not forbidden.
    pub allow_classes: u8,
    pub allow_types: Vec<BuildingTypeId>,
    pub forbid_classes: u8,
    pub forbid_types: Vec<BuildingTypeId>,
    pub max_storeys: Option<u8>,
    /// Most units one building here may hold.
    pub max_units: Option<u16>,
    /// Smallest parcel, in tiles, that may be built on.
    pub min_lot: Option<u16>,
    /// The most nuisance (see `Codex::nuisance_of`) a recipe worked here may make.
    pub nuisance_max: Option<f32>,
    /// The statute and clause that bind (the tightest, where several zones overlap).
    pub by: Option<(StatuteId, u32)>,
}
impl ZoneRules {
    pub fn bit(c: BuildingClass) -> u8 { 1 << (c as u8) }
    pub fn is_free(&self) -> bool { self.allow_classes == 0 && self.allow_types.is_empty() && self.forbid_classes == 0 && self.forbid_types.is_empty() && self.max_storeys.is_none() && self.max_units.is_none() && self.min_lot.is_none() && self.nuisance_max.is_none() }
    /// May a building of this type and class stand here at all?
    pub fn allows_type(&self, kind: BuildingTypeId, class: BuildingClass) -> bool {
        if self.forbid_types.contains(&kind) { return false; }
        // A type named in `allow` is allowed even if its class is forbidden: the particular overrides the general.
        if self.allow_types.contains(&kind) { return true; }
        if self.forbid_classes & Self::bit(class) != 0 { return false; }
        (self.allow_classes == 0 && self.allow_types.is_empty()) || self.allow_classes & Self::bit(class) != 0
    }
    /// May this be built here: this type, so many storeys and units, on a lot of so many tiles?
    pub fn permits(&self, kind: BuildingTypeId, class: BuildingClass, storeys: u8, units: u32, lot_tiles: i32) -> bool {
        self.allows_type(kind, class)
            && self.max_storeys.is_none_or(|m| storeys <= m)
            && self.max_units.is_none_or(|m| units <= m as u32)
            && self.min_lot.is_none_or(|m| lot_tiles >= m as i32)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Parcel {
    pub id: ParcelId,
    pub rect: Rect,
    /// Its district: always a lowest-level jurisdiction. Changed only by `World::assign_district` (`law`, on redistricting).
    pub jur: JurId,
    /// Changed only by `World::set_parcel_owner`.
    pub owner: Owner,
    /// (Owner: `worldgen` lays them; `economy` draws them down as recipes with a `site` are worked and renews them daily.)
    #[serde(default)]
    pub resources: Vec<Deposit>,
    pub building: Option<BuildingId>,
    /// The tile on the road people step onto when leaving.
    pub door: (i32, i32),
    /// What the bare land would fetch. (Owner: `housing`.)
    pub land_value: f32,
    /// (Owner: `law`.)
    #[serde(default)]
    pub zone: ZoneRules,
    #[serde(default)]
    pub ext: crate::housing::ParcelExt,
}
impl Parcel {
    pub fn deposit(&self, res: ResourceId) -> f32 { self.resources.iter().find(|d| d.res == res).map(|d| d.amount).unwrap_or(0.0) }
    /// The most of a resource the parcel holds (None where it holds none).
    pub fn deposit_cap(&self, res: ResourceId) -> Option<f32> { self.resources.iter().find(|d| d.res == res).map(|d| d.cap) }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Building {
    pub id: BuildingId,
    /// Its codex type.
    pub kind: BuildingTypeId,
    pub parcel: ParcelId,
    pub place: PlaceId,
    pub name: String,
    pub rect: Rect,
    pub storeys: u8,
    /// 0..=1. Falls without upkeep; at 0 the building falls. (Owner: `housing`: decay, `repair`, `damage`.)
    pub condition: f32,
    /// Changed only by `World::set_building_owner`.
    pub owner: Owner,
    pub units: Vec<UnitId>,
    pub built_day: i32,
    /// What it would fetch as it stands. (Owner: `housing`.)
    pub value: f32,
    /// Firms with premises here (owning it or leasing units in it). (Owner: `economy`: `take_site`, `leave_site`.)
    #[serde(default)]
    pub firms: Vec<FirmId>,
    /// False once it has fallen or been pulled down (the record stays; the parcel is free again).
    #[serde(default = "yes")]
    pub standing: bool,
}
fn yes() -> bool { true }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitKind {
    /// A household lives in it.
    Dwelling,
    /// A room let by the night.
    Room,
    /// A place for one pair of hands at a recipe (or one server's worth of customers).
    Station,
    /// Room to keep or sell goods in a building shared with others.
    Stall,
    /// A desk in a hall.
    Office,
}
impl UnitKind {
    pub fn name(self) -> &'static str { match self { UnitKind::Dwelling => "dwelling", UnitKind::Room => "room", UnitKind::Station => "station", UnitKind::Stall => "stall", UnitKind::Office => "office" } }
    /// The kind of unit a building of this class is divided into. Works that serve by standing there have none.
    pub fn of_class(c: BuildingClass) -> Option<UnitKind> {
        match c {
            BuildingClass::Dwelling => Some(UnitKind::Dwelling),
            BuildingClass::Lodging => Some(UnitKind::Room),
            BuildingClass::Works | BuildingClass::Ground | BuildingClass::Venue => Some(UnitKind::Station),
            BuildingClass::Store => Some(UnitKind::Stall),
            BuildingClass::Hall => Some(UnitKind::Office),
            BuildingClass::Infra => None,
        }
    }
}

/// On what terms a unit is occupied. (Owner: `housing`.)
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "tenure")]
pub enum Tenure {
    /// Empty and on offer at `Unit::ask`.
    Vacant,
    /// Used by the building's owner: an owner-occupier's dwelling, a firm's own stations.
    Held,
    /// Let. `rent` is coins per day; `arrears` is rent owed and unpaid, in coins.
    Lease { tenant: Owner, rent: f32, since: i32, arrears: f32 },
    /// Offered by the night at `Unit::ask` to whoever pays (who has it tonight is `Housing::Nightly` on their household).
    Nightly,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Unit {
    pub id: UnitId,
    pub building: BuildingId,
    pub kind: UnitKind,
    pub tenure: Tenure,
    /// What the owner asks for it: coins per day to lease, or per night for a `Nightly` room. (Owner: `housing`.)
    pub ask: f32,
    /// How good a place it is to live, sleep or work in (from the building type, worn by the building's condition).
    pub quality: f32,
}
impl Unit {
    pub fn tenant(&self) -> Option<Owner> { match self.tenure { Tenure::Lease { tenant, .. } => Some(tenant), _ => None } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum PlaceKind {
    /// A building (whatever its type: ask the codex through `World::place_type`).
    Building(BuildingId),
    /// Paved open ground where people meet.
    Square,
    /// Unpaved open ground where people stroll.
    Green,
    /// The streets of one district: where people walking to somewhere in it are.
    Street,
    /// Where a road leaves the map.
    Gate,
    /// Open country where a resource is gathered.
    Wilds,
}
impl PlaceKind {
    pub fn name(self) -> &'static str { match self { PlaceKind::Building(_) => "building", PlaceKind::Square => "square", PlaceKind::Green => "green", PlaceKind::Street => "street", PlaceKind::Gate => "gate", PlaceKind::Wilds => "wilds" } }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Place {
    pub id: PlaceId,
    pub kind: PlaceKind,
    pub name: String,
    /// The tile people are taken to be at when here (a building's door): what distances are measured between.
    pub pos: (i32, i32),
    pub rect: Rect,
    /// The lowest-level district it lies in.
    pub jur: JurId,
    /// Open to anyone (as against a home or a workplace).
    pub public: bool,
    /// Out of doors: what happens here is seen by all present, and by anyone passing.
    #[serde(default)]
    pub outdoor: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoning_reads_as_written() {
        let free = ZoneRules::default();
        assert!(free.is_free() && free.permits(BuildingTypeId(3), BuildingClass::Works, 9, 99, 1));
        let z = ZoneRules { allow_classes: ZoneRules::bit(BuildingClass::Dwelling), allow_types: vec![BuildingTypeId(7)], forbid_types: vec![BuildingTypeId(2)], max_storeys: Some(2), max_units: Some(4), min_lot: Some(12), ..Default::default() };
        assert!(z.permits(BuildingTypeId(1), BuildingClass::Dwelling, 2, 4, 12));
        assert!(!z.permits(BuildingTypeId(1), BuildingClass::Dwelling, 3, 4, 12)); // too tall
        assert!(!z.permits(BuildingTypeId(1), BuildingClass::Dwelling, 2, 5, 12)); // too many units
        assert!(!z.permits(BuildingTypeId(1), BuildingClass::Dwelling, 2, 4, 11)); // lot too small
        assert!(!z.permits(BuildingTypeId(2), BuildingClass::Dwelling, 1, 1, 20)); // forbidden by name
        assert!(!z.permits(BuildingTypeId(4), BuildingClass::Works, 1, 1, 20)); // class not allowed
        assert!(z.permits(BuildingTypeId(7), BuildingClass::Works, 1, 1, 20)); // allowed by name
        let f = ZoneRules { forbid_classes: ZoneRules::bit(BuildingClass::Works), ..Default::default() };
        assert!(f.allows_type(BuildingTypeId(1), BuildingClass::Venue) && !f.allows_type(BuildingTypeId(1), BuildingClass::Works));
    }

    #[test]
    fn roads_and_parcels_mark_the_map() {
        let mut m = Map::blank(10, 10);
        m.stamp_parcel(ParcelId(4), Rect::new(2, 2, 3, 2));
        assert_eq!(m.parcel_at(3, 3), Some(ParcelId(4)));
        assert_eq!(m.parcel_at(5, 3), None);
        assert_eq!(m.parcel_at(-1, 0), None);
        m.lay_road((0, 5), (9, 5), 200);
        assert!(m.road_near(4, 4) > 0.7 && m.road_near(4, 2) == 0.0);
    }
}
