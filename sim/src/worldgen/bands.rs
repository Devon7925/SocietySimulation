//! Founding as bands: people who live by what the land gives, on land of their own world's making, before any town.
//!
//! What it delivers (a `World` on which the engine runs as on any other):
//!  * **the land**: terrain and the resources it holds (`terrain`), wide enough that the land's renewal by the
//!    foragers' ways could feed about [`SLACK`] times the people founded (see below); all of it open country, cut into
//!    parcels of [`CELL`] tiles a side that belong to no one, each its own place out of doors, each holding what lies
//!    on its tiles as deposits that are drawn on and come back by `ResourceDef::renewal` (or never, for a seam);
//!  * **the bands**: about [`BAND`] people each, households of families as `people::folk` draws them, kin tied, the
//!    adults of a band knowing one another; each band camped at a spot of dry ground (near water where there is any),
//!    each household under a shelter of the codex's (`Codex::landmarks.house`, which `codex::bands` makes the
//!    foragers'), raised on a plot of its own;
//!  * **what their life has put by**: the store of the food they mostly live by that the day of the year finds them
//!    holding, and that way's tools (see `found`);
//!  * **nothing else**: no firms, no coin, no statutes, no offices; one jurisdiction over the land, empty.
//!
//! The numbers here are the world's setting, not anyone's decisions:
//!  * [`BAND`]: foraging bands in the ethnographic record hold about 25 to 50 people (Marlowe 2005, mean about 30),
//!    the size at which everyone can know everyone and food can be shared through the camp;
//!  * [`SLACK`]: foraging peoples were recorded at around a fifth to a third of what their land could have fed at
//!    its best (Birdsell 1953; Hayden 1975), held there by lean seasons and bad years rather than by the mean year;
//!    the land is laid out so that the mean year could feed three times the founding.
use super::people;
use crate::codex::gen::planner;
use crate::rng::Rng;
use crate::types::*;

/// People to a band (see the module comment).
pub const BAND: u32 = 30;
/// The land's mean-year capacity over the founding (see the module comment).
pub const SLACK: f32 = 3.0;
/// Tiles a side of a parcel of open country.
pub const CELL: i32 = 8;

/// Points of sustenance a unit of each good comes to by the best known way from it to a meal: eaten as it is, or
/// after one step of handwork.
fn food_points(c: &Codex) -> Vec<f32> {
    let mut pts = vec![0.0f32; c.goods.len()];
    for pr in c.practices.iter().filter(|p| c.practice_known(p.id)) {
        let y: f32 = pr.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum();
        if let Some((g, q)) = pr.inputs.first() { if y > 0.0 { pts[g.ix()] = pts[g.ix()].max(y / q.max(1e-3)); } }
    }
    let mean_season = |r: &crate::codex::Recipe| if r.season.is_empty() { 1.0 } else { r.season.iter().sum::<f32>() / r.season.len() as f32 };
    let mut per = pts.clone();
    for r in c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.site.is_none() && r.inputs.len() == 1) {
        let (g, q) = r.inputs[0];
        let v: f32 = r.outputs.iter().map(|(o, n)| pts[o.ix()] * n).sum::<f32>() * mean_season(r) / q.max(1e-6);
        if v > per[g.ix()] { per[g.ix()] = v; }
    }
    per
}

/// What the foragers' ways could feed from a tile of land on this codex, a year round, on average: each resource's
/// share of the land (`ResourceDef::abundance`) times what a tile of it renews a day, turned into sustenance by the
/// best known way from it to a meal, over a person's daily draw (`health::carrying`, per tile, before the land is laid).
pub fn capacity_per_tile(c: &Codex) -> f32 {
    let mean_season = |r: &crate::codex::Recipe| if r.season.is_empty() { 1.0 } else { r.season.iter().sum::<f32>() / r.season.len() as f32 };
    let per = food_points(c);
    let mut total = 0.0;
    for res in c.resources.iter().take(32) {
        if res.renewal <= 0.0 { continue; }
        let best = c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.site.is_some_and(|(x, _)| x == res.id))
            .map(|r| { let (_, draw) = r.site.unwrap(); r.outputs.iter().map(|(o, n)| per[o.ix()] * n).sum::<f32>() * mean_season(r) / draw.max(1e-6) })
            .fold(0.0f32, f32::max);
        total += res.abundance.clamp(0.0, 0.6) * res.renewal * best;
    }
    total / c.want_fall[Want::Sustenance as usize].max(1e-6)
}

/// The way of winning food the bands mostly live by: the known gathering whose food comes to the most points of
/// sustenance an hour, at the rate a store kept from its good seasons lets it be drawn on all year
/// (`planner::kept_season`); with the points a unit of its chief output comes to.
fn living(c: &Codex) -> Option<(RecipeId, f32)> {
    let per = food_points(c);
    c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.site.is_some() && r.inputs.is_empty() && !r.outputs.is_empty()).filter_map(|r| {
        let (_, n0) = r.outputs[0];
        let pts = r.outputs.iter().map(|(o, n)| per[o.ix()] * n).sum::<f32>() / n0.max(1e-6);
        let hours: f32 = r.labour.iter().map(|(_, q)| *q).sum();
        let rate = pts * n0 * planner::kept_season(c, r) / hours.max(1e-6);
        (pts > 0.0 && rate > 0.0).then_some((r.id, pts, rate))
    }).max_by(|a, b| a.2.total_cmp(&b.2)).map(|(r, pts, _)| (r, pts))
}

