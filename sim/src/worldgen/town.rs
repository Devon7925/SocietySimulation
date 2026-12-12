//! The founding itself: the plan laid on the land, the districts drawn, the households housed, the firms set up,
//! everyone engaged, stocked and given coin. `found` in `mod.rs` calls these in order.
use super::layout::{Layout, Want};
use super::people::Folk;
use super::plan::{FirmPlan, HomePlan};
use super::terrain::Terrain;
use super::{names, people, plan, terrain};
use crate::codex::gen::planner;
use crate::codex::{BuildingClass, GoodClass, Venue};
use crate::rng::Rng;
use crate::types::*;
use crate::{economy, housing};

/// What a lot is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// The open place at the crossing.
    Heart,
    /// A building of the town's (hall, watch-house, market, green).
    Civic(BuildingTypeId),
    /// Site `s` of planned firm `f`.
    Site(usize, usize),
    /// Planned dwelling `k`.
    Home(usize),
    /// Land left for the town to grow on.
    Vacant,
    /// Open country where a resource lies, beyond the built town.
    Wilds(usize),
    /// Ground holding a resource that the town's land-work could spread to, the town's and on sale from the first
    /// day: room for a newcomer to take up the work, or a firm to grow.
    Field,
}

pub struct Item {
    pub what: What,
    pub want: Want,
    pub lot: Option<usize>,
}

/// How a planned household is housed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dwell {
    /// In unit `unit` of planned dwelling `home`, as its owner or on a lease.
    Unit { home: usize, unit: usize, owned: bool },
    /// With the household `host` (a planned household).
    Guest(usize),
    /// In a room by the night.
    Lodger,
    Nowhere,
}

/// Who holds a firm's premises.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    /// The household that owns the firm (or another of its owners).
    Household(usize),
    /// The firm itself.
    Firm,
    /// A landlord household, who lets the firm its units.
    Leased(usize),
}

/// Everything the founding works out before (and while) it is written into the world.
pub struct Founding {
    pub pop: u32,
    pub town: JurId,
    pub folk: Vec<Folk>,
    pub hh: Vec<HouseholdId>,
    pub plans: Vec<FirmPlan>,
    pub homes: Vec<HomePlan>,
    pub terrain: Terrain,
    pub layout: Layout,
    pub items: Vec<Item>,
    /// Which item each lot was taken for.
    pub lot_item: Vec<usize>,
    pub radius: f32,
    /// Districts: the lowest-level jurisdiction of each ward, and each lot's ward.
    pub wards: Vec<JurId>,
    pub lot_ward: Vec<usize>,
    pub quarters: Vec<JurId>,
    /// Lot -> parcel, item -> building.
    pub lot_parcel: Vec<Option<ParcelId>>,
    pub item_building: Vec<Option<BuildingId>>,
    /// Firm plan -> firm, its owners (planned households, principal first) and who holds each site.
    pub firm_ids: Vec<Option<FirmId>>,
    pub owners: Vec<Vec<usize>>,
    pub holds: Vec<Vec<Hold>>,
    /// Planned dwelling -> owning household; planned household -> how housed.
    pub home_owner: Vec<usize>,
    pub dwell: Vec<Dwell>,
    pub people: Vec<Vec<PersonId>>,
    pub heart_place: Option<PlaceId>,
    pub hall: Option<BuildingId>,
    pub watch_house: Option<BuildingId>,
}

fn rng(w: &mut World) -> &mut Rng { &mut w.rng }

// ------------------------------------------------------------ 1. the plan in numbers

/// Households, firms and dwellings for a town of `pop`; how much land they want; the size of the map.
pub fn plan(w: &mut World, pop: u32, town: JurId) -> Founding {
    let folk = people::folk(w, pop);
    let mut hh = Vec::with_capacity(folk.len());
    for f in &folk { hh.push(crate::demography::new_household(w, &f.surname)); }
    let codex = w.codex.clone();
    let (plans, _) = plan::firms(&codex, pop, rng(w));
    let homes = plan::dwellings(&codex, folk.len() as u32, rng(w));
    // Land wanted: every footprint, fields at a little over half (they lie at the edge, among the lanes).
    let mut area = 120.0f32;
    for f in &plans { for s in &f.sites { let a = (s.dims.0 * s.dims.1) as f32; area += if codex.building(s.kind).class == BuildingClass::Ground { 0.6 * a } else { a }; } }
    for h in &homes { area += (h.dims.0 * h.dims.1) as f32; }
    let radius = (area / (std::f32::consts::PI * 0.36)).sqrt().max(10.0);
    let side = (2.5 * radius + 20.0).max(130.0 * (pop as f32 / 1000.0).sqrt()).max(56.0);
    let aspect = w.rng.range(0.88, 1.14);
    let (mw, mh) = ((side * aspect.sqrt()).round() as i32, (side / aspect.sqrt()).round() as i32);
    let mut terrain = terrain::raise(rng(w), mw, mh);
    terrain::lay_resources(&mut terrain, &codex, rng(w));
    let centre = crossing(&terrain, rng(w));
    let layout = Layout::new(&terrain, centre, radius);
    Founding {
        pop, town, folk, hh, plans, homes, terrain, layout, items: Vec::new(), lot_item: Vec::new(), radius, wards: Vec::new(), lot_ward: Vec::new(), quarters: Vec::new(),
        lot_parcel: Vec::new(), item_building: Vec::new(), firm_ids: Vec::new(), owners: Vec::new(), holds: Vec::new(), home_owner: Vec::new(), dwell: Vec::new(), people: Vec::new(),
        heart_place: None, hall: None, watch_house: None,
    }
}

/// Where the first crossing was: dry, open, near the middle of the map, and - where there is water - near it but
/// not on its brink.
pub(super) fn crossing(t: &Terrain, rng: &mut Rng) -> (i32, i32) {
    let (cx, cy) = (t.w / 2, t.h / 2);
    let mut best = ((cx, cy), f32::MIN);
    for _ in 0..600 {
        let x = cx + rng.int(-t.w / 4, t.w / 4);
        let y = cy + rng.int(-t.h / 4, t.h / 4);
        let mut ok = true;
        for dy in -4..=4 { for dx in -4..=4 { if t.water(x + dx, y + dy) { ok = false; } } }
        if !ok { continue; }
        let Some(i) = t.ix(x, y) else { continue };
        let off = (((x - cx).pow(2) + (y - cy).pow(2)) as f32).sqrt() / (t.w.min(t.h) as f32 / 2.0);
        let near = t.to_water[i] as f32;
        let water = if near < 40.0 && near >= 5.0 { 0.6 * (1.0 - (near - 5.0) / 35.0) } else { 0.0 };
        let lie = match t.ground[i] { crate::space::ground::OPEN => 0.3, crate::space::ground::COVER => 0.1, _ => -0.3 };
        let score = -2.0 * off + water + lie - t.height[i].abs() * 0.3 + rng.range(0.0, 0.25);
        if score > best.1 { best = ((x, y), score); }
    }
    best.0
}

// ------------------------------------------------------------ 2. the roads and the lots

