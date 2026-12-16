//! The founding plan scaled to the town: how many hands each recipe wants, the firms that will run them, the
//! premises they need, and the dwellings for everyone.
//!
//! `Codex::founding` gives stations per thousand people, a station being one pair of hands for eight hours a day
//! averaged over the week. The town works only on its working days, so each recipe wants `stations x 7 / working
//! days` people, each at a station of their own while they work. How those hands are split into firms follows
//! from the recipe's overhead, as the planner reckoned it: a firm the size the overhead suggests is one station
//! more than its daily hours of overhead, so a recipe with little overhead is worked by many small firms and one
//! with much by a few large ones. Sizes are drawn about that mean; nothing says how many sellers a market has.
use crate::codex::gen::planner;
use crate::codex::*;
use crate::rng::Rng;

#[derive(Clone, Debug)]
pub struct LinePlan {
    pub recipe: RecipeId,
    pub stations: u16,
}

#[derive(Clone, Debug)]
pub struct SitePlan {
    pub kind: BuildingTypeId,
    pub dims: (i32, i32),
    pub storeys: u8,
    /// The resource the ground must hold.
    pub res: Option<ResourceId>,
    pub lines: Vec<LinePlan>,
}
impl SitePlan {
    pub fn stations(&self) -> u32 { self.lines.iter().map(|l| l.stations as u32).sum() }
}

#[derive(Clone, Debug)]
pub struct FirmPlan {
    pub sites: Vec<SitePlan>,
}
impl FirmPlan {
    pub fn stations(&self) -> u32 { self.sites.iter().map(|s| s.stations()).sum() }
}

/// What the plan asks of one recipe in this town.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub recipe: RecipeId,
    /// Hands the plan asks for (stations x population / 1000 x 7 / working days), before rounding.
    pub hands: f32,
    /// Stations given to it in the firms planned.
    pub stations: u32,
}

/// Days of the week that are not days of rest by custom (at least one).
pub fn working_days(c: &Codex) -> u32 { (7 - c.culture.rest_days.iter().filter(|d| **d < 7).count() as u32).max(1) }

/// Units a building of this type, footprint and height is divided into (as `World::add_building` reckons them).
pub fn units_of(t: &BuildingType, dims: (i32, i32), storeys: u8) -> u32 {
    ((t.units_per_10 * (dims.0 * dims.1) as f32 * storeys.max(1) as f32 / 10.0).round() as u32).max(1)
}

/// The most storeys a type may have with what is known (as `housing::storey_limit`); worked ground has one.
pub fn storey_limit(c: &Codex, t: &BuildingType) -> u8 { if t.class == BuildingClass::Ground { return 1; } t.max_storeys.max(1).saturating_add(c.level(Capability::Storeys)) }

/// The smallest footprint (and storeys) of a type that holds `units` units, a little varied; None if even the
/// largest will not.
pub fn footprint(c: &Codex, t: &BuildingType, units: u32, rng: &mut Rng) -> Option<((i32, i32), u8)> {
    // Ground worked by its stations is laid out as its type divides it, a station to so many tiles, not squeezed
    // onto the smallest plot that rounds up to one station (the land under each station is what it works).
    if t.class == BuildingClass::Ground { if let Some(x) = fit(c, t, units, rng, true) { return Some(x); } }
    fit(c, t, units, rng, false)
}

fn fit(c: &Codex, t: &BuildingType, units: u32, rng: &mut Rng, whole: bool) -> Option<((i32, i32), u8)> {
    let (lo, hi) = ((t.min_size.0.max(1) as i32, t.min_size.1.max(1) as i32), (t.max_size.0.max(t.min_size.0).max(1) as i32, t.max_size.1.max(t.min_size.1).max(1) as i32));
    let limit = storey_limit(c, t);
    for storeys in 1..=limit {
        let mut best: Option<((i32, i32), i32)> = None;
        for w in lo.0..=hi.0 {
            for h in lo.1..=hi.1 {
                if units_of(t, (w, h), storeys) < units { continue; }
                if whole && t.units_per_10 * (w * h) as f32 * storeys as f32 / 10.0 < units as f32 - 0.25 { continue; }
                // Smallest that will do, squarer preferred, with chance between near equals.
                let score = w * h * 10 + (w - h).abs() * 3 + rng.int(0, 8);
                if best.is_none_or(|b| score < b.1) { best = Some(((w, h), score)); }
            }
        }
        if let Some((d, _)) = best { return Some((d, storeys)); }
    }
    None
}

