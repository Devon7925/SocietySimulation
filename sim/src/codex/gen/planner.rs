//! The planner: proof that a town can live on a codex, and the arithmetic
//! behind base prices and the founding plan.
//!
//! Everything here is reckoned per thousand people per day, in hours of
//! labour. The steps:
//!
//! 1. `unit_costs`: the labour embodied in a unit of each good by the
//!    cheapest chain of usable recipes (materials, the wear of tools, a share
//!    of overhead), iterated to a fixed point so that tools made with tools
//!    come out right. What cannot be made here but the traders carry costs
//!    what it sells for, in hours at the base wage.
//! 2. The subsistence standard (`basket`): for each want, the cheapest
//!    sorts of practice that take goods, enough of them to make good
//!    `STANDARD` of the day's fall (the rest is met by what costs nothing, or
//!    gone without); every household's dwelling kept up; tools replaced as
//!    they wear.
//! 3. `plan`: the batches of each recipe that supply that, the labour they
//!    take, and on top a quarter of the town's labour in services and
//!    comforts. Stations per thousand people follow.
//!
//! The generator (`settle`) scales every recipe's hours by one factor so
//! that subsistence takes about half the labour a town supplies, then sets
//! `labour_hours`, prices and `Codex::founding` from the result.
//! `liveability` re-derives all of it from a finished codex alone.
use super::*;

/// Share of people who are working-age adults, and the hours each offers on a work day.
pub const ADULT_SHARE: f32 = 0.55;
pub const HOURS_OFFERED: f32 = 8.0;
/// People to a household.
pub const HOUSEHOLD: f32 = 4.0;
/// Hours a work station is manned in a day: a station is one pair of hands at a recipe for a working day.
pub const STATION_HOURS: f32 = 8.0;
/// The share of each want's daily fall that the subsistence standard makes good with goods
/// (the body's needs in full; health mostly mends with rest; the others are kept around two-thirds).
pub const STANDARD: [f32; N_WANT] = [1.0, 1.0, 0.65, 0.65, 0.35, 0.65, 0.65, 0.65, 0.0];
/// The share of the town's labour the founding plan puts into services and comforts beyond subsistence.
pub const COMFORT_SHARE: f32 = 0.25;
/// The share of households the founding plan supposes to hold the kit for each comfort that needs one.
pub const COMFORT_KITS: f32 = 0.35;
/// What a by-product bears of a batch's cost, unit for unit, against the chief output.
pub const BYPRODUCT_WEIGHT: f32 = 0.25;

/// Hours of labour a thousand people offer in a day, averaged over the week.
pub fn labour_supply(c: &Codex) -> f32 {
    let work_days = 7.0 - c.culture.rest_days.len().min(7) as f32;
    1000.0 * ADULT_SHARE * HOURS_OFFERED * work_days / 7.0
}

/// Can this recipe be used with what is known now?
pub fn usable(c: &Codex, r: &Recipe) -> bool {
    c.has(r.tech) && c.buildings.get(r.building.ix()).map(|b| c.has(b.tech)).unwrap_or(false)
}

/// Hours of work (all crafts) in one batch.
pub fn batch_hours(r: &Recipe) -> f32 {
    r.labour.iter().map(|l| l.1).sum()
}

/// A batch's share of its firm's daily overhead, for a firm of the size the overhead suggests
/// (one station more than its hours of overhead).
pub fn overhead_per_batch(r: &Recipe) -> f32 {
    r.overhead_hours * batch_hours(r) / (STATION_HOURS * (1.0 + r.overhead_hours))
}

/// What a batch yields of its i-th output on an average day of the year, with what is known now.
pub fn mean_output(c: &Codex, r: &Recipe, i: usize) -> f32 {
    let season: f32 = if r.season.len() == c.seasons.len() && !r.season.is_empty() {
        r.season.iter().zip(&c.seasons).map(|(m, s)| m * s.days as f32).sum::<f32>() / crate::types::DAYS_PER_YEAR as f32
    } else {
        1.0
    };
    r.outputs[i].1 * season * c.yield_of.get(r.id.ix()).copied().unwrap_or(1.0)
}

/// The steady day's yield, as a multiple of a batch's, of a recipe whose making has its seasons, when what it
/// makes beyond that is kept for the days it makes less, losing each night what of its chief output perishes:
/// the most that can be drawn every day of the year, found by halving between its leanest season and its mean
/// (1 for a recipe with no seasons). Bounded by the halvings and three years of days.
pub fn kept_season(c: &Codex, r: &Recipe) -> f32 {
    if r.season.len() != c.seasons.len() || r.season.is_empty() { return 1.0; }
    let p = r.outputs.first().map(|(g, _)| c.goods.get(g.ix()).map(|x| x.perish).unwrap_or(0.0).clamp(0.0, 1.0)).unwrap_or(0.0);
    let prof: Vec<f32> = (0..crate::types::DAYS_PER_YEAR).map(|d| r.season.get(c.season_on(d).ix()).copied().unwrap_or(1.0).max(0.0)).collect();
    let mean = prof.iter().sum::<f32>() / prof.len() as f32;
    let feasible = |rate: f32| {
        let mut store = 0.0f32;
        for year in 0..3 {
            for m in &prof {
                store += m - rate;
                if store < -1e-4 { if year == 2 { return false; } store = 0.0; }
                store *= 1.0 - p;
            }
        }
        true
    };
    let (mut lo, mut hi) = (prof.iter().cloned().fold(f32::INFINITY, f32::min), mean);
    for _ in 0..24 { let mid = 0.5 * (lo + hi); if feasible(mid) { lo = mid; } else { hi = mid; } }
    lo
}