/// Grow the roads and find a lot for everything planned; then leave lots vacant for growth and mark the wilds.
pub fn lay_out(w: &mut World, f: &mut Founding) {
    let codex = w.codex.clone();
    let r = f.radius;
    let n_art = 3 + w.rng.int(0, 2) as usize + if f.pop > 4000 { 1 } else { 0 };
    f.layout.arterials(&f.terrain, rng(w), n_art);
    // Streets until there is about enough frontage for the town.
    let mut want_area = 0.0f32;
    for p in &f.plans { for s in &p.sites { if codex.building(s.kind).class != BuildingClass::Ground { want_area += (s.dims.0 * s.dims.1) as f32; } } }
    for h in &f.homes { want_area += (h.dims.0 * h.dims.1) as f32; }
    let target = (want_area / 3.2) as usize + 40;
    let mut idle = 0;
    while f.layout.road_tiles.len() < target && idle < 4 {
        if f.layout.grow(&f.terrain, rng(w), 20) == 0 { idle += 1; } else { idle = 0; }
    }

    // What is wanted, each at the distance its kind is usually found.
    let mut items: Vec<Item> = Vec::new();
    let lm = codex.landmarks;
    let fp = |rng: &mut Rng, b: BuildingTypeId, lean: f32| plan::any_footprint(codex.building(b), rng, lean);
    let sq = if codex.building_known(lm.square) { fp(rng(w), lm.square, 1.0) } else { (3, 3) };
    items.push(Item { what: What::Heart, want: Want { dims: vec![sq, (3, 3)], dist: 0.0, res: None, res_share: 0.0 }, lot: None });
    for b in [lm.hall, lm.watch_house, lm.market] {
        if !codex.building_known(b) { continue; }
        let d = fp(rng(w), b, 2.0);
        let dist = w.rng.range(0.0, 0.14) * r;
        items.push(Item { what: What::Civic(b), want: Want { dims: vec![d, (codex.building(b).min_size.0 as i32, codex.building(b).min_size.1 as i32)], dist, res: None, res_share: 0.0 }, lot: None });
    }
    let mut sites = Vec::new();
    let mut fields = Vec::new();
    for (fi, p) in f.plans.iter().enumerate() {
        for (si, s) in p.sites.iter().enumerate() {
            let t = codex.building(s.kind);
            let u = w.rng.f32();
            let noxious = s.lines.iter().any(|l| codex.nuisance_of(l.recipe) > 0.02);
            let dist = match t.class {
                BuildingClass::Ground => r * (0.65 + 0.55 * u),
                BuildingClass::Works if noxious => r * (0.55 + 0.5 * u),
                BuildingClass::Works => r * (0.2 + 0.7 * u),
                BuildingClass::Store => r * 0.55 * u,
                BuildingClass::Infra => r * u,
                _ => r * 0.55 * u.sqrt(),
            };
            let it = Item { what: What::Site(fi, si), want: Want { dims: vec![s.dims], dist, res: s.res.map(|x| x.ix()), res_share: 0.65 }, lot: None };
            if s.res.is_some() { fields.push(it) } else { sites.push(it) }
        }
    }
    // Ground to grow on for each kind of worked ground the founding lays out: about a field for every four the
    // founders took, at least one, on the same ground and of the size of the smallest of theirs.
    let mut spare: Vec<(usize, BuildingTypeId, (i32, i32), u32)> = Vec::new();
    for p in &f.plans {
        for s in &p.sites {
            let Some(res) = s.res else { continue };
            if codex.building(s.kind).class != BuildingClass::Ground { continue; }
            match spare.iter_mut().find(|x| x.0 == res.ix() && x.1 == s.kind) {
                Some(x) => { if s.dims.0 * s.dims.1 < x.2 .0 * x.2 .1 { x.2 = s.dims; } x.3 += 1; }
                None => spare.push((res.ix(), s.kind, s.dims, 1)),
            }
        }
    }
    for (res, _, dims, n) in spare {
        for _ in 0..n.div_ceil(4).clamp(1, 6) {
            let dist = r * (0.8 + 0.5 * w.rng.f32());
            fields.push(Item { what: What::Field, want: Want { dims: vec![dims], dist, res: Some(res), res_share: 0.65 }, lot: None });
        }
    }
    sites.sort_by_key(|i| -(i.want.dims[0].0 * i.want.dims[0].1));
    items.extend(sites);
    for (k, h) in f.homes.iter().enumerate() {
        let dist = r * w.rng.f32().sqrt() * 0.95;
        items.push(Item { what: What::Home(k), want: Want { dims: vec![h.dims], dist, res: None, res_share: 0.0 }, lot: None });
    }
    fields.sort_by_key(|i| -(i.want.dims[0].0 * i.want.dims[0].1));
    items.extend(fields);
    if codex.building_known(lm.green) {
        for _ in 0..1 + f.pop / 2500 {
            let d = fp(rng(w), lm.green, 1.0);
            let dist = r * w.rng.range(0.3, 0.8);
            items.push(Item { what: What::Civic(lm.green), want: Want { dims: vec![d, (codex.building(lm.green).min_size.0.max(2) as i32, codex.building(lm.green).min_size.1.max(2) as i32)], dist, res: None, res_share: 0.0 }, lot: None });
        }
    }

    // Find a lot for each; where none will do, grow the town (lanes out to ground that holds what is wanted, more
    // streets) and look again.
    f.layout.index_slots(&f.terrain, rng(w));
    let mut pending: Vec<usize> = (0..items.len()).collect();
    for round in 0..12 {
        let mut failed = Vec::new();
        // What would not fit anywhere this round will not fit again until the roads grow: skip its like.
        let mut hopeless: Vec<(Option<usize>, (i32, i32))> = Vec::new();
        for &i in &pending {
            let key = (items[i].want.res, items[i].want.dims[0]);
            if hopeless.contains(&key) { failed.push(i); continue; }
            match f.layout.place(&f.terrain, &items[i].want) { Some(l) => items[i].lot = Some(l), None => { failed.push(i); hopeless.push(key); } }
        }
        if failed.is_empty() { break; }
        let mut lanes = Vec::new();
        for &i in &failed { if let Some(res) = items[i].want.res { if !lanes.contains(&res) { lanes.push(res); } } }
        for res in lanes { f.layout.lane_to(&f.terrain, res, 60 + 15 * round); }
        let more = 15 + failed.len() / 2;
        f.layout.grow(&f.terrain, rng(w), more);
        if round >= 6 {
            // Room is short near the middle: look further out.
            for &i in &failed { items[i].want.dist *= 1.25; }
        }
        f.layout.index_slots(&f.terrain, rng(w));
        pending = failed;
    }
    // Ground that holds what a firm needs and could not be reached: the founders found it where they settled.
    for i in 0..items.len() {
        if items[i].lot.is_some() { continue; }
        let Some(res) = items[i].want.res else { continue };
        let mut plain = items[i].want.clone();
        plain.res = None;
        if let Some(l) = f.layout.place(&f.terrain, &plain) {
            let rect = f.layout.lots[l].rect;
            for y in rect.y..rect.y + rect.h { for x in rect.x..rect.x + rect.w { if let Some(k) = f.terrain.ix(x, y) { f.terrain.res[k] |= 1 << res; } } }
            items[i].lot = Some(l);
        }
    }

    // Land left for the town to grow on: lots inside and toward the edge with nothing on them yet.
    let built = items.iter().filter(|i| i.lot.is_some()).count();
    let vacant = ((built as f32 * 0.16).round() as usize).max(4);
    for _ in 0..vacant {
        let d = (w.rng.int(3, 6), w.rng.int(3, 6));
        let dist = r * 1.1 * w.rng.f32().sqrt();
        let want = Want { dims: vec![d, (3, 3)], dist, res: None, res_share: 0.0 };
        if let Some(l) = f.layout.place(&f.terrain, &want) { items.push(Item { what: What::Vacant, want, lot: Some(l) }); }
    }
    // The wilds: for each resource, open country beyond the town where it can be gathered.
    for res in 0..codex.resources.len().min(32) {
        let d = (w.rng.int(5, 9), w.rng.int(5, 9));
        let want = Want { dims: vec![d], dist: r * 1.1, res: Some(res), res_share: 0.35 };
        if let Some(l) = f.layout.wild_lot(&f.terrain, &mut w.rng, res, r * 1.1, d) { items.push(Item { what: What::Wilds(res), want, lot: Some(l) }); }
    }
    let unplaced = items.iter().filter(|i| i.lot.is_none()).count();
    w.chronicle("land", format!("The town is founded on {} ground, about a first crossing.", match f.terrain.form.name().as_str() { "plain" => "open plain".to_string(), n => n.to_string() }));
    if unplaced > 0 { w.chronicle("land", format!("At the founding no room was found for {unplaced} of the buildings planned.")); }
    f.lot_item = vec![usize::MAX; f.layout.lots.len()];
    for (i, it) in items.iter().enumerate() { if let Some(l) = it.lot { f.lot_item[l] = i; } }
    f.items = items;
}

// ------------------------------------------------------------ 3. districts