/// The most units one building of a type can hold.
pub fn capacity(c: &Codex, t: &BuildingType) -> u32 { units_of(t, (t.max_size.0.max(1) as i32, t.max_size.1.max(1) as i32), storey_limit(c, t)) }

/// A footprint for a building that is not sized by its units (a house, a hall, a square): drawn between its type's
/// smallest and largest, leaning small.
pub fn any_footprint(t: &BuildingType, rng: &mut Rng, lean: f32) -> (i32, i32) {
    let pick = |rng: &mut Rng, a: u8, b: u8| -> i32 { let (a, b) = (a.max(1) as f32, b.max(a).max(1) as f32); (a + (b - a) * rng.f32().powf(lean)).round() as i32 };
    (pick(rng, t.min_size.0, t.max_size.0), pick(rng, t.min_size.1, t.max_size.1))
}

/// What the founders lay in over the plan's bare standard of eating: the plan feeds the town exactly what hunger
/// drains, and a town that has nothing over goes hungry at the first slip (a hand short, a dish nobody near sells,
/// a day's custom gone to the far side of town); so whatever goes to feeding it is planned a sixth over.
pub const FOOD_MARGIN: f32 = 1.15;

/// Goods that go to feeding the town: what any way of eating uses up (fuel for the pot included), and what goes
/// into making those, all the way down. Bounded by the recipes and the depth of the codex's chains.
pub fn food_chain(c: &Codex) -> Vec<bool> {
    let mut food = vec![false; c.goods.len()];
    for p in &c.practices {
        if !p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0) { continue; }
        for (g, _) in &p.inputs { if c.goods.get(g.ix()).is_some_and(|d| d.class != GoodClass::Service) { food[g.ix()] = true; } }
    }
    for _ in 0..8 {
        let mut more = false;
        for r in &c.recipes {
            if !r.outputs.first().is_some_and(|(g, _)| food.get(g.ix()).copied().unwrap_or(false)) { continue; }
            for (g, _) in &r.inputs { if let Some(x) = food.get_mut(g.ix()) { if !*x { *x = true; more = true; } } }
        }
        if !more { break; }
    }
    food
}

