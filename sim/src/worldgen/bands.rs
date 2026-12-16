//! Founding as bands: people who live by what the land gives, on land of their own world's making, before any town.
//!
//! What it delivers (a `World` on which the engine runs as on any other):
//!  * **the land**: terrain and the resources it holds (`terrain`), wide enough that the land's renewal could bear
//!    about [`SLACK`] times what the bands' seasonal round (`codex::bands::round`) draws from it in the stretch of
//!    the year it draws most, holding by holding (see `tiles_a_head`); all of it open country, cut into
//!    parcels of [`CELL`] tiles a side that belong to no one, each its own place out of doors, each holding what lies
//!    on its tiles as deposits that are drawn on and come back by `ResourceDef::renewal` (or never, for a seam);
//!  * **the bands**: about [`BAND`] people each, households of families as `people::folk` draws them, kin tied, the
//!    adults of a band knowing one another; each band camped at a spot of dry ground (near water where there is any),
//!    each household under a shelter of the codex's (`Codex::landmarks.house`, which `codex::bands` makes the
//!    foragers'), raised on a plot of its own;
//!  * **what their life has put by**: what their seasonal round has them holding in store on the day of the year
//!    they are found, the tools and kit of the ways the round uses, and the craft of those ways that the years of
//!    living by them have taught each adult (see `found`);
//!  * **nothing else**: no firms, no coin, no statutes, no offices; one jurisdiction over the land, empty.
//!
//! The numbers here are the world's setting, not anyone's decisions:
//!  * [`BAND`]: foraging bands in the ethnographic record hold about 25 to 50 people (Marlowe 2005, mean about 30),
//!    the size at which everyone can know everyone and food can be shared through the camp;
//!  * [`SLACK`]: foraging peoples were recorded at around a fifth to a third of what their land could have fed at
//!    its best (Birdsell 1953; Hayden 1975), held there by lean seasons and bad years rather than by the mean year;
//!    the land is laid out so that its leanest stretch could bear three times the founding's draw on it (Liebig's
//!    law of the minimum: what is scarcest when it is scarcest sets the number).
use super::people;
use crate::codex::bands;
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

/// Tiles of land a head of a band needs, by the law of the minimum: for each holding the round draws on, the tiles
/// of land that renew what the round draws from it a day in the season it draws most from it (each tile holding
/// it for its share of the land, `ResourceDef::abundance`, and regaining `ResourceDef::renewal` a day); the most of
/// these. None where the round draws on nothing that comes back.
pub fn tiles_a_head(c: &Codex, rd: &bands::Round) -> Option<f32> {
    let mut most: Option<f32> = None;
    for (ri, res) in c.resources.iter().enumerate() {
        let per_tile = res.abundance.clamp(0.0, 0.6) * res.renewal;
        if per_tile <= 0.0 { continue; }
        for s in &c.seasons {
            let days = (s.start as usize).min(rd.draws.len())..((s.start + s.days) as usize).min(rd.draws.len());
            if days.is_empty() { continue; }
            let n = days.len() as f32;
            let draw: f32 = rd.draws[days].iter().map(|d| d.get(ri).copied().unwrap_or(0.0)).sum::<f32>() / n;
            if draw > 0.0 { most = Some(most.unwrap_or(0.0).max(draw / per_tile)); }
        }
    }
    most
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

    // The bands' seasonal round, for a head, at a forager's ordinary hours (`codex::bands`), or the hours their
    // land takes where it takes more (`bands::least_hours`): they have lived by it.
    let ways = bands::ways(&w.codex);
    let need = w.codex.want_fall[Want::Sustenance as usize];
    let rd = bands::round(&w.codex, &ways, need, bands::band_hours(&w.codex));
    // The land: enough of it.
    let tiles = SLACK * pop as f32 * tiles_a_head(&w.codex, &rd).unwrap_or_else(|| 1.0 / capacity_per_tile(&w.codex).max(1e-6));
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

    // The bands are found living as they have lived for years, not arriving: each household holds what its round
    // has put by on this day of the year, for its people (`Round::store`, in the form it was put by in); the tools
    // and kit of each way the round uses that the foragers can make; and each adult the craft of those ways that
    // their years at it have taught them (`life::learn`'s curve, over the round's hours at each craft a year since
    // they came of age, for every year they have lived by it).
    let doy = (w.day_of_year() % DAYS_PER_YEAR) as usize;
    let made: Vec<bool> = (0..w.codex.goods.len()).map(|g| w.codex.recipes.iter().any(|r| w.codex.recipe_known(r.id) && r.outputs.iter().any(|(o, _)| o.ix() == g))).collect();
    let mut means: Vec<(GoodId, f32)> = Vec::new();
    for (i, way) in ways.iter().enumerate() {
        if !rd.uses(i) { continue; }
        for (g, q) in way.means(&w.codex) {
            if !made[g.ix()] { continue; }
            match means.iter_mut().find(|m| m.0 == g) { Some(m) => m.1 = m.1.max(q), None => means.push((g, q)) }
        }
    }
    let crafts = rd.crafts(&w.codex, &ways);
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        let n = w.households[h].members.len() as f32;
        if let (Some(k), Some(store)) = (rd.kept.get(doy).copied().flatten(), rd.store.get(doy)) {
            let way = &ways[k];
            crate::economy::give_stock(&mut w, hid, way.eaten, store * n / way.points.max(1e-6));
        }
        for &(g, q) in &means { crate::economy::give_stock(&mut w, hid, g, q); }
    }
    let day = w.day();
    for p in 0..w.persons.len() {
        let years = (w.persons[p].age_on(day) - ADULT_AGE as f32).max(0.0);
        if years <= 0.0 { continue; }
        let apt = w.persons[p].aptitude(w.slot);
        for &(s, hours) in &crafts {
            let Some(def) = w.codex.skills.get(s.ix()) else { continue };
            if s == w.codex.common || def.learn_days <= 0.0 { continue; }
            let practice = years * hours / bands::WORKING_SHARE / 8.0;
            let m = 1.0 - (-practice * apt / def.learn_days).exp();
            let per = &mut w.persons[p];
            match per.skills.iter_mut().find(|(k, _)| *k == s) { Some(x) => x.1 = x.1.max(m), None => per.skills.push((s, m)) }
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