/// Quarters by the great roads, wards within them by where their lots lie; each made a jurisdiction.
pub fn districts(w: &mut World, f: &mut Founding) {
    let lots = &f.layout.lots;
    let n = lots.len();
    let leaves = ((5.5 * (f.pop as f32 / 1000.0).sqrt()).round() as usize).clamp(2, 16).min(n.max(1));
    let nq = if leaves <= 3 { 1 } else if leaves <= 9 { 2 } else { 3 };
    let c = f.layout.centre;
    let pos: Vec<(f32, f32)> = lots.iter().map(|l| { let (x, y) = l.rect.centre(); (x as f32, y as f32) }).collect();
    let tau = std::f32::consts::TAU;
    // Quarters: equal shares of the lots by bearing from the crossing, their bounds moved onto a great road where one is near.
    let a0 = f.layout.arterials.first().copied().unwrap_or(0.0);
    let bearing: Vec<f32> = pos.iter().map(|p| ((p.1 - c.1 as f32).atan2(p.0 - c.0 as f32) - a0).rem_euclid(tau)).collect();
    let mut quarter = vec![0usize; n];
    if nq > 1 && n > 0 {
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| bearing[*a].total_cmp(&bearing[*b]));
        let roads: Vec<f32> = f.layout.arterials.iter().map(|a| (a - a0).rem_euclid(tau)).collect();
        let mut bounds = Vec::new();
        for q in 1..nq {
            let mut b = bearing[order[(q * n / nq).min(n - 1)]];
            if let Some(near) = roads.iter().copied().filter(|r| *r > 0.05).min_by(|x, y| (x - b).abs().total_cmp(&(y - b).abs())) { if (near - b).abs() < 0.6 { b = near; } }
            bounds.push(b);
        }
        bounds.sort_by(|a, b| a.total_cmp(b));
        for i in 0..n { quarter[i] = bounds.iter().filter(|b| bearing[i] >= **b).count(); }
    }
    // Wards: compact groups of lots within each quarter (the oldest lot seeds the first).
    let mut ward_of = vec![0usize; n];
    let mut ward_quarter = Vec::new();
    let mut next = 0;
    for q in 0..nq {
        let mine: Vec<usize> = (0..n).filter(|i| quarter[*i] == q).collect();
        if mine.is_empty() { continue; }
        let m = (leaves / nq + if q < leaves % nq { 1 } else { 0 }).clamp(1, mine.len());
        let mut seeds: Vec<(f32, f32)> = Vec::new();
        let first = *mine.iter().min_by_key(|i| lots[**i].age).unwrap_or(&mine[0]);
        seeds.push(pos[first]);
        while seeds.len() < m {
            let far = mine.iter().copied().max_by(|a, b| {
                let da = seeds.iter().map(|s| (pos[*a].0 - s.0).powi(2) + (pos[*a].1 - s.1).powi(2)).fold(f32::MAX, f32::min);
                let db = seeds.iter().map(|s| (pos[*b].0 - s.0).powi(2) + (pos[*b].1 - s.1).powi(2)).fold(f32::MAX, f32::min);
                da.total_cmp(&db)
            });
            match far { Some(i) => seeds.push(pos[i]), None => break }
        }
        let mut assign = vec![0usize; mine.len()];
        for _ in 0..8 {
            for (k, &i) in mine.iter().enumerate() {
                assign[k] = (0..seeds.len()).min_by(|a, b| { let d = |s: &(f32, f32)| (pos[i].0 - s.0).powi(2) + (pos[i].1 - s.1).powi(2); d(&seeds[*a]).total_cmp(&d(&seeds[*b])) }).unwrap_or(0);
            }
            for (s, seed) in seeds.iter_mut().enumerate() {
                let (mut sx, mut sy, mut cnt) = (0.0, 0.0, 0.0);
                for (k, &i) in mine.iter().enumerate() { if assign[k] == s { sx += pos[i].0; sy += pos[i].1; cnt += 1.0; } }
                if cnt > 0.0 { *seed = (sx / cnt, sy / cnt); }
            }
        }
        // Wards left empty are dropped; the rest numbered in order.
        let mut map = vec![usize::MAX; seeds.len()];
        for (k, &i) in mine.iter().enumerate() {
            let s = assign[k];
            if map[s] == usize::MAX { map[s] = next; next += 1; ward_quarter.push(q); }
            ward_of[i] = map[s];
        }
    }
    // The jurisdictions.
    let mut used: Vec<String> = vec![w.town_name.to_lowercase()];
    let mut quarters = Vec::new();
    if nq > 1 {
        for _ in 0..nq {
            let name = names::unique(w, &mut used, "");
            quarters.push(crate::gov::create_jurisdiction(w, &name, Some(f.town)));
        }
    }
    let mut wards = Vec::new();
    for q in ward_quarter.iter() {
        let parent = quarters.get(*q).copied().unwrap_or(f.town);
        let name = names::unique(w, &mut used, "");
        wards.push(crate::gov::create_jurisdiction(w, &name, Some(parent)));
    }
    if wards.is_empty() { let name = names::unique(w, &mut used, ""); wards.push(crate::gov::create_jurisdiction(w, &name, Some(f.town))); }
    f.wards = wards;
    f.quarters = quarters;
    f.lot_ward = ward_of;
}

// ------------------------------------------------------------ 4. who owns what, who lives where

/// Choose an index from `weights` (all >= 0) in proportion; None if all are 0.
fn weighted(rng: &mut Rng, weights: &[f32]) -> Option<usize> {
    let total: f32 = weights.iter().sum();
    if total <= 0.0 { return None; }
    let mut x = rng.range(0.0, total);
    for (i, v) in weights.iter().enumerate() { if x < *v { return Some(i); } x -= v; }
    weights.iter().rposition(|v| *v > 0.0)
}