/// The firms of the founding plan for a town of `pop`, and what each recipe was asked for and given.
pub fn firms(c: &Codex, pop: u32, rng: &mut Rng) -> (Vec<FirmPlan>, Vec<Target>) {
    let wd = working_days(c) as f32;
    let mut out: Vec<FirmPlan> = Vec::new();
    let mut targets = Vec::new();
    let food = food_chain(c);
    let asked = |rid: RecipeId, per_thousand: f32| -> Option<f32> {
        let r = c.recipes.get(rid.ix())?;
        let t = c.buildings.get(r.building.ix())?;
        if !planner::usable(c, r) || !c.building_known(t.id) || per_thousand <= 0.0 || r.labour.is_empty() { return None; }
        // What the plan asks of a recipe whose making has its seasons is its mean day's yield; kept from its good
        // seasons for its lean ones, some of that perishes on the way, so its makers are as many more as make that
        // good (`planner::kept_season` against the mean).
        let mean = if r.season.len() == c.seasons.len() && !r.season.is_empty() { r.season.iter().zip(&c.seasons).map(|(m, s)| m * s.days as f32).sum::<f32>() / crate::types::DAYS_PER_YEAR as f32 } else { 1.0 };
        let carry = (mean / planner::kept_season(c, r).max(1e-3)).clamp(1.0, 2.0);
        let margin = if r.outputs.first().is_some_and(|(g, _)| food.get(g.ix()).copied().unwrap_or(false)) { FOOD_MARGIN } else { 1.0 };
        Some(per_thousand * pop as f32 / 1000.0 * 7.0 / wd * carry * margin)
    };
    // Under a third of a pair of hands nobody here takes a trade up yet, where what it would make comes from
    // elsewhere: the traders carry it, or another trade here makes it. A good to be had no other way gets one maker
    // (the one the plan asks most of).
    let wants: Vec<(RecipeId, f32)> = c.founding.iter().filter_map(|&(rid, k)| asked(rid, k).map(|h| (rid, h))).collect();
    let carried = |g: GoodId| c.outside.every_days > 0 && c.outside.capacity > 0.0 && c.good(g).tradeable && c.good(g).outside_price > 0.0;
    let mut had: Vec<bool> = c.goods.iter().map(|g| carried(g.id)).collect();
    for (rid, _) in wants.iter().filter(|x| x.1 >= 0.34) { for (g, _) in &c.recipes[rid.ix()].outputs { had[g.ix()] = true; } }
    let mut lift: Vec<RecipeId> = Vec::new();
    for (rid, h) in &wants {
        let g = c.recipes[rid.ix()].outputs[0].0;
        if had[g.ix()] || wants.iter().any(|(r2, h2)| c.recipes[r2.ix()].outputs[0].0 == g && (*h2, std::cmp::Reverse(r2.0)) > (*h, std::cmp::Reverse(rid.0))) { continue; }
        for (o, _) in &c.recipes[rid.ix()].outputs { had[o.ix()] = true; }
        lift.push(*rid);
    }
    for &(rid, per_thousand) in &c.founding {
        let Some(r) = c.recipes.get(rid.ix()) else { continue };
        let Some(t) = c.buildings.get(r.building.ix()) else { continue };
        let Some(hands) = asked(rid, per_thousand) else { continue };
        if hands < 0.34 { targets.push(Target { recipe: rid, hands, stations: if lift.contains(&rid) { 1 } else { 0 } }); continue; }
        let total = (hands.round() as u32).max(1);
        let cap = capacity(c, t).max(1);
        let mean = 1.0 + r.overhead_hours.max(0.0) * (1.0 + 0.25 * c.level(Capability::Works) as f32);
        let mut left = total;
        let mut given = 0;
        while left > 0 {
            let size = ((mean * rng.gauss(0.0, 0.5).exp()).round() as u32).clamp(1, left);
            // Leave no sliver: what is left beside a firm too small for it joins it.
            let size = if left - size > 0 && (left - size) as f32 <= 0.34 * mean { left } else { size };
            left -= size;
            given += size;
            // The plan's stations are its batches' hours; the firm's overhead is worked off first, so it has the
            // hands for that besides (a station for each working day of it).
            let size = size + (r.overhead_hours.max(0.0) / planner::STATION_HOURS).round() as u32;
            // The firm's premises: as many as its size needs, and now and then two where one would do.
            let mut n_sites = size.div_ceil(cap);
            if n_sites == 1 && size >= 3 && rng.chance(0.12) { n_sites = 2; }
            let mut sites = Vec::new();
            for k in 0..n_sites {
                let st = size / n_sites + if k < size % n_sites { 1 } else { 0 };
                if st == 0 { continue; }
                let Some((dims, storeys)) = footprint(c, t, st, rng) else { continue };
                sites.push(SitePlan { kind: t.id, dims, storeys, res: r.site.map(|s| s.0), lines: vec![LinePlan { recipe: rid, stations: st as u16 }] });
            }
            if !sites.is_empty() { out.push(FirmPlan { sites }); }
        }
        targets.push(Target { recipe: rid, hands, stations: given });
    }
    // Some small firms do two things in one set of premises: where two firms of the same kind of premises (and the
    // same ground) are small enough to share one, now and then they are one firm.
    let mut i = 0;
    while i < out.len() {
        if out[i].sites.len() == 1 && out[i].stations() <= 2 && rng.chance(0.15) {
            let (kind, res) = (out[i].sites[0].kind, out[i].sites[0].res);
            let other = (i + 1..out.len()).find(|&j| out[j].sites.len() == 1 && out[j].stations() <= 2 && out[j].sites[0].kind == kind && out[j].sites[0].res == res && out[j].sites[0].lines[0].recipe != out[i].sites[0].lines[0].recipe);
            if let Some(j) = other {
                let t = &c.buildings[kind.ix()];
                let st = out[i].stations() + out[j].stations();
                if let Some((dims, storeys)) = footprint(c, t, st, rng) {
                    let mut lines = out[j].sites[0].lines.clone();
                    out[i].sites[0].lines.append(&mut lines);
                    out[i].sites[0].dims = dims;
                    out[i].sites[0].storeys = storeys;
                    out.remove(j);
                }
            }
        }
        i += 1;
    }
    rng.shuffle(&mut out);
    // The one maker of each good to be had no other way, a station and its overhead's, set up after the rest (on
    // dice of its own, so that the plan's other draws are as they were).
    for rid in lift {
        let r = &c.recipes[rid.ix()];
        let t = &c.buildings[r.building.ix()];
        let st = 1 + (r.overhead_hours.max(0.0) / planner::STATION_HOURS).round() as u32;
        let Some((dims, storeys)) = footprint(c, t, st, &mut Rng::new(c.seed ^ (0x9E37 + rid.0 as u64))) else { continue };
        out.push(FirmPlan { sites: vec![SitePlan { kind: t.id, dims, storeys, res: r.site.map(|s| s.0), lines: vec![LinePlan { recipe: rid, stations: st as u16 }] }] });
    }
    (out, targets)
}

