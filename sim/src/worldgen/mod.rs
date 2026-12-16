//! Founding the town: terrain, parcels, districts, and the founding itself -
//! buildings, firms and households - from `Codex::founding`.
//!
//! STATUS: written. See "How it is done" below for how each step is met.
//!
//! What `found` must deliver
//! -------------------------
//! A complete, ready-to-run `World`, deterministic in (codex, seed, settings), on which `testkit::check`
//! finds nothing wrong. In the order things depend on each other:
//!
//!  1. **The polity.** The town jurisdiction (the root: `gov::create_jurisdiction(name, None)`) with a treasury;
//!     the office "Sovereign" held by `Actor::Player` with every power and `Selection::Fixed`; ordinary and
//!     amending procedures of proposer Sovereign, step Assent Sovereign. Districts are made in step 3.
//!  2. **The map** (`Map::blank` then filled): about 130 tiles square per thousand people
//!     (`Settings::population`); height and water; ground kinds (`space::ground`); a road net grown outward from
//!     the first crossing (`Map::lay_road`; quality falls away from the centre); gates where roads leave the
//!     map; `Map::centre` and `Map::heart` (an open square at the crossing, a `PlaceKind::Square` place or a
//!     building of the landmark square type). No two seeds lay out alike.
//!  3. **Districts and parcels.** Districts that follow how the town grew, each a child of the town
//!     (`gov::create_jurisdiction`), each with a `PlaceKind::Street` place registered in `Map::streets`.
//!     Parcels (`World::add_parcel`) fronting the roads, each in one district, each with its `door` on the road;
//!     resources laid as deposits by each `ResourceDef`'s abundance, patchiness and liking for ground, with
//!     `PlaceKind::Wilds` places (and unowned parcels) where a resource lies beyond the built town.
//!  4. **The founding plan.** `Codex::founding` gives stations of each recipe per thousand people: scale it to the
//!     population, put up the buildings those recipes are done in (`World::add_building`) on parcels that hold
//!     the resource a recipe draws on, found a firm for each (`economy::found_firm`, `take_site`, `add_line`),
//!     owned by founding households (some by one owner, some several sites under one firm - do not impose a
//!     pattern the planner did not), stocked with a few days' inputs and tools, with coin in the till. Dwellings
//!     of the landmark house type (and whatever other dwelling and lodging types are known) for everyone; the
//!     landmark hall, watch-house, market, store and school where the charter's institutions need them, owned by
//!     the town. There is no fixed list of public buildings.
//!  5. **People.** Households (families with children, couples, singles, elders; `demography::new_household`,
//!     `new_person`, kin tied, a taste per household with variation) housed: most owning their dwelling
//!     (`housing::move_in(.., None)`), some leasing from households that own several (`move_in(.., Some(rent))`),
//!     a few lodging or guests. Engaged at the firms (`economy::engage`) in the crafts the recipes ask for, with
//!     mastery to match (`Person::skills`), standing terms at the culture's working hours, wages near
//!     `Codex::base_wage` scaled by craft; owners engaged as owners. Leave some adults without engagements.
//!     Friendships among neighbours and workmates. Preferences drawn independently: no correlation with wealth
//!     or work is imposed. Purses and larders with some weeks' living.
//!  6. **The charter.** Founding statutes through `law::enact(w, s, "founding charter")`: a common peace (theft
//!     forbidden), a levy that covers what the founding agencies cost, a watch and clerks (`Clause::Unit`,
//!     `Clause::Clerks` - which `law::enact` founds as agencies). The founding's "known" techs are already in
//!     the codex (`Codex::known`).
//!  7. **Finish.** `World::reindex()`, `law::rezone(w, None)`, `public::rebuild_reach(w)`, `stats::refresh(w)`.
//!     The clock stands at `FOUNDING_SLOT` on day 0 with everyone at home.
//!
//! How it is done
//! --------------
//!  * `terrain`: height from fractal noise, with by chance a river crossing the map (bridged where a great road
//!    meets it: a road tile on water is a bridge), a sea along one side, a lake, hills near the middle; ground
//!    kinds from height and water; each resource laid in patches by its abundance (share of the land), patchiness
//!    (how many patches) and liking for ground (where on the height scale its patches start and spread).
//!  * `layout`: the first crossing is chosen near the middle on dry open ground (near water where there is any);
//!    three to five great roads wander out from it in runs and jogs to the edges (gates where they leave); streets
//!    branch off the roads already there, mostly near the middle, so the town fills out from its heart, never so
//!    close beside another that no lot fits between; lanes wind out to ground that holds what a firm needs. Lots
//!    are rectangles fronting a road, found for each building ring by ring from the distance its kind is wanted
//!    at. Every road tile remembers the street that laid it: the town's age.
//!  * `plan`: the founding plan scaled (`Codex::founding` x population / 1000 x 7 / working days hands for each
//!    recipe; recipes asking under a third of a pair of hands are not taken up), split into firms whose sizes are
//!    drawn about one station more than the recipe's hours of overhead (the planner's own reckoning of a firm's
//!    size), premises sized to their stations (two where one will not hold them, or now and then by choice), and
//!    dwellings: houses of the founding type and other one-household types, and blocks of many units.
//!  * Districts: quarters by bearing from the crossing (bounds moved onto a great road where one is near), wards
//!    within each by grouping lots that lie together, seeded from the oldest; 2 to 16 wards by population.
//!  * Who owns what is drawn: a household's starting wealth is lognormal; firm owners, landlords and owner-
//!    occupiers are drawn with weights that rise with it, so the rich own more and some own several, but nothing
//!    is assigned. Some firms hold their premises, some their owners do, some lease units from a landlord.
//!  * Hands: each firm's owner takes its first post where their household has someone free; then every firm is
//!    given one hand at a time in turn (so a shortage falls evenly), from adults of working age, then elders,
//!    then people already engaged whose hours leave room. Things made are made on the customary working days;
//!    services (and the watch) keep a rota over the whole week, starting a little before their customers come.
//!  * The charter is written as `Clause::Agency` clauses (a watch with an `enforce` task, clerks with a `clerk`
//!    task) because those carry a daily budget; `public::found_agency` and `enforce::apply_unit` are called here
//!    after `law::enact` as well (both are idempotent by name), so the agencies exist whether or not `enact`
//!    applies clauses yet.
//!  * Coin is struck at the founding with `World::mint` and the tally of flows then cleared: the founding coin
//!    is where the count begins.
use crate::codex::gen::planner;
use crate::rng::Rng;
use crate::types::*;