/// Owners for the firms, holders for their premises, owners and occupants for the dwellings. All by draws in which
/// the richer are likelier to own and to own more; nothing assigns a pattern.
pub fn tenure(w: &mut World, f: &mut Founding) {
    let n = f.folk.len();
    let wealth: Vec<f32> = f.folk.iter().map(|x| x.wealth).collect();
    // Firms: an owner household for each, likelier the richer and the more hands it has free; larger firms now and
    // then with partners.
    let mut free: Vec<usize> = f.folk.iter().map(|x| x.working()).collect();
    f.owners = Vec::with_capacity(f.plans.len());
    f.holds = Vec::with_capacity(f.plans.len());
    for p in 0..f.plans.len() {
        let placed = (0..f.plans[p].sites.len()).filter(|s| f.items.iter().any(|it| it.what == What::Site(p, *s) && it.lot.is_some())).count();
        if placed == 0 { f.owners.push(Vec::new()); f.holds.push(Vec::new()); continue; }
        let weights: Vec<f32> = (0..n).map(|h| if f.folk[h].adults() == 0 { 0.0 } else if free[h] > 0 { wealth[h] } else { 0.03 * wealth[h] }).collect();
        let Some(main) = weighted(rng(w), &weights) else { f.owners.push(Vec::new()); f.holds.push(Vec::new()); continue };
        if free[main] > 0 { free[main] -= 1; }
        let mut owners = vec![main];
        if f.plans[p].stations() >= 4 && w.rng.chance(0.3) {
            for _ in 0..w.rng.int(1, 2) {
                let weights: Vec<f32> = (0..n).map(|h| if owners.contains(&h) || f.folk[h].adults() == 0 { 0.0 } else { wealth[h].powf(1.5) }).collect();
                if let Some(o) = weighted(rng(w), &weights) { owners.push(o); }
            }
        }
        let mut holds = Vec::new();
        for s in &f.plans[p].sites {
            let class = w.codex.building(s.kind).class;
            let u = w.rng.f32();
            let hold = if class != BuildingClass::Ground && s.stations() <= 3 && u < 0.2 {
                let weights: Vec<f32> = (0..n).map(|h| if owners.contains(&h) || f.folk[h].adults() == 0 { 0.0 } else { wealth[h] * wealth[h] }).collect();
                weighted(rng(w), &weights).map(Hold::Leased).unwrap_or(Hold::Firm)
            } else if owners.len() > 1 || u < 0.45 { Hold::Firm } else { Hold::Household(main) };
            holds.push(hold);
        }
        f.owners.push(owners);
        f.holds.push(holds);
    }

    // Dwellings. A few households stay with kin or lodge by the night; the rest need a unit.
    let placed: Vec<bool> = (0..f.homes.len()).map(|k| f.items.iter().any(|it| it.what == What::Home(k) && it.lot.is_some())).collect();
    let mut dwell = vec![Dwell::Nowhere; n];
    let rooms: u32 = f.plans.iter().flat_map(|p| p.sites.iter()).filter(|s| w.codex.building(s.kind).class == BuildingClass::Lodging).map(|s| plan::units_of(w.codex.building(s.kind), s.dims, s.storeys)).sum();
    let mut order: Vec<usize> = (0..n).collect();
    w.rng.shuffle(&mut order);
    let guests_wanted = (n as f32 * 0.012).round() as usize;
    let lodgers_wanted = ((n as f32 * 0.01).round() as usize).min(rooms as usize / 2);
    let (mut guests, mut lodgers) = (0, 0);
    for &h in &order {
        let fk = &f.folk[h];
        let young = fk.members.len() <= 2 && fk.head_age() < 35.0 && fk.members.iter().all(|m| m.age >= ADULT_AGE);
        if !young { continue; }
        if guests < guests_wanted {
            if let Some(host) = fk.kin_of { if dwell[host] == Dwell::Nowhere || matches!(dwell[host], Dwell::Unit { .. }) { dwell[h] = Dwell::Guest(host); guests += 1; continue; } }
        }
        if lodgers < lodgers_wanted && fk.members.len() == 1 { dwell[h] = Dwell::Lodger; lodgers += 1; }
    }
    // Units on offer, and how many households need one.
    let mut singles: Vec<usize> = (0..f.homes.len()).filter(|k| placed[*k] && f.homes[*k].units <= 1).collect();
    let blocks: Vec<usize> = (0..f.homes.len()).filter(|k| placed[*k] && f.homes[*k].units > 1).collect();
    let needing: Vec<usize> = (0..n).filter(|h| dwell[*h] == Dwell::Nowhere).collect();
    // Owner-occupiers: about half to two thirds of those needing a home, the richer likelier; the better houses go to the richer of them.
    let share = w.rng.range(0.45, 0.68);
    let n_own = ((needing.len() as f32 * share).round() as usize).min(singles.len());
    let mut pool: Vec<usize> = needing.clone();
    let mut owners_occ = Vec::new();
    for _ in 0..n_own {
        let weights: Vec<f32> = pool.iter().map(|h| wealth[*h].powf(1.2)).collect();
        let Some(k) = weighted(rng(w), &weights) else { break };
        owners_occ.push(pool.swap_remove(k));
    }
    let mut keyed: Vec<(usize, f32)> = owners_occ.iter().map(|h| (*h, wealth[*h] * w.rng.range(0.7, 1.3))).collect();
    keyed.sort_by(|a, b| b.1.total_cmp(&a.1));
    let owners_occ: Vec<usize> = keyed.into_iter().map(|x| x.0).collect();
    singles.sort_by(|a, b| (f.homes[*b].quality * f.homes[*b].dims.0 as f32 * f.homes[*b].dims.1 as f32).total_cmp(&(f.homes[*a].quality * f.homes[*a].dims.0 as f32 * f.homes[*a].dims.1 as f32)));
    f.home_owner = vec![usize::MAX; f.homes.len()];
    let mut taken_singles = vec![false; f.homes.len()];
    for (i, &h) in owners_occ.iter().enumerate() {
        let k = singles[i];
        f.home_owner[k] = h;
        taken_singles[k] = true;
        dwell[h] = Dwell::Unit { home: k, unit: 0, owned: true };
    }
    // Everything else is let, by landlords drawn with a strong lean to the rich (some own several).
    let mut let_units: Vec<(usize, usize)> = Vec::new();
    for &k in singles.iter().filter(|k| !taken_singles[**k]).chain(blocks.iter()) {
        let weights: Vec<f32> = (0..n).map(|h| if f.folk[h].adults() == 0 { 0.0 } else { wealth[h] * wealth[h] }).collect();
        let owner = weighted(rng(w), &weights).unwrap_or(0);
        f.home_owner[k] = owner;
        for u in 0..f.homes[k].units as usize { let_units.push((k, u)); }
    }
    w.rng.shuffle(&mut let_units);
    // A landlord without a roof of their own lives in one of their own units.
    let mut used = vec![false; let_units.len()];
    for (i, &(k, u)) in let_units.iter().enumerate() {
        let owner = f.home_owner[k];
        if pool.contains(&owner) && dwell[owner] == Dwell::Nowhere {
            dwell[owner] = Dwell::Unit { home: k, unit: u, owned: true };
            used[i] = true;
            pool.retain(|h| *h != owner);
        }
    }
    // Tenants for the rest.
    let mut next = 0;
    for h in pool {
        while next < let_units.len() && used[next] { next += 1; }
        if next >= let_units.len() { break; }
        let (k, u) = let_units[next];
        used[next] = true;
        dwell[h] = Dwell::Unit { home: k, unit: u, owned: false };
    }
    // Anyone still without a unit (the stock fell short) stays with kin, or a neighbour, as guests.
    for h in 0..n {
        if dwell[h] != Dwell::Nowhere { continue; }
        let host = f.folk[h].kin_of.filter(|k| matches!(dwell[*k], Dwell::Unit { .. })).or_else(|| {
            let start = w.rng.index(n.max(1));
            (0..n).map(|i| (start + i) % n).find(|k| *k != h && matches!(dwell[*k], Dwell::Unit { .. }))
        });
        if let Some(host) = host { dwell[h] = Dwell::Guest(host); }
    }
    // Guests whose hosts turned out to have no roof of their own move in with someone who has one.
    for h in 0..n {
        if let Dwell::Guest(host) = dwell[h] {
            if !matches!(dwell[host], Dwell::Unit { .. }) {
                dwell[h] = (0..n).find(|k| *k != h && matches!(dwell[*k], Dwell::Unit { .. })).map(Dwell::Guest).unwrap_or(Dwell::Nowhere);
            }
        }
    }
    f.dwell = dwell;
}

// ------------------------------------------------------------ 5. the world itself