/// A dwelling to be put up: its type, footprint, height and how many households it holds.
#[derive(Clone, Debug)]
pub struct HomePlan {
    pub kind: BuildingTypeId,
    pub dims: (i32, i32),
    pub storeys: u8,
    pub units: u32,
    pub quality: f32,
}

/// The dwellings for `households` households (and a few to spare): mostly houses of the founding house type and
/// whatever other one-household types are known, the rest in blocks of many units where such are known.
pub fn dwellings(c: &Codex, households: u32, rng: &mut Rng) -> Vec<HomePlan> {
    let known: Vec<&BuildingType> = c.buildings.iter().filter(|b| b.class == BuildingClass::Dwelling && c.building_known(b.id)).collect();
    let single = |b: &&BuildingType| units_of(b, (b.max_size.0 as i32, b.max_size.1 as i32), 1) <= 1;
    let houses: Vec<&BuildingType> = known.iter().copied().filter(single).collect();
    let blocks: Vec<&BuildingType> = known.iter().copied().filter(|b| !single(b)).collect();
    let mut out = Vec::new();
    let spare = (households as f32 * 0.04).ceil() as u32 + 1;
    let block_share = if blocks.is_empty() { 0.0 } else { rng.range(0.15, 0.4) * (1.0 + 0.1 * (households as f32 / 100.0).max(1.0).ln()) };
    let in_blocks = (households as f32 * block_share.min(0.6)).round() as u32;
    let mut got = 0;
    while got < in_blocks && !blocks.is_empty() {
        let t = blocks[rng.index(blocks.len())];
        let dims = any_footprint(t, rng, 1.0);
        let storeys = rng.int(1, storey_limit(c, t) as i32) as u8;
        let units = units_of(t, dims, storeys);
        got += units;
        out.push(HomePlan { kind: t.id, dims, storeys, units, quality: t.quality });
    }
    let want_houses = (households + spare).saturating_sub(got);
    let house = c.landmarks.house;
    for _ in 0..want_houses {
        let t = if houses.is_empty() || (c.building_known(house) && rng.chance(0.7)) { c.building(house) } else { houses[rng.index(houses.len())] };
        let dims = any_footprint(t, rng, 1.6);
        let units = units_of(t, dims, 1);
        out.push(HomePlan { kind: t.id, dims, storeys: 1, units, quality: t.quality });
    }
    out
}