pub mod bands;
mod charter;
mod layout;
mod names;
mod people;
pub mod plan;
mod render;
mod terrain;
mod town;

pub use render::{ascii, census, staffing, summary, Census};

/// Generate a world from a seed: this world's codex (`codex::gen::generate(seed, settings.gen)`), then the town
/// founded on it. Deterministic in the seed and settings.
pub fn generate(seed: u64, settings: &Settings) -> World {
    let codex = crate::codex::gen::generate(seed, settings.gen);
    found(codex, seed, settings)
}

/// The lie of the land under a town of `pop` on the seed's kind of ground: heights (-1..1) over a square `side`
/// tiles wide, row by row, centred on where its first crossing would be, the town's own extent stretched over the
/// square. Standing water is given the lowest dry height (nothing is built on it). For stand-ins that lay out a
/// town by other means (`sim/tests/common/synth.rs`), so that their low ground lies as low as a founded town's - and a flood
/// over the low ground does not overrun the whole of it.
pub fn ground_heights(seed: u64, pop: u32, side: i32) -> Vec<f32> {
    let mut rng = Rng::new(seed ^ 0x6E05_7A2D_0000_0001);
    let real = (130.0 * (pop as f32 / 1000.0).sqrt()).max(56.0).round() as i32;
    let t = terrain::raise(&mut rng, real, real);
    let (cx, cy) = town::crossing(&t, &mut rng);
    // (The town stands within about three quarters of its map's breadth.)
    let k = 0.75 * real as f32 / side.max(1) as f32;
    let mut out = Vec::with_capacity((side * side).max(0) as usize);
    for y in 0..side {
        for x in 0..side {
            let tx = cx + ((x - side / 2) as f32 * k).round() as i32;
            let ty = cy + ((y - side / 2) as f32 * k).round() as i32;
            let h = t.ix(tx.clamp(0, real - 1), ty.clamp(0, real - 1)).map(|i| if t.ground[i] == crate::space::ground::WATER { terrain::SEA_LEVEL + 0.02 } else { t.height[i] }).unwrap_or(0.0);
            out.push(h.max(terrain::SEA_LEVEL + 0.02));
        }
    }
    out
}

/// Found the world's first people on a codex: bands of foragers (`bands`), the codex made the foragers' first
/// (`codex::bands::wild`, which leaves a codex already theirs as it is).
pub fn found(mut codex: Codex, seed: u64, settings: &Settings) -> World {
    crate::codex::bands::wild(&mut codex);
    bands::found(codex, seed, settings)
}