/// The map, the parcels and what stands on them, the places.
pub fn build(w: &mut World, f: &mut Founding) {
    let (mw, mh) = (f.terrain.w, f.terrain.h);
    let mut map = Map::blank(mw, mh);
    for i in 0..(mw * mh) as usize {
        map.height[i] = (f.terrain.height[i] * 127.0).round().clamp(-128.0, 127.0) as i8;
        map.ground[i] = f.terrain.ground[i];
        map.road[i] = f.layout.road[i];
    }
    map.centre = f.layout.centre;
    w.map = map;
    let codex = w.codex.clone();
    // The firms, with their owners.
    f.firm_ids = vec![None; f.plans.len()];
    for p in 0..f.plans.len() {
        if f.owners[p].is_empty() { continue; }
        let surname = f.folk[f.owners[p][0]].surname.clone();
        let kind = &codex.building(f.plans[p].sites[0].kind).name;
        let name = if f.owners[p].len() > 1 { format!("{} and {} {}", surname, f.folk[f.owners[p][1]].surname, kind) } else { format!("{surname} {kind}") };
        let mut shares: Vec<(Owner, f32)> = Vec::new();
        for (k, o) in f.owners[p].iter().enumerate() { shares.push((Owner::Household(f.hh[*o]), if k == 0 { w.rng.range(0.5, 0.8) } else { w.rng.range(0.1, 0.4) })); }
        f.firm_ids[p] = Some(economy::found_firm(w, &name, FirmKind::Private, shares, None));
    }
    // Resources: how much of each a tile of ground holds - two years' working of it at the founding plan's pace
    // for what comes back, six for a seam.
    let density: Vec<f32> = (0..codex.resources.len()).map(|r| planner::tile_stock(&codex, ResourceId(r as u16))).collect();
    let town = f.town;
    let town_name = w.town_name.clone();
    f.lot_parcel = vec![None; f.layout.lots.len()];
    f.item_building = vec![None; f.items.len()];
    let base_land = codex.base_wage.max(0.01) * 3.0;
    for l in 0..f.layout.lots.len() {
        let lot = f.layout.lots[l];
        let item = f.lot_item[l];
        let Some(what) = f.items.get(item).map(|i| i.what) else { continue };
        let jur = f.wards[f.lot_ward[l].min(f.wards.len() - 1)];
        let owner = match what {
            What::Heart | What::Civic(_) => Owner::State(town),
            What::Site(p, s) => match f.holds[p].get(s) { Some(Hold::Household(h)) => Owner::Household(f.hh[*h]), Some(Hold::Leased(h)) => Owner::Household(f.hh[*h]), _ => f.firm_ids[p].map(Owner::Firm).unwrap_or(Owner::State(town)) },
            What::Home(k) => f.home_owner.get(k).filter(|h| **h != usize::MAX).map(|h| Owner::Household(f.hh[*h])).unwrap_or(Owner::State(town)),
            What::Vacant => if w.rng.chance(0.3) { let weights: Vec<f32> = f.folk.iter().map(|x| if x.adults() > 0 { x.wealth * x.wealth } else { 0.0 }).collect(); weighted(rng(w), &weights).map(|h| Owner::Household(f.hh[h])).unwrap_or(Owner::State(town)) } else { Owner::State(town) },
            What::Wilds(_) => Owner::None,
            What::Field => Owner::State(town),
        };
        // A site of a firm that could not be founded stands empty, the town's.
        let owner = if let What::Site(p, _) = what { if f.firm_ids[p].is_none() { Owner::State(town) } else { owner } } else { owner };
        if what == What::Heart && !codex.building_known(codex.landmarks.square) {
            // An open square with no works on it: a place, not a parcel.
            let pl = w.add_place(PlaceKind::Square, &format!("the {town_name} Crossing"), lot.door, lot.rect, jur, true, true);
            f.heart_place = Some(pl);
            continue;
        }
        let p = w.add_parcel(lot.rect, jur, owner);
        f.lot_parcel[l] = Some(p);
        let dist = f.layout.dist(lot.door) / f.radius.max(1.0);
        let road = f.layout.ix(lot.door.0, lot.door.1).map(|i| f.layout.road[i] as f32 / 255.0).unwrap_or(0.0);
        {
            let pc = &mut w.parcels[p.ix()];
            pc.door = lot.door;
            pc.land_value = lot.rect.area() as f32 * base_land * (1.6 - dist).clamp(0.25, 1.6) * (0.6 + 0.4 * road);
            for (ri, d) in density.iter().enumerate().take(32) {
                let mut count = 0;
                for y in lot.rect.y..lot.rect.y + lot.rect.h { for x in lot.rect.x..lot.rect.x + lot.rect.w { if f.terrain.has_res(x, y, ri) { count += 1; } } }
                if count > 0 { let cap = count as f32 * d; pc.resources.push(Deposit { res: ResourceId(ri as u16), amount: cap, cap }); }
            }
        }
        let (kind, storeys, name) = match what {
            What::Heart => (codex.landmarks.square, 1, format!("the {town_name} {}", codex.building(codex.landmarks.square).name)),
            What::Civic(b) => (b, 1, format!("the {town_name} {}", codex.building(b).name)),
            What::Site(pi, si) => {
                if f.firm_ids[pi].is_none() { continue; }
                let s = &f.plans[pi].sites[si];
                (s.kind, s.storeys, format!("the {} {}", f.folk[f.owners[pi][0]].surname, codex.building(s.kind).name))
            }
            What::Home(k) => {
                let h = &f.homes[k];
                let who = f.home_owner.get(k).filter(|o| **o != usize::MAX).map(|o| f.folk[*o].surname.clone()).unwrap_or_else(|| town_name.clone());
                (h.kind, h.storeys, format!("the {who} {}", codex.building(h.kind).name))
            }
            _ => continue,
        };
        let Some(b) = w.add_building(kind, p, &name, storeys) else { continue };
        f.item_building[item] = Some(b);
        match what {
            What::Heart => f.heart_place = Some(w.buildings[b.ix()].place),
            What::Civic(t) if t == codex.landmarks.hall => { if f.hall.is_none() { f.hall = Some(b); } }
            What::Civic(t) if t == codex.landmarks.watch_house => { if f.watch_house.is_none() { f.watch_house = Some(b); } }
            _ => {}
        }
    }
    // A street place for each ward, at the door nearest the middle of its lots.
    for (k, &jur) in f.wards.iter().enumerate() {
        let mine: Vec<usize> = (0..f.layout.lots.len()).filter(|l| f.lot_ward[*l] == k).collect();
        if mine.is_empty() { continue; }
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        let (mut sx, mut sy) = (0i64, 0i64);
        for &l in &mine { let r = f.layout.lots[l].rect; x0 = x0.min(r.x); y0 = y0.min(r.y); x1 = x1.max(r.x + r.w); y1 = y1.max(r.y + r.h); let c = r.centre(); sx += c.0 as i64; sy += c.1 as i64; }
        let mid = ((sx / mine.len() as i64) as i32, (sy / mine.len() as i64) as i32);
        let door = mine.iter().map(|l| f.layout.lots[*l].door).min_by_key(|d| (d.0 - mid.0).pow(2) + (d.1 - mid.1).pow(2)).unwrap_or(mid);
        let name = format!("the streets of {}", w.polity.jurisdictions[jur.ix()].name);
        let pl = w.add_place(PlaceKind::Street, &name, door, Rect::new(x0, y0, x1 - x0, y1 - y0), jur, true, true);
        w.map.streets.push((jur, pl));
    }
    let heart = match f.heart_place {
        Some(h) => h,
        None => {
            let jur = f.wards[0];
            w.add_place(PlaceKind::Square, &format!("the {town_name} Crossing"), f.layout.centre, Rect::new(f.layout.centre.0 - 1, f.layout.centre.1 - 1, 3, 3), jur, true, true)
        }
    };
    f.heart_place = Some(heart);
    w.map.heart = heart;
    // Gates, where the great roads leave the map; wilds where resources lie beyond the town.
    let nearest_ward = |f: &Founding, p: (i32, i32)| -> JurId {
        let l = (0..f.layout.lots.len()).min_by_key(|l| { let d = f.layout.lots[*l].door; (d.0 - p.0).pow(2) + (d.1 - p.1).pow(2) });
        l.map(|l| f.wards[f.lot_ward[l].min(f.wards.len() - 1)]).unwrap_or(f.wards[0])
    };
    let gates = f.layout.gates.clone();
    for (i, g) in gates.iter().enumerate() {
        let jur = nearest_ward(f, *g);
        let name = names::gate_name(w, i);
        let pl = w.add_place(PlaceKind::Gate, &name, *g, Rect::new(g.0, g.1, 1, 1), jur, true, true);
        w.map.gates.push(pl);
    }
    for it in 0..f.items.len() {
        let What::Wilds(res) = f.items[it].what else { continue };
        let Some(l) = f.items[it].lot else { continue };
        let lot = f.layout.lots[l];
        let jur = f.wards[f.lot_ward[l].min(f.wards.len() - 1)];
        let name = format!("the {} wilds", codex.resources[res].name);
        w.add_place(PlaceKind::Wilds, &name, lot.rect.centre(), lot.rect, jur, true, true);
    }
}

// ------------------------------------------------------------ 6. households and people

/// What a day costs a person to live at the subsistence standard, in coins at the base prices.
pub fn living_cost(w: &World, plan: &planner::Plan) -> f32 { (plan.subsistence / 1000.0).max(0.5) * w.codex.base_wage.max(0.01) }

/// Rent a day for a unit of a building (a fair return on what it cost, and its upkeep).
pub fn rent_for(w: &World, b: BuildingId) -> f32 {
    let bd = &w.buildings[b.ix()];
    let per_unit = bd.value / bd.units.len().max(1) as f32;
    let t = w.codex.building(bd.kind);
    (per_unit * (0.14 + t.upkeep) / DAYS_PER_YEAR as f32).max(0.01)
}

/// House everyone as planned, then make the people.
pub fn settle(w: &mut World, f: &mut Founding) {
    let n = f.folk.len();
    let home_building: Vec<Option<BuildingId>> = (0..f.homes.len()).map(|k| f.items.iter().position(|it| it.what == What::Home(k)).and_then(|i| f.item_building[i])).collect();
    let mut occupied: Vec<Vec<bool>> = home_building.iter().map(|b| vec![false; b.map(|b| w.buildings[b.ix()].units.len()).unwrap_or(0)]).collect();
    for h in 0..n {
        let Dwell::Unit { home, unit, owned } = f.dwell[h] else { continue };
        let Some(b) = home_building[home] else { f.dwell[h] = Dwell::Nowhere; continue };
        let Some(&u) = w.buildings[b.ix()].units.get(unit) else { f.dwell[h] = Dwell::Nowhere; continue };
        let rent = rent_for(w, b) * w.rng.range(0.9, 1.15);
        let ok = if owned { housing::move_in(w, f.hh[h], u, None) } else { housing::move_in(w, f.hh[h], u, Some(rent)) };
        if ok { occupied[home][unit] = true; } else { f.dwell[h] = Dwell::Nowhere; }
    }
    // What stands empty is on offer.
    for (k, b) in home_building.iter().enumerate() {
        let Some(b) = *b else { continue };
        let rent = rent_for(w, b);
        let units = w.buildings[b.ix()].units.clone();
        for (i, u) in units.iter().enumerate() {
            if occupied[k][i] { continue; }
            w.units[u.ix()].tenure = Tenure::Vacant;
            w.units[u.ix()].ask = rent * w.rng.range(0.95, 1.2);
            if !w.housing.to_let.contains(u) { w.housing.to_let.push(*u); }
        }
    }
    // Leases carry the asking rent too.
    for u in 0..w.units.len() { if let Tenure::Lease { rent, .. } = w.units[u].tenure { if w.units[u].kind == UnitKind::Dwelling { w.units[u].ask = rent; } } }
}