/// What a tile of ground holding a resource gives up in a working day to the stations on it at full use: the most
/// any recipe working it draws, at the stations its building puts on a tile, for a station's hours. (A seam's or a
/// soil's worth is reckoned in tiles because that is how the land lies: a parcel holds as much as it has tiles of it.)
pub fn tile_draw(c: &Codex, res: ResourceId) -> f32 {
    let mut most = 0.0f32;
    for r in &c.recipes {
        let Some((x, q)) = r.site else { continue };
        if x != res || q <= 0.0 { continue; }
        let Some(t) = c.buildings.get(r.building.ix()) else { continue };
        most = most.max(q * STATION_HOURS / batch_hours(r).max(0.1) * t.units_per_10 / 10.0);
    }
    most
}

/// What a tile holding a resource holds at the founding: two years' working of it at full use for what comes back
/// (`ResourceDef::renewal` > 0), six for a seam; a nominal four where nothing works it.
pub fn tile_stock(c: &Codex, res: ResourceId) -> f32 {
    let draw = tile_draw(c, res);
    if draw <= 0.0 { return 4.0; }
    let days = if c.resources.get(res.ix()).is_some_and(|d| d.renewal > 0.0) { 2.0 * crate::types::DAYS_PER_YEAR as f32 } else { 6.0 * crate::types::DAYS_PER_YEAR as f32 };
    (draw * days).max(4.0)
}

/// Tiles a deposit of a resource covers, reckoned from what it holds at most.
pub fn deposit_tiles(c: &Codex, res: ResourceId, cap: f32) -> f32 { cap / tile_stock(c, res).max(1e-3) }

/// The land's renewal, set once the recipes' hours are settled: what a tile of each resource that comes back
/// regains a day, enough that the stations on ground that holds it (most of it, as the founding sites them) can
/// work it every working day without wearing it out, and something over - more or less over by the resource's own
/// fertility as it was drawn (`ResourceDef::renewal` holds that draw, within its kind's range, until now).
pub(crate) fn set_renewal(g: &mut Gen) {
    let wd = (7.0 - g.c.culture.rest_days.iter().filter(|d| **d < 7).count() as f32).max(1.0) / 7.0;
    for i in 0..g.c.resources.len() {
        let r0 = g.c.resources[i].renewal;
        if r0 <= 0.0 { continue; }
        let (lo, hi) = match g.res_kind.get(i) {
            Some(ResKind::Soil) => (0.5, 2.0),
            Some(ResKind::Stand) => (0.2, 1.0),
            Some(ResKind::Water) => (1.0, 3.0),
            Some(ResKind::Run) => (0.3, 1.0),
            _ => (0.0, 1.0),
        };
        let fertile = ((r0 - lo) / (hi - lo)).clamp(0.0, 1.0);
        let draw = tile_draw(&g.c, ResourceId(i as u16));
        if draw <= 0.0 { continue; }
        let per_tile = draw * wd * (1.3 + 0.6 * fertile);
        g.c.resources[i].renewal = round_to(per_tile, 3).max(0.001);
    }
}

/// What a store of a seasonal recipe's chief output holds at the start of a day of the year, kept as
/// `kept_season` keeps it (drawn on evenly at its steady rate, losing what perishes each night), as days of making
/// at a multiplier of one: what a town that has lived some years by its seasons has put by on that day. 0 for a
/// recipe with no seasons. Bounded by the halvings and three years of days.
pub fn kept_store(c: &Codex, r: &Recipe, day_of_year: u32) -> f32 {
    if r.season.len() != c.seasons.len() || r.season.is_empty() { return 0.0; }
    let p = r.outputs.first().map(|(g, _)| c.goods.get(g.ix()).map(|x| x.perish).unwrap_or(0.0).clamp(0.0, 1.0)).unwrap_or(0.0);
    let rate = kept_season(c, r);
    let prof: Vec<f32> = (0..crate::types::DAYS_PER_YEAR).map(|d| r.season.get(c.season_on(d).ix()).copied().unwrap_or(1.0).max(0.0)).collect();
    let mut store = 0.0f32;
    for year in 0..3 {
        for (d, m) in prof.iter().enumerate() {
            if year == 2 && d as u32 == day_of_year % crate::types::DAYS_PER_YEAR { return store; }
            store = (store + m - rate).max(0.0) * (1.0 - p);
        }
    }
    store
}

/// What a batch uses of an input, with what thrift is known.
pub fn input_need(c: &Codex, r: &Recipe, good: GoodId, qty: f32) -> f32 {
    qty * c.thrift_of.iter().filter(|t| t.0 == r.id && t.1 == good).map(|t| t.2).product::<f32>()
}

/// Units of a tool worn away by one batch.
pub fn tool_wear(c: &Codex, r: &Recipe, tool: GoodId, qty: f32) -> f32 {
    let life = c.goods[tool.ix()].life_days.max(1.0);
    qty * (batch_hours(r) / STATION_HOURS) / life
}