/// Found a town on a given codex (the town as it was founded before the bands: kept until each of its parts has
/// arisen again by people's own choices). See the module comment for what it must deliver.
pub fn found_town(codex: Codex, seed: u64, settings: &Settings) -> World {
    let mut w = World::new(codex, seed);
    w.settings = settings.clone();
    w.seed = seed;
    w.luck = seed;
    w.rng = Rng::new(seed ^ 0x0f0f_7d1e_5eed);
    let pop = settings.population.clamp(4, 60_000);

    // 1. The polity.
    w.town_name = names::place(&mut w);
    let name = w.town_name.clone();
    let town = charter::polity(&mut w, &name);
    // 2-3. The plan, the land, the roads and lots, the districts.
    let mut f = town::plan(&mut w, pop, town);
    town::lay_out(&mut w, &mut f);
    town::districts(&mut w, &mut f);
    // 4-5. Who owns what; the parcels, buildings and places; households housed; people; firms set up.
    town::tenure(&mut w, &mut f);
    town::build(&mut w, &mut f);
    town::settle(&mut w, &mut f);
    town::lodge(&mut w, &mut f);
    town::populate(&mut w, &mut f);
    town::equip(&mut w, &mut f);
    // 6. The charter, its agencies and their premises.
    let ag = charter::agencies(&w, pop);
    let wd = plan::working_days(&w.codex) as f32;
    let income: f32 = w.firms.iter().flat_map(|fm| fm.lines.iter()).map(|l| l.stations as f32 * 8.0 * wd / 7.0 * w.codex.recipe(l.recipe).labour.first().map(|(s, _)| town::craft_wage(&w, *s)).unwrap_or(w.codex.base_wage)).sum::<f32>() * 1.2;
    let coin = w.codex.culture.coin.clone();
    let mut source = None;
    for s in charter::statutes(&ag, income, &coin) {
        let agencies = s.clauses.iter().any(|c| matches!(c, crate::statute::Clause::Agency(_)));
        let id = crate::law::enact(&mut w, s, "founding charter");
        if agencies { source = Some(id); }
    }
    let watch = crate::public::found_agency(&mut w, town, &ag.watch, source);
    if let Some(u) = ag.watch.as_unit() { crate::enforce::apply_unit(&mut w, town, &u, watch, source); }
    let clerks = crate::public::found_agency(&mut w, town, &ag.clerks, source);
    if let Some(b) = f.watch_house.or(f.hall) { crate::economy::take_site(&mut w, watch, b); }
    if let Some(b) = f.hall.or(f.watch_house) { crate::economy::take_site(&mut w, clerks, b); }
    let chest = (ag.watch.budget + ag.clerks.budget) * 28.0;
    w.mint(Owner::State(town), chest, Door::Mint);
    for (firm, def) in [(watch, &ag.watch), (clerks, &ag.clerks)] { w.mint(Owner::Firm(firm), def.budget, Door::Mint); }
    town::staff(&mut w, &mut f, &[(watch, ag.watch.staff, true), (clerks, ag.clerks.staff, false)]);
    // Purses, larders, kit, friends, the sellers each household knows.
    let p = planner::plan(&w.codex);
    town::provision(&mut w, &mut f, &p);

    // 7. Finish. The town's empty ground is on sale from the first day, for whoever would build on it.
    let empty: Vec<ParcelId> = w.parcels.iter().filter(|p| p.building.is_none() && matches!(p.owner, Owner::State(_))).map(|p| p.id).collect();
    for p in empty { crate::housing::offer_for_sale(&mut w, p, 0.0); }
    w.reindex();
    crate::law::rezone(&mut w, None);
    crate::public::rebuild_reach(&mut w);
    w.flows = Flows::default();
    crate::stats::refresh(&mut w);
    w.rng = Rng::new(seed);
    let c = census(&w);
    w.chronicle("people", format!("{} is founded: {} people in {} households, {} firms, {} districts.", w.town_name, c.people, c.households, c.firms, c.districts));
    w
}