/// Lodging premises let their rooms by the night; the founding's lodgers take one each; guests move in with their hosts.
pub fn lodge(w: &mut World, f: &mut Founding) {
    let mut rooms: Vec<UnitId> = Vec::new();
    for p in 0..f.plans.len() {
        let Some(firm) = f.firm_ids[p] else { continue };
        for s in 0..f.plans[p].sites.len() {
            let Some(b) = f.items.iter().position(|it| it.what == What::Site(p, s)).and_then(|i| f.item_building[i]) else { continue };
            if w.building_type(b).class != BuildingClass::Lodging { continue; }
            let night = w.codex.recipe(f.plans[p].sites[s].lines[0].recipe).outputs.first().map(|o| o.0);
            let price = night.map(|g| w.codex.good(g).base_price).unwrap_or(w.codex.base_wage);
            let _ = firm;
            for u in w.buildings[b.ix()].units.clone() {
                if w.units[u.ix()].kind != UnitKind::Room { continue; }
                w.units[u.ix()].tenure = Tenure::Nightly;
                w.units[u.ix()].ask = price;
                rooms.push(u);
                if !w.housing.to_let.contains(&u) { w.housing.to_let.push(u); }
            }
        }
    }
    let mut next = 0;
    for h in 0..f.folk.len() {
        match f.dwell[h] {
            Dwell::Lodger => {
                if next < rooms.len() && housing::take_room(w, f.hh[h], rooms[next]) { w.housing.to_let.retain(|x| *x != rooms[next]); next += 1; } else { f.dwell[h] = Dwell::Nowhere; }
            }
            Dwell::Guest(host) => { if !housing::take_in(w, f.hh[host], f.hh[h]) { f.dwell[h] = Dwell::Nowhere; } }
            _ => {}
        }
    }
    // Lodgers turned away and guests without hosts: anyone with a roof takes them in.
    for h in 0..f.folk.len() {
        if f.dwell[h] != Dwell::Nowhere || w.households[f.hh[h].ix()].housing != Housing::Rough { continue; }
        let n = f.folk.len();
        let start = w.rng.index(n);
        for i in 0..n {
            let k = (start + i) % n;
            if k != h && matches!(w.households[f.hh[k].ix()].housing, Housing::Unit { .. }) && housing::take_in(w, f.hh[k], f.hh[h]) { f.dwell[h] = Dwell::Guest(k); break; }
        }
    }
}

/// The people, at home, with their kin tied.
pub fn populate(w: &mut World, f: &mut Founding) {
    f.people = Vec::with_capacity(f.folk.len());
    for h in 0..f.folk.len() {
        let taste: Taste = [w.rng.range(-1.0, 1.0), w.rng.range(-1.0, 1.0), w.rng.range(-1.0, 1.0), w.rng.range(-1.0, 1.0)];
        let folk = f.folk[h].clone();
        let ids = people::people_of(w, f.hh[h], &folk, taste);
        f.people.push(ids);
    }
    for h in 0..f.folk.len() {
        if let Some(parents) = f.folk[h].kin_of { let (c, p) = (f.people[h][0], f.people[parents][0]); people::tie_kin(w, c, p); }
    }
    // Some who are not engaged now have worked at a craft before.
    let crafts: Vec<SkillId> = w.codex.skills.iter().map(|s| s.id).filter(|s| *s != w.codex.common).collect();
    if crafts.is_empty() { return; }
    let day = w.day();
    for p in 0..w.persons.len() {
        if w.persons[p].age_on(day) < ADULT_AGE || !w.rng.chance(0.25) { continue; }
        let s = crafts[w.rng.index(crafts.len())];
        let m = w.rng.gauss(0.35, 0.15).clamp(0.05, 0.9);
        w.persons[p].skills.push((s, m));
    }
}

// ------------------------------------------------------------ 7. firms at work

/// The weekday mask of the customary working days.
pub fn work_mask(c: &crate::codex::Codex) -> u8 {
    let mut m = 0u8;
    for d in 0..7u8 { if !c.culture.rest_days.contains(&d) { m |= 1 << d; } }
    if m == 0 { Terms::ALL_DAYS } else { m }
}
/// A rota: every day of the week covered, each hand off on as many days as custom rests, the days off turning.
fn rota_mask(c: &crate::codex::Codex, k: usize) -> u8 {
    let off = 7 - plan::working_days(c) as usize;
    let mut m = Terms::ALL_DAYS;
    for j in 0..off { m &= !(1 << ((k + j * 3) % 7)); }
    m
}
fn slot_of(hour: f32) -> u8 { ((hour.rem_euclid(24.0) * SLOTS_PER_HOUR as f32).round() as u32 % SLOTS_PER_DAY) as u8 }

/// When the hands of a line stand at their stations: the working day for things made; for a service, from a little
/// before its customers come - and where they keep coming late into the evening, a second watch that runs to
/// their last hour. Returns (first watch, second watch, is a service).
fn shift_start(w: &World, r: RecipeId) -> (u8, Option<u8>, bool) {
    let c = &w.codex;
    let (from, _) = w.work_hours();
    let Some(out) = c.recipe(r).outputs.first().map(|o| o.0) else { return (slot_of(from), None, false) };
    if c.good(out).class != GoodClass::Service { return (slot_of(from), None, false); }
    let windows: Vec<(f32, f32)> = c.practices.iter().filter(|p| p.inputs.iter().any(|(g, _)| *g == out)).map(|p| (p.from_hour, p.to_hour)).collect();
    if windows.is_empty() { return (slot_of(from), None, true); }
    let mut starts: Vec<f32> = windows.iter().map(|x| x.0).collect();
    starts.sort_by(|a, b| a.total_cmp(b));
    let h = starts[starts.len() / 2];
    let start = if h - 1.0 < from || h > 23.0 { from } else { h - 1.0 };
    // The last hour any of its customers may begin, as hours after the first watch begins.
    let last = windows.iter().map(|(a, b)| { let end = if b < a { b + 24.0 } else { *b }; end }).fold(0.0f32, f32::max);
    let late = if last - start > 10.0 { Some(slot_of(last - 8.0)) } else { None };
    (slot_of(start), late, true)
}

/// What an hour of a craft is paid at the founding: the base wage, more for crafts that take longer to learn.
pub fn craft_wage(w: &World, s: SkillId) -> f32 {
    let learn = w.codex.skills.get(s.ix()).map(|d| d.learn_days).unwrap_or(0.0);
    w.codex.base_wage.max(0.01) * (1.0 + 0.5 * (learn / 150.0).min(1.6))
}

/// One pair of hands wanted at a firm.
struct Post {
    firm: FirmId,
    skill: SkillId,
    terms: Terms,
}

/// The posts of a firm's lines: each line's stations shared among its crafts by their hours.
fn posts_of(w: &World, firm: FirmId, rota: &mut usize) -> Vec<Post> {
    let mut out = Vec::new();
    let lines = w.firms[firm.ix()].lines.clone();
    for l in lines {
        let r = w.codex.recipe(l.recipe);
        let total: f32 = r.labour.iter().map(|x| x.1.max(0.0)).sum::<f32>().max(1e-3);
        let n = l.stations as usize;
        let mut alloc: Vec<(SkillId, usize, f32)> = r.labour.iter().map(|(s, h)| { let x = n as f32 * h.max(0.0) / total; (*s, x.floor() as usize, x - x.floor()) }).collect();
        let mut left = n.saturating_sub(alloc.iter().map(|a| a.1).sum());
        while left > 0 {
            let Some(i) = (0..alloc.len()).max_by(|a, b| alloc[*a].2.total_cmp(&alloc[*b].2)) else { break };
            alloc[i].1 += 1;
            alloc[i].2 = -1.0;
            left -= 1;
        }
        let (first, late, service) = shift_start(w, l.recipe);
        let fresh = crate::economy::book::fresh_daily(w, r);
        for (s, k, _) in alloc {
            for j in 0..k {
                let days = if service || fresh { *rota += 1; rota_mask(&w.codex, *rota) } else { work_mask(&w.codex) };
                let from = match late { Some(l) if j % 2 == 1 => l, _ => first };
                out.push(Post { firm, skill: s, terms: Terms::Standing { days, from, slots: 32 } });
            }
        }
    }
    out
}