/// Found bands of about `settings.population` people on a codex (see the module comment). Deterministic in
/// (codex, seed, settings).
pub fn found(codex: Codex, seed: u64, settings: &Settings) -> World {
    let mut w = World::new(codex, seed);
    w.settings = settings.clone();
    w.seed = seed;
    w.luck = seed;
    w.rng = Rng::new(seed ^ 0x0f0f_7d1e_5eed);
    let pop = settings.population.clamp(4, 60_000);
    w.town_name = super::names::place(&mut w);
    let name = w.town_name.clone();
    let land = crate::gov::create_jurisdiction(&mut w, &name, None);

    // The land: enough of it.
    let per_tile = capacity_per_tile(&w.codex).max(1e-6);
    let tiles = SLACK * pop as f32 / per_tile;
    // (Some of a map is water: a fifth more, on the mean of the maps the terrain makes.)
    let side = (1.2 * tiles).sqrt().round().clamp(48.0, 640.0) as i32;
    let mut t = super::terrain::raise(&mut w.rng, side, side);
    super::terrain::lay_resources(&mut t, &w.codex, &mut w.rng);
    let mut map = Map::blank(side, side);
    for i in 0..(side * side) as usize {
        map.height[i] = (t.height[i] * 127.0).round().clamp(-128.0, 127.0) as i8;
        map.ground[i] = t.ground[i];
    }
    map.centre = (side / 2, side / 2);
    w.map = map;

    // The bands' camps: dry ground, near water where there is any, as far from each other as the land allows.
    let n_bands = ((pop as f32 / BAND as f32).round() as u32).max(1);
    let mut camps: Vec<(i32, i32)> = Vec::new();
    for _ in 0..n_bands {
        let mut best: Option<((i32, i32), f32)> = None;
        for _ in 0..64 {
            let (x, y) = (w.rng.int(4, side - 6), w.rng.int(4, side - 6));
            let Some(i) = t.ix(x, y) else { continue };
            if (0..3).any(|dy| (0..3).any(|dx| t.water(x + dx - 1, y + dy - 1))) { continue; }
            let apart = camps.iter().map(|c| (((c.0 - x).pow(2) + (c.1 - y).pow(2)) as f32).sqrt()).fold(side as f32, f32::min);
            let score = apart - 0.5 * t.to_water[i] as f32;
            if best.is_none_or(|b| score > b.1) { best = Some(((x, y), score)); }
        }
        if let Some((c, _)) = best { camps.push(c); }
    }
    if camps.is_empty() { camps.push((side / 2, side / 2)); }

    // Each band: its households, each under a shelter on a plot of its own about the camp.
    let shelter = w.codex.landmarks.house;
    let dims = { let b = w.codex.building(shelter); (b.min_size.0.max(1) as i32, b.min_size.1.max(1) as i32) };
    let mut camp_places = Vec::new();
    let mut bands: Vec<Vec<PersonId>> = Vec::new();
    let mut left = pop as i64;
    for (bi, &(cx, cy)) in camps.iter().enumerate() {
        let want = if bi + 1 == camps.len() { left.max(1) as u32 } else { (pop / camps.len() as u32).max(1) };
        let folk = people::folk(&mut w, want);
        left -= folk.iter().map(|f| f.members.len() as i64).sum::<i64>();
        let camp = w.add_place(PlaceKind::Green, &format!("the {} camp", folk[0].surname), (cx, cy), Rect::new(cx - 1, cy - 1, 3, 3), land, true, true);
        camp_places.push(camp);
        let taste: Taste = [w.rng.range(-1.0, 1.0), w.rng.range(-1.0, 1.0), w.rng.range(-1.0, 1.0), w.rng.range(-1.0, 1.0)];
        let mut hhs: Vec<HouseholdId> = Vec::new();
        let mut members: Vec<Vec<PersonId>> = Vec::new();
        let mut ring = 2;
        for f in &folk {
            let h = crate::demography::new_household(&mut w, &f.surname);
            // A plot about the camp: the nearest free dry ground, ring by ring.
            let mut spot = None;
            'search: while ring < side / 2 {
                for k in 0..(8 * ring) {
                    let a = std::f32::consts::TAU * k as f32 / (8 * ring) as f32;
                    let (x, y) = (cx + (a.cos() * ring as f32).round() as i32, cy + (a.sin() * ring as f32).round() as i32);
                    let r = Rect::new(x, y, dims.0, dims.1);
                    if free(&w, &t, r) { spot = Some(r); break 'search; }
                }
                ring += 1;
            }
            if let Some(r) = spot {
                let parcel = w.add_parcel(r, land, Owner::Household(h));
                if let Some(b) = w.add_building(shelter, parcel, &format!("the {} shelter", f.surname), 1) {
                    if let Some(u) = w.units.iter().find(|u| u.building == b && u.kind == UnitKind::Dwelling).map(|u| u.id) { crate::housing::move_in(&mut w, h, u, None); }
                }
            }
            let ids = people::people_of(&mut w, h, f, taste);
            hhs.push(h);
            members.push(ids);
        }
        for (k, f) in folk.iter().enumerate() {
            if let Some(parents) = f.kin_of { let (c, p) = (members[k][0], members[parents][0]); people::tie_kin(&mut w, c, p); }
        }
        bands.push(members.into_iter().flatten().collect());
    }
    w.map.heart = camp_places[0];
    w.map.centre = camps[0];
    w.map.streets.push((land, camp_places[0]));

    // The bands are found living as they have lived for years, not arriving: each household holds what that life
    // has put by on this day of the year - the store of the food it mostly lives by, kept from its good seasons for
    // its lean ones as `planner::kept_store` reckons it, enough to draw on at the kept rate for its people's need -
    // and the tools that way of winning it takes.
    if let Some((rid, pts)) = living(&w.codex) {
        let r = w.codex.recipe(rid).clone();
        let (days, kept) = (planner::kept_store(&w.codex, &r, w.day_of_year()), planner::kept_season(&w.codex, &r));
        let need = w.codex.want_fall[Want::Sustenance as usize];
        let g = r.outputs[0].0;
        for h in 0..w.households.len() {
            let hid = HouseholdId(h as u32);
            let n = w.households[h].members.len() as f32;
            crate::economy::give_stock(&mut w, hid, g, days * n * need / (pts * kept).max(1e-6));
            for &(t, q) in &r.tools { crate::economy::give_stock(&mut w, hid, t, q); }
        }
    }

    // Everyone in a band knows the band's adults: each adult befriends a few at random (more by chance than by
    // choice), and is known back.
    let day = w.day();
    for band in &bands {
        let adults: Vec<PersonId> = band.iter().copied().filter(|p| w.persons[p.ix()].age_on(day) >= ADULT_AGE).collect();
        for &p in &adults {
            let n = w.rng.int(2, 6);
            for _ in 0..n {
                let o = adults[w.rng.index(adults.len())];
                if o == p || w.persons[o.ix()].household == w.persons[p.ix()].household { continue; }
                let a = w.rng.range(0.3, 0.8);
                w.persons[p.ix()].befriend(o, a);
                w.persons[o.ix()].befriend(p, a);
            }
        }
    }

    // The open country: parcels of no one's, each its own place, holding what lies on its tiles.
    let density: Vec<f32> = (0..w.codex.resources.len()).map(|r| planner::tile_stock(&w.codex, ResourceId(r as u16))).collect();
    for gy in 0..side / CELL {
        for gx in 0..side / CELL {
            let r = Rect::new(gx * CELL, gy * CELL, CELL, CELL);
            if !(r.y..r.y + r.h).all(|y| (r.x..r.x + r.w).all(|x| w.map.parcel_at[(y * side + x) as usize] == NO_PARCEL)) { continue; }
            let dry = (r.y..r.y + r.h).flat_map(|y| (r.x..r.x + r.w).map(move |x| (x, y))).filter(|(x, y)| !t.water(*x, *y)).count();
            if dry == 0 { continue; }
            let p = w.add_parcel(r, land, Owner::None);
            for (ri, d) in density.iter().enumerate().take(32) {
                let count = (r.y..r.y + r.h).flat_map(|y| (r.x..r.x + r.w).map(move |x| (x, y))).filter(|(x, y)| t.has_res(*x, *y, ri)).count();
                if count > 0 { let cap = count as f32 * d; w.parcels[p.ix()].resources.push(Deposit { res: ResourceId(ri as u16), amount: cap, cap }); }
            }
            if !w.parcels[p.ix()].resources.is_empty() { w.add_place(PlaceKind::Wilds, "open country", r.centre(), r, land, true, true); }
        }
    }

    w.reindex();
    crate::law::rezone(&mut w, None);
    crate::public::rebuild_reach(&mut w);
    w.flows = Flows::default();
    crate::stats::refresh(&mut w);
    w.rng = Rng::new(seed);
    let people = w.present().len();
    w.chronicle("people", format!("{} people live in {} bands on the land of {}.", people, camps.len(), w.town_name));
    w
}

/// Whether a plot is dry, on the map, and nobody's yet.
fn free(w: &World, t: &super::terrain::Terrain, r: Rect) -> bool {
    if r.x < 0 || r.y < 0 || r.x + r.w > w.map.w || r.y + r.h > w.map.h { return false; }
    (r.y..r.y + r.h).all(|y| (r.x..r.x + r.w).all(|x| !t.water(x, y) && w.map.parcel_at[(y * w.map.w + x) as usize] == NO_PARCEL))
}