/// The town grows at its edge: carve a new parcel beside the outermost road nearest `near` (extending the road
/// if need be), in the district it falls in, owned by the town, unzoned until `law::rezone` is called for it.
/// Called by `housing` when land inside is dear and nothing is free. None if the map has no room.
///
/// Looks only at road within 40 tiles of `near` (a bounded window, never the whole map), preferring road further
/// from the centre; where no lot of that size fits beside any of it, runs the nearest dead end of road on by the
/// lot's length and tries again.
pub fn subdivide(w: &mut World, near: (i32, i32), size: (i32, i32)) -> Option<ParcelId> {
    let (sw, sh) = (size.0.clamp(2, 16), size.1.clamp(2, 16));
    if w.map.w <= 0 || w.map.h <= 0 || w.polity.jurisdictions.is_empty() { return None; }
    const REACH: i32 = 40;
    let c = w.map.centre;
    let free = |w: &World, r: Rect| -> bool {
        if r.x < 0 || r.y < 0 || r.x + r.w > w.map.w || r.y + r.h > w.map.h { return false; }
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                let i = (y * w.map.w + x) as usize;
                if w.map.road[i] > 0 || w.map.parcel_at[i] != NO_PARCEL || w.map.ground[i] == ground::WATER { return false; }
            }
        }
        true
    };
    let fit = |w: &World, door: (i32, i32)| -> Option<Rect> {
        for (dx, dy) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
            for (f, d) in [(sw, sh), (sh, sw)] {
                for off in [f / 2, 0, f - 1] {
                    let r = match (dx, dy) {
                        (0, -1) => Rect::new(door.0 - off, door.1 - d, f, d),
                        (0, 1) => Rect::new(door.0 - off, door.1 + 1, f, d),
                        (-1, 0) => Rect::new(door.0 - d, door.1 - off, d, f),
                        _ => Rect::new(door.0 + 1, door.1 - off, d, f),
                    };
                    if free(w, r) { return Some(r); }
                }
            }
        }
        None
    };
    let road_tiles = |w: &World| -> Vec<((i32, i32), f32)> {
        let mut v = Vec::new();
        for y in (near.1 - REACH).max(0)..(near.1 + REACH).min(w.map.h) {
            for x in (near.0 - REACH).max(0)..(near.0 + REACH).min(w.map.w) {
                let i = (y * w.map.w + x) as usize;
                if w.map.road[i] == 0 || w.map.ground[i] == ground::WATER { continue; }
                let dn = (((x - near.0).pow(2) + (y - near.1).pow(2)) as f32).sqrt();
                let dc = (((x - c.0).pow(2) + (y - c.1).pow(2)) as f32).sqrt();
                v.push(((x, y), dn - 0.5 * dc));
            }
        }
        v.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        v
    };
    let mut found = None;
    for (t, _) in road_tiles(w).iter().take(400) {
        if let Some(r) = fit(w, *t) { found = Some((r, *t)); break; }
    }
    if found.is_none() {
        // Run a dead end on.
        let is_road = |w: &World, x: i32, y: i32| x >= 0 && y >= 0 && x < w.map.w && y < w.map.h && w.map.road[(y * w.map.w + x) as usize] > 0;
        let ends: Vec<((i32, i32), (i32, i32))> = road_tiles(w)
            .iter()
            .filter_map(|(t, _)| {
                let ns: Vec<(i32, i32)> = [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().filter(|d| is_road(w, t.0 + d.0, t.1 + d.1)).collect();
                if ns.len() == 1 { Some((*t, (-ns[0].0, -ns[0].1))) } else { None }
            })
            .collect();
        let len = sw.max(sh) + 2;
        for (t, d) in ends {
            let path: Vec<(i32, i32)> = (1..=len).map(|k| (t.0 + d.0 * k, t.1 + d.1 * k)).collect();
            if !path.iter().all(|p| free(w, Rect::new(p.0, p.1, 1, 1))) { continue; }
            for p in &path { let i = (p.1 * w.map.w + p.0) as usize; w.map.road[i] = 60; }
            for p in &path { if let Some(r) = fit(w, *p) { found = Some((r, *p)); break; } }
            if found.is_some() { break; }
        }
    }
    let (rect, door) = found?;
    // The district it falls in: that of the nearest parcel to it.
    let mut jur = None;
    'search: for r in 1..REACH {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r { continue; }
                if let Some(p) = w.map.parcel_at(door.0 + dx, door.1 + dy) { jur = Some(w.parcels[p.ix()].jur); break 'search; }
            }
        }
    }
    let jur = jur.or_else(|| w.polity.districts().first().copied()).unwrap_or(w.polity.town);
    let town = w.polity.town;
    let id = w.add_parcel(rect, jur, Owner::State(town));
    w.parcels[id.ix()].door = door;
    w.parcels[id.ix()].land_value = rect.area() as f32 * w.codex.base_wage.max(0.01);
    Some(id)
}