/// Premises, lines, prices, wages, stock and coin for every firm.
pub fn equip(w: &mut World, f: &mut Founding) {
    let codex = w.codex.clone();
    let wd = plan::working_days(&codex) as f32;
    for p in 0..f.plans.len() {
        let Some(firm) = f.firm_ids[p] else { continue };
        for s in 0..f.plans[p].sites.len() {
            let Some(b) = f.items.iter().position(|it| it.what == What::Site(p, s)).and_then(|i| f.item_building[i]) else { continue };
            let site = f.plans[p].sites[s].clone();
            let st = site.stations() as usize;
            // Enough units for its stations.
            let kind = UnitKind::of_class(codex.building(site.kind).class);
            if let Some(uk) = kind { while w.buildings[b.ix()].units.len() < st { let q = codex.building(site.kind).quality; w.add_unit(b, uk, Tenure::Held, q); } }
            match f.holds[p][s] {
                Hold::Leased(_) => {
                    let rent = rent_for(w, b);
                    let units = w.buildings[b.ix()].units.clone();
                    for u in &units { w.units[u.ix()].tenure = Tenure::Vacant; w.units[u.ix()].ask = rent; }
                    let mut leased = 0;
                    for u in units.iter().take(st.max(1)) { if housing::lease(w, *u, firm, rent) { leased += 1; } }
                    if leased == 0 { economy::take_site(w, firm, b); }
                }
                _ => { economy::take_site(w, firm, b); }
            }
            for l in &site.lines {
                if let Err(e) = economy::add_line(w, firm, l.recipe, b, l.stations) { w.chronicle("land", format!("At the founding a line could not be set up: {e}.")); }
            }
        }
        // Prices about the base, wages about the craft's, stock for some days, coin for some weeks.
        let lines = w.firms[firm.ix()].lines.clone();
        let mut cost_day = 0.0f32;
        let mut turnover = 0.0f32;
        let days = w.rng.range(3.0, 6.0);
        for l in &lines {
            let r = codex.recipe(l.recipe).clone();
            let batches = l.stations as f32 * 8.0 / planner::batch_hours(&r).max(0.1);
            for (i, (g, _)) in r.outputs.iter().enumerate() {
                let base = codex.good(*g).base_price.max(0.01);
                let price = base * w.rng.range(0.95, 1.2);
                w.firms[firm.ix()].set_price(*g, price);
                let made = planner::mean_output(&codex, &r, i) * batches;
                turnover += made * base;
                if codex.good(*g).class != GoodClass::Service {
                    // A seasonal crop's makers hold what keeping it from its good seasons for its lean ones would
                    // have put by on this day of the year.
                    let store = if i == 0 { planner::kept_store(&codex, &r, w.day_of_year()) * r.outputs[0].1 * codex.yield_of.get(r.id.ix()).copied().unwrap_or(1.0) * batches * wd / 7.0 } else { 0.0 };
                    let q = made * w.rng.range(0.5, 2.0) + store;
                    economy::give_firm_stock(w, firm, *g, q);
                }
            }
            for (g, q) in &r.inputs {
                let need = planner::input_need(&codex, &r, *g, *q) * batches;
                cost_day += need * codex.good(*g).base_price;
                economy::give_firm_stock(w, firm, *g, need * days);
            }
            for (g, q) in &r.tools { economy::give_firm_stock(w, firm, *g, (q * l.stations as f32 * 1.25).ceil()); }
            for (s, _) in &r.labour {
                if w.firms[firm.ix()].wage_of(*s).is_none() { let v = craft_wage(w, *s) * w.rng.range(0.92, 1.1); w.firms[firm.ix()].set_wage(*s, v); }
            }
            let wage = r.labour.first().map(|(s, _)| craft_wage(w, *s)).unwrap_or(codex.base_wage);
            cost_day += l.stations as f32 * 8.0 * wage;
        }
        let till = (cost_day.max(turnover * wd / 7.0)) * w.rng.range(14.0, 28.0);
        w.mint(Owner::Firm(firm), till.max(1.0), Door::Mint);
    }
}

/// Engage the hands: each firm's owner first (where its household has someone free), then every firm one post at a
/// time in turn, so that if hands run short no one recipe goes without. Returns posts left unfilled.
pub fn staff(w: &mut World, f: &mut Founding, agencies: &[(FirmId, u32, bool)]) -> u32 {
    let day = w.day();
    let mut pool: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE && p.age_on(day) < ELDER_AGE && p.jobs.is_empty()).map(|p| p.id).collect();
    w.rng.shuffle(&mut pool);
    let mut reserve: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ELDER_AGE && p.age_on(day) < 72.0 && p.jobs.is_empty()).map(|p| p.id).collect();
    w.rng.shuffle(&mut reserve);
    let common = w.codex.common;
    let (from, _) = w.work_hours();
    let mut rota = 0usize;
    // The agencies first: the watch in two watches a day, every day; the clerks on working days.
    for &(firm, n, watch) in agencies {
        for k in 0..n {
            let terms = if watch {
                rota += 1;
                Terms::Standing { days: rota_mask(&w.codex, rota), from: slot_of(from + if k % 2 == 1 { 8.0 } else { 0.0 }), slots: 32 }
            } else { Terms::Standing { days: work_mask(&w.codex), from: slot_of(from), slots: 32 } };
            let wage = w.firms[firm.ix()].wage_of(common).unwrap_or(w.codex.base_wage);
            let Some(p) = pool.pop() else { break };
            economy::engage(w, firm, p, common, terms, wage, false);
        }
        let short = (n as usize).saturating_sub(w.firms[firm.ix()].staff.len()) as u16;
        w.firms[firm.ix()].wanted.retain(|(s, _)| *s != common);
        if short > 0 { w.firms[firm.ix()].wanted.push((common, short)); }
    }
    // Every firm's posts.
    let mut posts: Vec<Vec<Post>> = Vec::new();
    for p in 0..f.plans.len() {
        let Some(firm) = f.firm_ids[p] else { posts.push(Vec::new()); continue };
        let mut list = posts_of(w, firm, &mut rota);
        // The owner takes the first post, if their household has anyone of working age free.
        let owner_h = f.owners[p][0];
        let free = f.people[owner_h].iter().copied().find(|q| { let x = &w.persons[q.ix()]; x.age_on(day) >= ADULT_AGE && x.age_on(day) < ELDER_AGE && x.jobs.is_empty() });
        if let (Some(o), false) = (free, list.is_empty()) {
            let post = list.remove(0);
            if economy::engage(w, firm, o, post.skill, post.terms, 0.0, true) {
                pool.retain(|x| *x != o);
                learn(w, o, post.skill, 0.72);
            } else { list.insert(0, post); }
        }
        posts.push(list);
    }
    let evening_from = slot_of(w.work_hours().0 + 8.0);
    let mut unfilled = 0u32;
    let mut round = 0;
    loop {
        let mut any = false;
        for p in 0..posts.len() {
            if round >= posts[p].len() { continue; }
            any = true;
            let post = &posts[p][round];
            let (firm, skill, terms) = (post.firm, post.skill, post.terms);
            let wage = w.firms[firm.ix()].wage_of(skill).unwrap_or(w.codex.base_wage);
            // Now and then an evening post is taken by someone already at work by day, if the hours allow.
            let evening = matches!(terms, Terms::Standing { from, .. } if from >= evening_from);
            let moonlight = if evening && w.rng.chance(0.25) { moonlighter(w, firm, terms, day) } else { None };
            let who = moonlight.or_else(|| pool.pop()).or_else(|| reserve.pop()).or_else(|| moonlighter(w, firm, terms, day));
            match who {
                Some(q) if economy::engage(w, firm, q, skill, terms, wage, false) => { learn(w, q, skill, 0.55); }
                _ => { unfilled += 1; let fm = &mut w.firms[firm.ix()]; match fm.wanted.iter_mut().find(|(s, _)| *s == skill) { Some(x) => x.1 += 1, None => fm.wanted.push((skill, 1)) } }
            }
        }
        if !any { break; }
        round += 1;
    }
    // The town's jobbing builders: of those still free, as many as keeping up what stands takes, the town's own
    // included, with half as many again for what is put up new, in each builder's craft. They hold no post: they
    // live by the day's work the owners post (`housing::works`).
    let (_, slots) = economy::book::work_slots(w);
    let work_days = (7 - w.codex.culture.rest_days.iter().filter(|d| **d < 7).count()).max(1) as f32;
    let day_hours = (slots as f32 / SLOTS_PER_HOUR as f32 * work_days / 7.0).max(1.0);
    let mut upkeep: Vec<(SkillId, f32)> = Vec::new();
    for b in 0..w.buildings.len() {
        let bd = &w.buildings[b];
        if !bd.standing { continue; }
        let up = housing::upkeep_cost(w, BuildingId(b as u32));
        if up.skill == common || up.hours <= 0.0 { continue; }
        match upkeep.iter_mut().find(|(s, _)| *s == up.skill) { Some(x) => x.1 += up.hours, None => upkeep.push((up.skill, up.hours)) }
    }
    for (skill, hours) in upkeep {
        let hands = (1.5 * hours / day_hours).round() as usize;
        let have = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE && p.mastery(skill) >= 0.25).count();
        for _ in have..hands {
            let Some(q) = pool.pop() else { break };
            learn(w, q, skill, 0.55);
        }
    }
    // A firm whose owners are not at work in it is managed by its first hand.
    for p in 0..f.plans.len() {
        let Some(firm) = f.firm_ids[p] else { continue };
        if w.firms[firm.ix()].manager.is_none() { w.firms[firm.ix()].manager = w.firms[firm.ix()].staff.first().copied(); }
    }
    // What each now earns in a day, as far as anyone can yet tell.
    for p in 0..w.persons.len() {
        let per = &w.persons[p];
        let mut daily = 0.0;
        for e in &per.jobs { daily += if e.owner { craft_wage(w, e.skill) * 1.2 } else { e.wage } * e.terms.hours_per_week() / 7.0; }
        w.persons[p].income.avg = daily;
    }
    unfilled
}