/// Where a unit of a good comes from at least cost.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// Neither made here with what is known nor carried by the traders.
    None,
    /// Made by this recipe. For a good that has a recipe of its own this is always one that makes it as
    /// its chief output; only what has none (a hide, a bone) is reckoned as the by-product it is.
    Made(RecipeId),
    /// Bought from outside.
    Bought,
}

#[derive(Clone, Debug)]
pub struct Costs {
    /// Labour-hours in a unit of each good (infinite where it cannot be had).
    pub hours: Vec<f32>,
    pub source: Vec<Source>,
    /// True where the good is bought from outside or has something bought in its chain.
    pub imported: Vec<bool>,
}

/// Hours a unit from outside costs: its selling price there at the base wage.
pub fn import_hours(c: &Codex, g: &GoodDef) -> f32 {
    if g.tradeable && g.outside_price > 0.0 && c.base_wage > 0.0 { g.outside_price * c.outside.sell / c.base_wage } else { f32::INFINITY }
}

fn batch_cost(c: &Codex, r: &Recipe, cost: &[f32], with_tools: bool) -> f32 {
    let mut total = batch_hours(r) + overhead_per_batch(r);
    for (g, q) in &r.inputs {
        total += input_need(c, r, *g, *q) * cost[g.ix()];
    }
    if with_tools {
        for (g, q) in &r.tools {
            total += tool_wear(c, r, *g, *q) * cost[g.ix()];
        }
    }
    total
}

/// The share of a batch's cost each output bears.
fn output_shares(c: &Codex, r: &Recipe) -> Vec<f32> {
    let w: Vec<f32> = (0..r.outputs.len()).map(|i| mean_output(c, r, i) * if i == 0 { 1.0 } else { BYPRODUCT_WEIGHT }).collect();
    let total: f32 = w.iter().sum();
    w.iter().map(|x| if total > 0.0 { x / total } else { 0.0 }).collect()
}

/// One reckoning of every good's cost from the costs before: the cheapest recipe for each.
/// `fixed`: goods whose cost is given (bought). `by_ok`: goods that may be reckoned as by-products.
fn sweep(c: &Codex, ok: &[bool], by_ok: &[bool], fixed: &[Option<f32>], cost: &[f32], with_tools: bool) -> (Vec<f32>, Vec<Source>) {
    let mut next: Vec<f32> = fixed.iter().map(|f| f.unwrap_or(f32::INFINITY)).collect();
    let mut src: Vec<Source> = fixed.iter().map(|f| if f.is_some() { Source::Bought } else { Source::None }).collect();
    for (ri, r) in c.recipes.iter().enumerate() {
        if !ok[ri] {
            continue;
        }
        let total = batch_cost(c, r, cost, with_tools);
        if !total.is_finite() {
            continue;
        }
        let shares = output_shares(c, r);
        for (i, (g, _)) in r.outputs.iter().enumerate() {
            let q = mean_output(c, r, i);
            if q <= 0.0 || fixed[g.ix()].is_some() || (i > 0 && !by_ok[g.ix()]) {
                continue;
            }
            let u = total * shares[i] / q;
            if u < next[g.ix()] {
                next[g.ix()] = u;
                src[g.ix()] = Source::Made(r.id);
            }
        }
    }
    (next, src)
}