/// Someone already engaged elsewhere, but not here, whose hours leave room for these too (a few tried at random).
fn moonlighter(w: &mut World, firm: FirmId, terms: Terms, day: i32) -> Option<PersonId> {
    let n = w.persons.len();
    if n == 0 { return None; }
    (0..40).map(|_| PersonId(w.rng.index(n) as u32)).find(|q| {
        let x = &w.persons[q.ix()];
        x.present && x.age_on(day) >= ADULT_AGE && !x.jobs.is_empty() && x.jobs.len() < 2 && !x.jobs.iter().any(|e| e.firm == firm || e.terms.clashes(&terms, day))
    })
}

/// Mastery of a craft for someone engaged in it (common labour needs none).
fn learn(w: &mut World, p: PersonId, s: SkillId, mean: f32) {
    if s == w.codex.common { return; }
    let m = w.rng.gauss(mean, 0.17).clamp(0.15, 1.0);
    let per = &mut w.persons[p.ix()];
    match per.skills.iter_mut().find(|(k, _)| *k == s) { Some(x) => x.1 = x.1.max(m), None => per.skills.push((s, m)) }
}

// ------------------------------------------------------------ 8. purses, larders, kit, friends, sellers

pub fn provision(w: &mut World, f: &mut Founding, plan: &planner::Plan) {
    let codex = w.codex.clone();
    let living = living_cost(w, plan);
    let n = f.folk.len();
    // Purses: some weeks' living, more for the richer.
    for h in 0..n {
        let members = f.people[h].len() as f32;
        let weeks = (3.0 * f.folk[h].wealth).clamp(0.4, 60.0);
        let coin = members * living * 7.0 * weeks;
        w.mint(Owner::Household(f.hh[h]), coin, Door::Mint);
    }
    // Larders: a week or two of what the everyday practices use up at home.
    let mut per_person = vec![0.0f32; codex.goods.len()];
    for (pi, p) in codex.practices.iter().enumerate() {
        let s = plan.sessions.get(pi).copied().unwrap_or(0.0);
        if s <= 0.0 || matches!(p.venue, Venue::At(_)) { continue; }
        for (g, q) in &p.inputs { if codex.good(*g).class != GoodClass::Service { per_person[g.ix()] += s * q; } }
    }
    for h in 0..n {
        let members = f.people[h].len() as f32;
        for (g, q) in per_person.iter().enumerate() {
            if *q <= 0.0 { continue; }
            let days = if codex.goods[g].perish > 0.08 { w.rng.range(3.0, 6.0) } else { w.rng.range(7.0, 14.0) };
            economy::give_stock(w, f.hh[h], GoodId(g as u16), q * members * days);
        }
    }
    // Kit: one of each piece of kit to as many households as the plan supposes hold it, the better-off likelier.
    let mut share = plan.basket.kit.clone();
    share.resize(codex.goods.len(), 0.0);
    // (What a household cooks its meals in, every household has: the pot for the ways of eating at home.)
    let meal = 100.0 / codex.culture.meals.max(1) as f32;
    for p in &codex.practices {
        if !codex.practice_known(p.id) { continue; }
        let cooks = p.venue == Venue::Home && p.yields.iter().any(|(x, y)| *x == crate::types::Want::Sustenance && *y >= 0.5 * meal);
        for k in &p.kit { share[k.ix()] = share[k.ix()].max(if cooks { 1.0 } else { planner::COMFORT_KITS }); }
    }
    let mut order: Vec<(usize, f32)> = (0..n).map(|h| (h, 0.0)).collect();
    for (g, s) in share.iter().enumerate() {
        if *s <= 0.0 { continue; }
        for o in order.iter_mut() { o.1 = f.folk[o.0].wealth * w.rng.gauss(0.0, 0.7).exp(); }
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        let k = ((s.min(1.0) * n as f32).ceil() as usize).min(n);
        for &(h, _) in order.iter().take(k) { economy::give_stock(w, f.hh[h], GoodId(g as u16), 1.0); }
    }
    friends(w, f);
    sellers(w, f, plan);
}

/// Friendships among neighbours and workmates.
fn friends(w: &mut World, f: &Founding) {
    const CELL: i32 = 14;
    let day = w.day();
    let mut grid: std::collections::BTreeMap<(i32, i32), Vec<PersonId>> = std::collections::BTreeMap::new();
    let mut at: Vec<Option<(i32, i32)>> = vec![None; w.persons.len()];
    for h in 0..f.folk.len() {
        let Some(pl) = w.home_place_of(f.hh[h]) else { continue };
        let pos = w.places[pl.ix()].pos;
        for &p in &f.people[h] {
            if w.persons[p.ix()].age_on(day) < ADULT_AGE { continue; }
            grid.entry((pos.0 / CELL, pos.1 / CELL)).or_default().push(p);
            at[p.ix()] = Some(pos);
        }
    }
    for p in 0..w.persons.len() {
        let Some(pos) = at[p] else { continue };
        let me = PersonId(p as u32);
        let n = w.rng.int(1, 3);
        for _ in 0..n {
            let workmate = w.persons[p].jobs.first().map(|e| e.firm).filter(|_| w.rng.chance(0.4));
            let other = match workmate {
                Some(firm) => { let s = &w.firms[firm.ix()].staff; if s.is_empty() { None } else { Some(s[w.rng.index(s.len())]) } }
                None => {
                    let cell = (pos.0 / CELL + w.rng.int(-1, 1), pos.1 / CELL + w.rng.int(-1, 1));
                    grid.get(&cell).filter(|v| !v.is_empty()).map(|v| v[w.rng.index(v.len())])
                }
            };
            let Some(o) = other else { continue };
            if o == me || w.persons[o.ix()].household == w.persons[p].household { continue; }
            let a = w.rng.range(0.3, 0.8);
            w.persons[p].befriend(o, a);
            w.persons[o.ix()].befriend(me, a);
        }
    }
}

/// Each household knows a few sellers of what it uses: the nearer of a handful of those who make it.
fn sellers(w: &mut World, f: &Founding, plan: &planner::Plan) {
    let codex = &w.codex;
    let mut used = vec![false; codex.goods.len()];
    for (pi, p) in codex.practices.iter().enumerate() {
        if plan.sessions.get(pi).copied().unwrap_or(0.0) <= 0.0 { continue; }
        for (g, _) in &p.inputs { used[g.ix()] = true; }
        for g in &p.kit { used[g.ix()] = true; }
    }
    let mut makers: Vec<Vec<(FirmId, (i32, i32))>> = vec![Vec::new(); codex.goods.len()];
    for firm in &w.firms {
        if !firm.open || firm.is_agency() { continue; }
        let Some(site) = firm.sites.first() else { continue };
        let pos = w.places[w.buildings[site.ix()].place.ix()].pos;
        for l in &firm.lines { for (g, _) in &codex.recipe(l.recipe).outputs { if used[g.ix()] && !makers[g.ix()].iter().any(|m| m.0 == firm.id) { makers[g.ix()].push((firm.id, pos)); } } }
    }
    let goods: Vec<usize> = (0..used.len()).filter(|g| used[*g] && !makers[*g].is_empty()).collect();
    for h in 0..f.folk.len() {
        let Some(pl) = w.home_place_of(f.hh[h]) else { continue };
        let home = w.places[pl.ix()].pos;
        let mut known = Vec::new();
        for &g in &goods {
            let list = &makers[g];
            let mut pick: Vec<(FirmId, i32)> = (0..list.len().min(8)).map(|_| { let m = list[w.rng.index(list.len())]; (m.0, (m.1 .0 - home.0).pow(2) + (m.1 .1 - home.1).pow(2)) }).collect();
            pick.sort_by_key(|x| x.1);
            pick.dedup_by_key(|x| x.0);
            for (firm, _) in pick.into_iter().take(3) { known.push((GoodId(g as u16), firm)); }
        }
        w.households[f.hh[h].ix()].econ.known_sellers = known;
    }
}