/// Labour embodied in each good by the cheapest chain. `all`: as if every tech were known
/// (what a thing would cost once discovered); otherwise with what is known now.
/// A good is bought from outside only where the town cannot make it.
pub fn unit_costs(c: &Codex, all: bool) -> Costs {
    let n = c.goods.len();
    let mut ok: Vec<bool> = c.recipes.iter().map(|r| (all || usable(c, r)) && !r.outputs.is_empty() && batch_hours(r) > 0.0).collect();
    let mut cost = vec![f32::INFINITY; n];
    let mut source = vec![Source::None; n];
    let mut by_ok = vec![true; n];
    let mut fixed: Vec<Option<f32>> = vec![None; n];
    // First without the wear of tools, so that tools made with tools get a first price.
    for _round in 0..4 {
        let mut has_main = vec![false; n];
        let mut has_any = vec![false; n];
        for (ri, r) in c.recipes.iter().enumerate() {
            if ok[ri] {
                has_main[r.outputs[0].0.ix()] = true;
                for (g, _) in &r.outputs {
                    has_any[g.ix()] = true;
                }
            }
        }
        by_ok = has_main.iter().map(|m| !m).collect();
        // What no usable recipe yields is bought, if the traders carry it.
        fixed = c.goods.iter().map(|g| if has_any[g.id.ix()] { None } else { Some(import_hours(c, g)).filter(|h| h.is_finite()) }).collect();
        for stage in 0..3 {
            cost = fixed.iter().map(|f| f.unwrap_or(f32::INFINITY)).collect();
            for _ in 0..64 {
                let (next, src) = sweep(c, &ok, &by_ok, &fixed, &cost, false);
                let same = next.iter().zip(&cost).all(|(a, b)| a == b);
                cost = next;
                source = src;
                if same {
                    break;
                }
            }
            // What has a recipe of its own that cannot be worked may yet come as a by-product; failing that, be bought.
            let mut more = false;
            for g in &c.goods {
                let i = g.id.ix();
                if source[i] != Source::None {
                    continue;
                }
                if stage == 0 && !by_ok[i] {
                    by_ok[i] = true;
                    more = true;
                } else if stage == 1 {
                    let h = import_hours(c, g);
                    if h.is_finite() {
                        fixed[i] = Some(h);
                        more = true;
                    }
                }
            }
            if !more && stage >= 1 {
                break;
            }
        }
        // A recipe whose tools cannot be had cannot be used; drop any such and reckon again.
        let mut dropped = false;
        for (ri, r) in c.recipes.iter().enumerate() {
            if ok[ri] && r.tools.iter().any(|t| !cost[t.0.ix()].is_finite()) {
                ok[ri] = false;
                dropped = true;
            }
        }
        if !dropped {
            break;
        }
    }
    // Then with wear, to a fixed point.
    for _ in 0..40 {
        let (next, src) = sweep(c, &ok, &by_ok, &fixed, &cost, true);
        let mut moved = 0.0f32;
        for i in 0..n {
            if next[i].is_finite() && cost[i].is_finite() {
                moved = moved.max((next[i] - cost[i]).abs() / cost[i].max(1e-6));
            }
        }
        cost = next;
        source = src;
        if moved < 1e-5 {
            break;
        }
    }
    let mut imported: Vec<bool> = source.iter().map(|s| *s == Source::Bought).collect();
    for _ in 0..8 {
        let mut changed = false;
        for i in 0..n {
            if let Source::Made(r) = source[i] {
                if !imported[i] && c.recipes[r.ix()].inputs.iter().any(|x| imported[x.0.ix()]) {
                    imported[i] = true;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    Costs { hours: cost, source, imported }
}

/// Floor of a typical building of a type, in tiles.
pub fn typical_floor(b: &BuildingType) -> f32 {
    (b.min_size.0 as f32 * b.min_size.1 as f32 + b.max_size.0 as f32 * b.max_size.1 as f32) / 2.0
}

/// Hours of labour to put up ten tiles of a building type: its materials at their unit costs, and the builders' hours.
pub fn building_cost(costs: &Costs, b: &BuildingType) -> f32 {
    b.build_hours + b.materials.iter().map(|(g, q)| q * costs.hours[g.ix()]).filter(|x| x.is_finite()).sum::<f32>()
}

/// Can this practice be done with what is known and can be had?
pub fn practicable(c: &Codex, costs: &Costs, p: &Practice) -> bool {
    c.has(p.tech)
        && p.inputs.iter().map(|x| x.0).chain(p.kit.iter().copied()).all(|g| costs.hours[g.ix()].is_finite())
        && match p.venue {
            Venue::At(b) => c.buildings.get(b.ix()).map(|b| c.has(b.tech)).unwrap_or(false),
            _ => true,
        }
}

/// Hours of labour in what one session of a practice uses up, per person.
pub fn session_cost(costs: &Costs, p: &Practice) -> f32 {
    p.inputs.iter().map(|(g, q)| q * costs.hours[g.ix()]).sum()
}

/// Hours of labour a day in keeping a practice's kit, per person: its wear, shared among the household.
pub fn kit_cost(c: &Codex, costs: &Costs, p: &Practice) -> f32 {
    p.kit.iter().map(|g| costs.hours[g.ix()] / c.goods[g.ix()].life_days.max(1.0) / HOUSEHOLD).sum()
}

/// The want a practice chiefly answers.
pub fn chief_want(p: &Practice) -> Option<Want> {
    p.yields.iter().filter(|y| y.1 > 0.0).max_by(|a, b| a.1.total_cmp(&b.1)).map(|y| y.0)
}

/// Share of the year a practice can be done in.
fn open_share(c: &Codex, p: &Practice) -> f32 {
    let season = if p.seasons.is_empty() { 1.0 } else { c.seasons.iter().filter(|s| p.seasons.contains(&s.id)).map(|s| s.days as f32).sum::<f32>() / crate::types::DAYS_PER_YEAR as f32 };
    let days = if p.rest_day_only { c.culture.rest_days.len() as f32 / 7.0 } else { 1.0 };
    season * days
}

/// Two practices are of one sort if they differ only in which goods they take (two meals of different loaves).
fn same_sort(a: &Practice, b: &Practice) -> bool {
    a.slots == b.slots && a.company == b.company && std::mem::discriminant(&a.venue) == std::mem::discriminant(&b.venue) && a.yields == b.yields && a.inputs.len() == b.inputs.len() && a.kit.len() == b.kit.len()
}

/// The subsistence standard.
#[derive(Clone, Debug)]
pub struct Basket {
    /// Sessions of each practice per person per day.
    pub sessions: Vec<f32>,
    /// The share of households that hold each good as kit.
    pub kit: Vec<f32>,
    /// Points of each want a day the standard asks for that no practice with goods can supply.
    pub unmet: [f32; N_WANT],
    /// Hours of labour a day per thousand people, by want (at unit costs).
    pub hours: [f32; N_WANT],
}

/// The subsistence standard: for each want, the three cheapest sorts of practice that take goods and can be
/// done without buying a service at someone's premises (where a want has none such, subsistence leaves it
/// to what costs nothing), sharing the points the standard asks for half, three tenths and a fifth; each sort's share split among
/// its cheapest variants, as tastes differ. Fare costing over two and a half times as much per point as the
/// cheapest is left out. Sustenance is never met from anything with an import in its chain.
pub fn basket(c: &Codex, costs: &Costs) -> Basket {
    let mut b = Basket { sessions: vec![0.0; c.practices.len()], kit: vec![0.0; c.goods.len()], unmet: [0.0; N_WANT], hours: [0.0; N_WANT] };
    let mut got = [0.0f32; N_WANT];
    for w in ALL_WANTS {
        let wi = w as usize;
        let mut need = STANDARD[wi] * c.want_fall[wi] - got[wi];
        // Food is planned by the meals people eat by custom, whatever a meal comes to: a larger customary meal is
        // more food, not fewer meals.
        if w == Want::Sustenance { need *= (c.culture.meals as f32 * c.culture.meal / c.want_fall[wi].max(1e-3)).max(1.0); }
        if need <= 0.0 {
            continue;
        }
        // (cost per point, practice)
        let mut fit: Vec<(f32, usize)> = Vec::new();
        for (pi, p) in c.practices.iter().enumerate() {
            if !practicable(c, costs, p) || chief_want(p) != Some(w) || p.vice >= 0.3 || p.rest_day_only || p.min_age > 16.0 || p.max_age < 60.0 || matches!(p.venue, Venue::At(_)) {
                continue;
            }
            if w == Want::Sustenance && p.inputs.iter().any(|x| costs.imported[x.0.ix()]) {
                continue;
            }
            let cost = session_cost(costs, p) + kit_cost(c, costs, p);
            let y = p.yields.iter().find(|y| y.0 == w).map(|y| y.1).unwrap_or(0.0);
            if cost <= 0.0 || y <= 0.0 {
                continue;
            }
            fit.push((cost / y, pi));
        }
        fit.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // With food a point is a point: nobody on a subsistence standard eats what costs over two and a half times
        // as much per point as the cheapest fare. (The other wants are answered by a mix of different doings.)
        if let (Want::Sustenance, Some(cheapest)) = (w, fit.first().map(|f| f.0)) {
            fit.retain(|f| f.0 <= cheapest * 2.5);
        }
        // Gather into sorts, cheapest first, up to three variants of each.
        let mut sorts: Vec<Vec<usize>> = Vec::new();
        for (_, pi) in &fit {
            match sorts.iter_mut().find(|s| same_sort(&c.practices[s[0]], &c.practices[*pi])) {
                Some(s) => {
                    if s.len() < 3 {
                        s.push(*pi);
                    }
                }
                None => sorts.push(vec![*pi]),
            }
        }
        sorts.truncate(3);
        let weights: &[f32] = match sorts.len() {
            0 => {
                b.unmet[wi] = need;
                continue;
            }
            1 => &[1.0],
            2 => &[0.6, 0.4],
            _ => &[0.5, 0.3, 0.2],
        };
        for (sort, share) in sorts.iter().zip(weights) {
            for pi in sort {
                let p = &c.practices[*pi];
                let share = share / sort.len() as f32;
                let y = p.yields.iter().find(|y| y.0 == w).map(|y| y.1).unwrap_or(1.0);
                // What can only be done part of the year is done that part of it.
                let s = (need * share / y).min(6.0) * open_share(c, p);
                b.sessions[*pi] += s;
                b.hours[wi] += 1000.0 * s * session_cost(costs, p);
                for (w2, y2) in &p.yields {
                    got[*w2 as usize] += s * y2;
                }
                for k in &p.kit {
                    // A household holds the kit if any of its people takes to the practice.
                    let held = (share * 3.0).min(1.0);
                    if held > b.kit[k.ix()] {
                        b.hours[wi] += 1000.0 / HOUSEHOLD * (held - b.kit[k.ix()]) * costs.hours[k.ix()] / c.goods[k.ix()].life_days.max(1.0);
                        b.kit[k.ix()] = held;
                    }
                }
            }
        }
    }
    b
}

/// What a day's doings draw from the town's makers: units of each good per thousand people.
fn final_demand(c: &Codex, sessions: &[f32], kit: &[f32]) -> Vec<f32> {
    let mut d = vec![0.0f32; c.goods.len()];
    for (pi, p) in c.practices.iter().enumerate() {
        if sessions[pi] > 0.0 {
            for (g, q) in &p.inputs {
                d[g.ix()] += 1000.0 * sessions[pi] * q;
            }
        }
    }
    for (gi, share) in kit.iter().enumerate() {
        if *share > 0.0 {
            d[gi] += 1000.0 / HOUSEHOLD * share / c.goods[gi].life_days.max(1.0);
        }
    }
    d
}

/// Batches of each recipe a day that supply a final demand, everything they use up in turn included.
/// What comes out as a by-product of batches run for something else is used before more is made.
/// Also returns the total drawn of each good (final demand plus what the makers themselves use).
pub fn batches_for(c: &Codex, costs: &Costs, demand: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let n = c.goods.len();
    let mut need = demand.to_vec();
    let mut batches = vec![0.0f32; c.recipes.len()];
    for _ in 0..80 {
        let mut by = vec![0.0f32; n];
        for (ri, r) in c.recipes.iter().enumerate() {
            if batches[ri] > 0.0 {
                for i in 1..r.outputs.len() {
                    by[r.outputs[i].0.ix()] += batches[ri] * mean_output(c, r, i);
                }
            }
        }
        let mut b = vec![0.0f32; c.recipes.len()];
        for g in 0..n {
            if need[g] <= 0.0 {
                continue;
            }
            if let Source::Made(r) = costs.source[g] {
                let rec = &c.recipes[r.ix()];
                if let Some(i) = rec.outputs.iter().position(|o| o.0.ix() == g) {
                    let q = mean_output(c, rec, i);
                    // By-products of other batches come first.
                    let spare = if i == 0 { by[g] } else { by[g] - batches[r.ix()] * q };
                    let rest = need[g] - spare.max(0.0);
                    if q > 0.0 && rest > 0.0 {
                        b[r.ix()] = b[r.ix()].max(rest / q);
                    }
                }
            }
        }
        let mut next = demand.to_vec();
        for (ri, r) in c.recipes.iter().enumerate() {
            if b[ri] <= 0.0 {
                continue;
            }
            for (g, q) in &r.inputs {
                next[g.ix()] += b[ri] * input_need(c, r, *g, *q);
            }
            for (g, q) in &r.tools {
                next[g.ix()] += b[ri] * tool_wear(c, r, *g, *q);
            }
        }
        let moved = next.iter().zip(&need).chain(b.iter().zip(&batches)).map(|(a, b)| (a - b).abs() / b.abs().max(1e-3)).fold(0.0f32, f32::max);
        need = next;
        batches = b;
        if moved < 1e-5 {
            break;
        }
    }
    (batches, need)
}

/// Hours of labour a day in a set of batches.
pub fn labour_in(c: &Codex, batches: &[f32]) -> f32 {
    c.recipes.iter().zip(batches).map(|(r, b)| b * (batch_hours(r) + overhead_per_batch(r))).sum()
}

/// What the town must make for the traders to pay for what it buys of them: added to `demand`
/// as more of its best-selling local good. Returns the hours of import the demand carried.
fn pay_for_imports(c: &Codex, costs: &Costs, demand: &mut [f32]) -> f32 {
    let (_, need) = batches_for(c, costs, demand);
    let mut coin = 0.0;
    let mut hours = 0.0;
    for (g, n) in need.iter().enumerate() {
        if costs.source[g] == Source::Bought && *n > 0.0 {
            coin += n * c.goods[g].outside_price * c.outside.sell;
            hours += n * costs.hours[g];
        }
    }
    if coin <= 0.0 {
        return 0.0;
    }
    // The export: whatever earns most coin per hour of work.
    let mut best: Option<(f32, usize)> = None;
    for g in &c.goods {
        let i = g.id.ix();
        if g.tradeable && g.outside_price > 0.0 && matches!(costs.source[i], Source::Made(_)) && !costs.imported[i] && costs.hours[i] > 0.0 && g.class != GoodClass::Service {
            let per_hour = g.outside_price * c.outside.buy / costs.hours[i];
            if best.map(|b| per_hour > b.0).unwrap_or(true) {
                best = Some((per_hour, i));
            }
        }
    }
    if let Some((_, i)) = best {
        demand[i] += coin / (c.goods[i].outside_price * c.outside.buy);
    }
    hours
}

/// The founding plan and the labour it takes, per thousand people per day.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Hours of labour offered.
    pub supply: f32,
    /// Hours the subsistence standard takes (housing's upkeep and the export work that pays for its imports included).
    pub subsistence: f32,
    /// Hours of services and comforts on top.
    pub comfort: f32,
    /// Of the subsistence hours: keeping up dwellings; and goods bought from outside, at their price in hours.
    pub housing: f32,
    pub imports: f32,
    /// The subsistence standard itself, and the batches a day that supply it alone.
    pub basket: Basket,
    pub subsistence_batches: Vec<f32>,
    /// Practices that can be done at the founding, counted by the want they chiefly answer.
    pub practices: [u8; N_WANT],
    /// Sessions of each practice per person per day, subsistence and comforts together.
    pub sessions: Vec<f32>,
    /// Batches of each recipe a day, and the stations that work them.
    pub batches: Vec<f32>,
    pub stations: Vec<(RecipeId, f32)>,
    /// A food bought from outside is in the subsistence standard (it never should be).
    pub sustenance_imported: bool,
}

pub fn plan(c: &Codex) -> Plan {
    let costs = unit_costs(c, false);
    let supply = labour_supply(c);
    let basket = basket(c, &costs);
    let mut practices = [0u8; N_WANT];
    for p in &c.practices {
        if practicable(c, &costs, p) {
            if let Some(w) = chief_want(p) {
                practices[w as usize] = practices[w as usize].saturating_add(1);
            }
        }
    }
    let sustenance_imported = c.practices.iter().enumerate().any(|(pi, p)| basket.sessions[pi] > 0.0 && chief_want(p) == Some(Want::Sustenance) && p.inputs.iter().any(|x| costs.imported[x.0.ix()]));
    // Every household's dwelling kept up: materials from the makers, hours from the builders.
    let (mut house_demand, mut builders, mut housing) = (Vec::new(), 0.0, 0.0);
    if let Some(house) = c.buildings.get(c.landmarks.house.ix()) {
        let per_day = 1000.0 / HOUSEHOLD * typical_floor(house) / 10.0 * house.upkeep / crate::types::DAYS_PER_YEAR as f32;
        house_demand = house.materials.iter().map(|(g, q)| (*g, per_day * q)).collect();
        builders = per_day * house.build_hours;
        housing = per_day * building_cost(&costs, house);
    }
    // The lender's trade, where it is known: a handling a day for every fifty people.
    let lending = c.lending.filter(|l| matches!(costs.source.get(l.ix()), Some(Source::Made(_))));
    // The labour a day's doings take, with the batches behind it.
    let work = |sessions: &[f32], kit: &[f32], comforts: bool| -> (f32, f32, Vec<f32>) {
        let mut demand = final_demand(c, sessions, kit);
        for (g, q) in &house_demand {
            demand[g.ix()] += q;
        }
        if let (true, Some(l)) = (comforts, lending) {
            demand[l.ix()] += 20.0;
        }
        let imports = pay_for_imports(c, &costs, &mut demand);
        let (batches, _) = batches_for(c, &costs, &demand);
        (labour_in(c, &batches) + builders, imports, batches)
    };
    let (subsistence, imports, subsistence_batches) = work(&basket.sessions, &basket.kit, false);

    // Comforts: a quarter of the town's labour, spread over what is sold at premises (most), vices and feasts,
    // and the better things used at home; with their kits in a share of households.
    let mut weights = vec![0.0f32; c.practices.len()];
    let mut kit = basket.kit.clone();
    for (pi, p) in c.practices.iter().enumerate() {
        if !practicable(c, &costs, p) {
            continue;
        }
        for k in &p.kit {
            kit[k.ix()] = kit[k.ix()].max(COMFORT_KITS);
        }
        if session_cost(&costs, p) <= 0.0 {
            continue;
        }
        let service = p.inputs.iter().any(|x| c.goods[x.0.ix()].class == GoodClass::Service);
        weights[pi] = match (service, chief_want(p)) {
            (true, Some(Want::Rest)) => 0.15,
            (true, _) if p.teaches.is_some() => 0.5,
            (true, Some(Want::Health)) | (true, Some(Want::Safety)) => 0.5,
            (true, _) => 1.0,
            (false, _) if p.vice >= 0.3 || p.rest_day_only => 0.6,
            (false, Some(Want::Sustenance)) | (false, Some(Want::Rest)) => 0.1,
            (false, _) => 0.35,
        };
    }
    let total_w: f32 = weights.iter().sum();
    // Sessions bought by an hour of comforts, shared out by weight.
    let per_hour: Vec<f32> = c.practices.iter().enumerate().map(|(pi, p)| if weights[pi] > 0.0 { weights[pi] / total_w / (1000.0 * session_cost(&costs, p)) } else { 0.0 }).collect();
    let with = |hours: f32| -> Vec<f32> { basket.sessions.iter().zip(&per_hour).map(|(s, x)| s + hours * x).collect() };
    let target = subsistence + COMFORT_SHARE * supply;
    // Labour grows very nearly in a straight line with the hours of comforts bought: a few steps of the secant find the quarter.
    let (base, _, _) = work(&basket.sessions, &kit, true);
    let mut hours = (target - base).max(0.0);
    if total_w > 0.0 && hours > 0.0 {
        for _ in 0..3 {
            let (got, _, _) = work(&with(hours), &kit, true);
            if got <= base || (got - target).abs() < 0.001 * target {
                break;
            }
            hours *= (target - base) / (got - base);
        }
    } else {
        hours = 0.0;
    }
    let sessions = with(hours);
    let (total, _, batches) = work(&sessions, &kit, true);
    let stations: Vec<(RecipeId, f32)> = c.recipes.iter().zip(&batches).filter(|(_, b)| **b > 1e-4).map(|(r, b)| (r.id, b * batch_hours(r) / STATION_HOURS)).collect();
    Plan { supply, subsistence, comfort: (total - subsistence).max(0.0), housing, imports, basket, subsistence_batches, practices, sessions, batches, stations, sustenance_imported }
}

/// The proof, in numbers, with whatever fails it.
#[derive(Clone, Debug)]
pub struct Liveability {
    /// Hours of labour a thousand people offer in a day.
    pub supply: f32,
    /// Shares of that supply: the subsistence standard; services and comforts on top; the stations of `Codex::founding`.
    pub subsistence: f32,
    pub comfort: f32,
    pub founding: f32,
    /// Shares of subsistence labour: by want (at unit costs), housing, and bought from outside.
    pub by_want: [f32; N_WANT],
    pub housing: f32,
    pub imports: f32,
    pub practices: [u8; N_WANT],
    /// Empty if the world is liveable.
    pub problems: Vec<String>,
}

pub fn liveability(c: &Codex) -> Liveability {
    let p = plan(c);
    let mut problems = Vec::new();
    let sub = if p.supply > 0.0 { p.subsistence / p.supply } else { f32::INFINITY };
    if !(0.45..=0.55).contains(&sub) {
        problems.push(format!("subsistence takes {:.1}% of labour (should be 45-55%)", sub * 100.0));
    }
    for w in ALL_WANTS {
        if p.practices[w as usize] < 3 {
            problems.push(format!("only {} founding practices answer {}", p.practices[w as usize], w.name()));
        }
    }
    if p.basket.unmet[Want::Sustenance as usize] > 0.0 || p.basket.unmet[Want::Rest as usize] > 0.0 {
        problems.push("no founding practice with local goods feeds or rests the town".into());
    }
    if p.sustenance_imported {
        problems.push("the town would depend on imports to eat".into());
    }
    let comfort = p.comfort / p.supply.max(1.0);
    if !(0.2..=0.3).contains(&comfort) {
        problems.push(format!("comforts in the founding plan take {:.1}% of labour (should be about 25%)", comfort * 100.0));
    }
    let founding_hours: f32 = c.founding.iter().map(|(r, s)| s * STATION_HOURS * (1.0 + overhead_per_batch(&c.recipes[r.ix()]) / batch_hours(&c.recipes[r.ix()]).max(1e-6))).sum();
    let founding = founding_hours / p.supply.max(1.0);
    if !(0.6..=0.8).contains(&founding) {
        problems.push(format!("the founding plan employs {:.1}% of labour (should be about 75%, less the builders)", founding * 100.0));
    }
    for (r, _) in &c.founding {
        if !usable(c, &c.recipes[r.ix()]) {
            problems.push(format!("the founding plan uses recipe {} which is not known at the founding", c.recipes[r.ix()].name));
        }
    }
    let sub_h = p.subsistence.max(1e-6);
    let mut by_want = [0.0; N_WANT];
    for i in 0..N_WANT {
        by_want[i] = p.basket.hours[i] / sub_h;
    }
    Liveability { supply: p.supply, subsistence: sub, comfort, founding, by_want, housing: p.housing / sub_h, imports: p.imports / sub_h, practices: p.practices, problems }
}

fn round_to(x: f32, places: i32) -> f32 {
    let m = 10f32.powi(places);
    (x * m).round() / m
}

/// Set the reference numbers on every good from the codex as it stands: embodied labour, base price, price outside.
fn price(g: &mut Gen) {
    let now = unit_costs(&g.c, false);
    let ever = unit_costs(&g.c, true);
    let wage = g.c.base_wage;
    let sell = g.c.outside.sell;
    for i in 0..g.c.goods.len() {
        let foreign = g.import_hours[i] > 0.0;
        let h = if foreign { g.import_hours[i] } else if matches!(now.source[i], Source::Made(_)) { now.hours[i] } else if ever.hours[i].is_finite() { ever.hours[i] } else { 0.0 };
        let good = &mut g.c.goods[i];
        good.labour_hours = h;
        good.base_price = h * wage;
        good.outside_price = if foreign { h * wage / sell } else if good.tradeable { good.base_price * g.gfactor[i] } else { 0.0 };
    }
}

/// Bring the world to its proper hardness and write down prices and the founding plan.
pub(crate) fn settle(g: &mut Gen) {
    for round in 0..6 {
        price(g);
        // Buildings cost what the generator meant them to, in hours, whatever they happen to be built of.
        let costs = unit_costs(&g.c, true);
        for b in 0..g.c.buildings.len() {
            let t = &g.c.buildings[b];
            let now = building_cost(&costs, t) * typical_floor(t) / 10.0;
            if now > 0.0 && g.btarget[b] > 0.0 {
                let f = g.btarget[b] / now;
                let t = &mut g.c.buildings[b];
                t.build_hours *= f;
                for m in t.materials.iter_mut() {
                    m.1 *= f;
                }
            }
        }
        let p = plan(&g.c);
        if p.subsistence <= 0.0 || !p.subsistence.is_finite() {
            break;
        }
        // One factor on all hours: the same world, harder or easier to live in.
        let s = g.hardship * p.supply / p.subsistence;
        g.scale *= s;
        for r in g.c.recipes.iter_mut() {
            for l in r.labour.iter_mut() {
                l.1 *= s;
            }
            r.overhead_hours *= s;
        }
        for t in g.c.buildings.iter_mut() {
            t.build_hours *= s;
        }
        for h in g.import_hours.iter_mut() {
            *h *= s;
        }
        if round >= 2 && (s - 1.0).abs() < 0.002 {
            break;
        }
    }
    // Tidy the numbers people will read.
    for r in g.c.recipes.iter_mut() {
        for l in r.labour.iter_mut() {
            l.1 = round_to(l.1, 3).max(0.001);
        }
        r.overhead_hours = round_to(r.overhead_hours, 2);
    }
    for t in g.c.buildings.iter_mut() {
        t.build_hours = round_to(t.build_hours, 1).max(0.1);
        for m in t.materials.iter_mut() {
            m.1 = round_to(m.1, 2).max(0.01);
        }
    }
    price(g);
    let p = plan(&g.c);
    g.c.founding = p.stations.iter().map(|(r, s)| (*r, round_to(*s, 3))).filter(|x| x.1 > 0.0).collect();
    for good in g.c.goods.iter_mut() {
        good.labour_hours = round_to(good.labour_hours, 4);
        good.base_price = round_to(good.base_price, 3);
        good.outside_price = round_to(good.outside_price, 3);
    }
}
