//! The town's budget: what a founded town can feed, employ, pay for and build, worked out from the codex and the
//! town as founded, without stepping it. A test oracle: what the simulation shows should agree with it, and where
//! it cannot (fed beyond what the land and the stations make, prices below what making costs), the gap is a bug
//! in behaviour; where the budget itself fails, the world or its founding is at fault.
//!
//! Everything is per day. Food is reckoned season by season: every line of every open firm run at full use (its
//! stations manned through the customary day, less its overhead), bounded by its land's renewal and by what the
//! lines upstream make of its inputs (shared out in proportion where they fall short; what nobody in town makes
//! and the traders carry is taken as to be had); what is left over is eaten by the ways of eating known, the
//! most filling for the coin first, for the points of sustenance it gives. Against that, the town drains its
//! people's sustenance want each day. Then a store is run day by day over three years - eating first what spoils
//! soonest, keeping the rest, losing each night what perishes - for how fed the town could be with ideal keeping,
//! and how big the store must grow.
use crate::codex::gen::planner;
use crate::codex::{GoodClass, Venue};
use crate::economy::book::{batch_hours, hours_a_day, is_service, standard_terms, work_slots};
use crate::types::*;

/// A season of food: points of sustenance a day the town can make at full use, and of those, what comes of goods
/// that keep (perish under a tenth a day).
#[derive(Clone, Debug, Default)]
pub struct SeasonFood {
    pub name: String,
    pub days: u16,
    pub points: f32,
    pub keeps: f32,
    /// Share of the food lines' batches the land bounds (rather than their hands or inputs).
    pub land_bound: f32,
    /// Share of the drain met on the season's days with ideal keeping (the store below), its days' mean.
    pub stored: f32,
    /// Points a day with every seasonal crop kept at the source to yield evenly (as the makers carry their making
    /// through its lean stretches: `economy::manage::carry_rate`), eaten by the season's ways; and of those, the
    /// points of fresh food (perishing a tenth a night or more), by its perishing: (perish, points).
    pub steady: f32,
    pub steady_fresh: Vec<(f32, f32)>,
}

/// What the town can be expected to eat, and so how many go to bed fed (`fed_from_eaten`), season by season:
/// the food made at full use (as far as the lines are manned) with every seasonal crop kept at its source and let
/// go evenly through the year, as its makers carry it (`SeasonFood::steady`); less what spoils between the making
/// and the eating of fresh food (made every day on a rota, eaten half that day and half the next morning); and
/// of what is left, what reaches the hungry (`EAT_REACH`).
#[derive(Clone, Debug, Default)]
pub struct FedOutlook {
    /// Nights the fresh food eaten has been kept, on the mean day; and the share of it lost so.
    pub nights_kept: f32,
    pub fresh_lost: f32,
    /// By season: (name, made with keeping at the source x drain, lost to spoiling x drain, eaten x drain, fed at
    /// 22:00).
    pub seasons: Vec<(String, f32, f32, f32, f32)>,
    pub eaten: f32,
    pub fed: f32,
}

/// Fed at 22:00 (the share of people whose sustenance stands at `HUNGRY` or above) from what the town eats in a
/// day, as a share of what it drains: what is eaten is spread unevenly over people and over the day (some eat
/// more than the drain, some less; the evening meal comes some hours before 22:00), so that a town eating its
/// whole drain still has some hungry at night, and one eating six tenths of it has half. Measured over calibration
/// runs (seeds 1, 4, 7 at 600 people, days 8 to 56; a day's reading within 0.05, a run's mean within 0.02):
/// fed = Phi((eaten - FED_MID) / FED_SPREAD).
pub const FED_MID: f32 = 0.60;
pub const FED_SPREAD: f32 = 0.30;
pub fn fed_from_eaten(eaten: f32) -> f32 { 0.5 * (1.0 + erf((eaten - FED_MID) / (FED_SPREAD * std::f32::consts::SQRT_2))) }

/// The error function (Abramowitz and Stegun 7.1.26, within 1.5e-7).
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0 - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_7) * t - 0.284_496_74) * t + 0.254_829_6) * t * (-x * x).exp();
    if x >= 0.0 { y } else { -y }
}

/// A craft: hours a day the town's lines and offices would take at full use, and the adults who could do it.
#[derive(Clone, Debug, Default)]
pub struct Craft {
    pub name: String,
    pub demand: f32,
    pub qualified: u32,
    pub engaged: u32,
}

/// What a unit of a good costs to make at reference prices for its inputs and the wage: on the mean day of its
/// year and in its leanest season.
#[derive(Clone, Debug, Default)]
pub struct BreakEven {
    pub name: String,
    pub reference: f32,
    pub mean: f32,
    pub worst: f32,
}

/// A recipe worked on land: its stations, what its land renews, and the free ground it could spread to.
#[derive(Clone, Debug, Default)]
pub struct LandUse {
    pub recipe: String,
    pub stations: u32,
    /// Batches a day at full use by hands, and as the worked parcels' renewal allows.
    pub by_hands: f32,
    pub by_land: f32,
    /// Parcels on sale, empty, with the deposit and room for its building; and the stations they would hold.
    pub free_parcels: u32,
    pub free_stations: u32,
    /// Tiles of the worked parcels that hold the resource, and of the parcels in all.
    pub tiles: f32,
    pub area: f32,
}

/// A year of food at full use.
#[derive(Clone, Debug, Default)]
pub struct Food {
    pub seasons: Vec<SeasonFood>,
    /// Year means of the share of the drain met: eating each day what that day makes; with ideal keeping.
    pub fed_bare: f32,
    pub fed_stored: f32,
    /// Most points the ideal store holds over the year, and as days of the drain.
    pub store_peak: f32,
    /// The foods the year's points come from: (name, points a day on the year's mean, perish a day).
    pub foods: Vec<(String, f32, f32)>,
    /// Points a day with every seasonal crop kept at the source to yield evenly through the year.
    pub kept: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Budget {
    pub people: u32,
    pub adults: u32,
    /// Points of sustenance the town drains a day.
    pub drain: f32,
    /// Food with the land as founded (the first two years) and on what it renews.
    pub founded: Food,
    pub sustained: Food,
    /// Food with the land as founded, each craft's lines manned only as far as the adults qualified for it go.
    pub staffed: Food,
    /// Ways of eating that take nothing (points a session).
    pub free_eating: f32,
    /// What it can be expected to eat, and how many go to bed fed, on the land as founded manned as far as the
    /// qualified go.
    pub fed: FedOutlook,
    pub crafts: Vec<Craft>,
    /// Hours a day: firms' lines at full use, public offices, and what the adults offer.
    pub firm_hours: f32,
    pub office_hours: f32,
    pub adult_hours: f32,
    pub engaged: u32,
    /// Stations of lines that make goods (not services): what a later half-day shift at every one would take on
    /// (`manage::hire`), hands who may hold it besides a day's engagement.
    pub later_stations: u32,
    /// Coin: the reference wage and the founded town's median; the subsistence standard a person a day at
    /// reference prices; a household's rent a day, people and engaged earners; hours of a working day.
    pub base_wage: f32,
    pub median_wage: f32,
    pub living: f32,
    pub rent: f32,
    pub household: f32,
    pub earners: f32,
    pub day_hours: f32,
    pub prices: Vec<BreakEven>,
    pub land: Vec<LandUse>,
    pub for_sale: u32,
    pub vacant_stations: u32,
}

/// Sustenance a session of a practice gives.
fn sustenance(p: &crate::codex::Practice) -> f32 { p.yields.iter().filter(|(x, _)| *x == Want::Sustenance).map(|(_, y)| *y).sum() }

/// A line's batches a day at full use: (by hands, by land). The land's bound is what its parcel renews a day -
/// or, `stock` true, that and what it holds now spread over two years (the founding lays down two years' working
/// of what comes back).
fn line_cap(w: &World, l: &crate::firm::Line, rg: &Regime) -> (f32, f32) {
    let stock = rg.stock;
    let r = w.codex.recipe(l.recipe);
    let (all, _) = batch_hours(r);
    let h = hours_a_day(&standard_terms(w, r, None));
    let works = w.codex.level(crate::codex::Capability::Works) as f32;
    let manned = r.labour.iter().map(|(s, _)| rg.staff.get(s.ix()).copied().unwrap_or(1.0)).fold(1.0f32, f32::min);
    let hands = ((l.stations.max(1) as f32 * h * manned - r.overhead_hours / (1.0 + 0.5 * works)) / all).max(0.0);
    let land = match r.site {
        Some((res, per)) if per > 0.0 => {
            let pc = &w.parcels[w.buildings[l.site.ix()].parcel.ix()];
            let d = pc.resources.iter().find(|d| d.res == res);
            let renew = d.map(|d| crate::economy::produce::renewal_of(w, d)).unwrap_or(0.0);
            let span = 2.0 * DAYS_PER_YEAR as f32;
            match d { Some(d) if stock => (d.amount / span + renew) / per, Some(d) if renew > 0.0 => renew.min(d.cap.max(renew)) / per, Some(d) => d.amount / per / span, None => 0.0 }
        }
        _ => f32::INFINITY,
    };
    (hands, land)
}

/// The season's multiplier on a recipe's output.
/// How the lines are reckoned to work: the land as founded (`stock`: its deposits spread over two years) or on
/// what it renews; and each craft's share of its hands that can be found (`staff`, by skill; none given, all).
#[derive(Clone, Debug, Default)]
struct Regime { stock: bool, staff: Vec<f32> }

/// The season's multiplier on a recipe's output; for `s` = `KEPT`, the most it can yield every day of the year
/// with what it makes kept from its good seasons for its lean ones (`kept_rate`).
fn season_mult(w: &World, r: &crate::codex::Recipe, s: usize) -> f32 {
    let m = if s == KEPT { kept_rate(w, r) } else if r.season.len() == w.codex.seasons.len() { r.season.get(s).copied().unwrap_or(1.0).max(0.0) } else { 1.0 };
    m * w.codex.yield_now(r.id)
}
const KEPT: usize = usize::MAX;

/// See `planner::kept_season`.
pub fn kept_rate(w: &World, r: &crate::codex::Recipe) -> f32 { planner::kept_season(&w.codex, r) }

/// What the town has left a day for its households in season `s` (units of each good), every line at full use;
/// and the share of food lines' batches the land bounds. Goods nobody in town makes but the traders carry are
/// to be had (`imported`).
fn flow(w: &World, s: usize, food: &[bool], rg: &Regime) -> (Vec<f32>, f32, Vec<bool>) {
    let n = w.codex.goods.len();
    let lines: Vec<(crate::firm::Line, f32, f32)> = w.firms.iter().filter(|f| f.open).flat_map(|f| f.lines.iter().copied()).map(|l| { let (h, d) = line_cap(w, &l, rg); (l, h, d) }).collect();
    let mut made_here = vec![false; n];
    for (l, ..) in &lines { for (g, _) in &w.codex.recipe(l.recipe).outputs { made_here[g.ix()] = true; } }
    let imported: Vec<bool> = w.codex.goods.iter().map(|g| !made_here[g.id.ix()] && g.tradeable && g.outside_price > 0.0).collect();
    let mut b: Vec<f32> = lines.iter().map(|(_, h, d)| h.min(*d)).collect();
    let mut made = vec![0.0f32; n];
    let mut used = vec![0.0f32; n];
    // Each line works as far as its inputs go, shared in proportion among those who use them: a line short of
    // an input slows by the square root of its shortfall, one with to spare speeds up toward its bound, until they
    // agree (bounded by the steps).
    let cap: Vec<f32> = b.clone();
    for _ in 0..200 {
        made.iter_mut().for_each(|x| *x = 0.0);
        used.iter_mut().for_each(|x| *x = 0.0);
        for (k, (l, ..)) in lines.iter().enumerate() {
            let r = w.codex.recipe(l.recipe);
            let m = season_mult(w, r, s);
            for (g, q) in &r.outputs { made[g.ix()] += b[k] * q * m; }
            for (g, q) in &r.inputs { used[g.ix()] += b[k] * q * w.codex.thrift(r.id, *g); }
        }
        let mut moved = false;
        for (k, (l, ..)) in lines.iter().enumerate() {
            let r = w.codex.recipe(l.recipe);
            let ratio = r.inputs.iter().filter(|(g, _)| !imported[g.ix()]).map(|(g, _)| if used[g.ix()] > 1e-9 { made[g.ix()] / used[g.ix()] } else { f32::INFINITY }).fold(f32::INFINITY, f32::min);
            let next = if ratio.is_finite() { (b[k].max(1e-6 * cap[k]) * ratio.sqrt()).min(cap[k]) } else { cap[k] };
            if (next - b[k]).abs() > 1e-4 * cap[k].max(1e-3) { moved = true; }
            b[k] = next;
        }
        if !moved { break; }
    }
    let left: Vec<f32> = (0..n).map(|g| if imported[g] { f32::INFINITY } else { (made[g] - used[g]).max(0.0) }).collect();
    let (mut bound, mut all) = (0.0f32, 0.0f32);
    for (k, (l, h, d)) in lines.iter().enumerate() {
        let r = w.codex.recipe(l.recipe);
        if !r.outputs.first().is_some_and(|(g, _)| food[g.ix()]) { continue; }
        all += b[k];
        if *d < *h && b[k] >= 0.999 * d { bound += b[k]; }
    }
    (left, if all > 0.0 { bound / all } else { 0.0 }, imported)
}

/// The ways of eating known in season `s` that take goods: (practice index, points a session).
fn eating(w: &World, s: usize) -> Vec<(usize, f32)> {
    let sid = w.codex.seasons.get(s).map(|x| x.id);
    w.codex.practices.iter().enumerate().filter(|(_, p)| w.codex.practice_known(p.id) && sustenance(p) > 0.0 && !p.inputs.is_empty() && (p.seasons.is_empty() || sid.is_some_and(|x| p.seasons.contains(&x))) && !matches!(p.venue, Venue::Visit)).map(|(i, p)| (i, sustenance(p))).collect()
}

/// Points eaten from `have` (drawn down), up to `want` points, by the ways of eating in `order`.
fn eat(w: &World, have: &mut [f32], order: &[(usize, f32)], want: f32, by: &mut [f32]) -> f32 {
    let mut got = 0.0;
    for (pi, y) in order {
        if got >= want { break; }
        let p = &w.codex.practices[*pi];
        // (What the traders carry is had only alongside what the town makes: nobody lives on imports alone.)
        if p.inputs.iter().all(|(g, _)| !have[g.ix()].is_finite()) { continue; }
        let mut n = (want - got) / y;
        for (g, q) in &p.inputs { if *q > 0.0 { n = n.min(have[g.ix()] / q); } }
        if n <= 1e-6 { continue; }
        for (g, q) in &p.inputs { if have[g.ix()].is_finite() { have[g.ix()] -= n * q; } }
        got += n * y;
        if let Some((g, _)) = p.inputs.iter().filter(|(g, _)| w.codex.good(*g).class != GoodClass::Service).max_by(|a, b| (a.1 * w.codex.good(a.0).base_price).total_cmp(&(b.1 * w.codex.good(b.0).base_price))) { by[g.ix()] += n * y; }
    }
    got
}

/// Food at full use, season by season, and through the year with and without keeping. `stock`: the land as
/// founded (its deposits spread over two years) rather than what it renews.
fn food_budget(w: &World, food: &[bool], drain: f32, rg: &Regime) -> Food {
    let c = &w.codex;
    let n = c.goods.len();
    let mut out = Food::default();
    // Food, season by season.
    let mut left_by_season = Vec::new();
    let mut by = vec![0.0f32; n];
    for (s, sd) in c.seasons.iter().enumerate() {
        let (left, land_bound, _) = flow(w, s, food, rg);
        let mut order = eating(w, s);
        let price = |pi: usize| c.practices[pi].inputs.iter().map(|(g, q)| q * c.good(*g).base_price.max(1e-3)).sum::<f32>().max(1e-3);
        order.sort_by(|a, b| (b.1 / price(b.0)).total_cmp(&(a.1 / price(a.0))));
        let mut have = left.clone();
        let mut by_s = vec![0.0f32; n];
        let points = eat(w, &mut have, &order, f32::INFINITY, &mut by_s);
        let keeps: f32 = by_s.iter().enumerate().filter(|(g, _)| c.goods[*g].perish < 0.1).map(|(_, x)| x).sum();
        for g in 0..n { by[g] += by_s[g] * sd.days as f32 / DAYS_PER_YEAR as f32; }
        out.seasons.push(SeasonFood { name: sd.name.clone(), days: sd.days, points, keeps, land_bound, stored: 0.0, ..Default::default() });
        left_by_season.push((left, order));
    }
    let mut foods: Vec<(String, f32, f32)> = by.iter().enumerate().filter(|(_, x)| **x > 0.0).map(|(g, x)| (c.goods[g].name.clone(), *x, c.goods[g].perish)).collect();
    foods.sort_by(|a, b| b.1.total_cmp(&a.1));
    foods.truncate(8);
    out.foods = foods;
    let d = drain.max(1e-3);
    out.fed_bare = out.seasons.iter().map(|s| (s.points / d).min(1.0) * s.days as f32).sum::<f32>() / DAYS_PER_YEAR as f32;
    // The ideal store: three years, the third read. What spoils soonest is eaten first.
    let points_per_unit: Vec<f32> = (0..n).map(|g| c.practices.iter().filter(|p| c.practice_known(p.id)).filter_map(|p| p.inputs.iter().find(|(x, _)| x.ix() == g).map(|(_, q)| sustenance(p) / q.max(1e-3))).fold(0.0, f32::max)).collect();
    let mut store = vec![0.0f32; n];
    let (mut fed, mut peak) = (0.0f32, 0.0f32);
    for year in 0..3 {
        for doy in 0..DAYS_PER_YEAR {
            let s = c.season_on(doy).ix().min(left_by_season.len().saturating_sub(1));
            let (left, order) = &left_by_season[s];
            let mut have: Vec<f32> = (0..n).map(|g| if food[g] { store[g] + left[g] } else { left[g] }).collect();
            let soon = |pi: usize| c.practices[pi].inputs.iter().map(|(g, _)| if left[g.ix()].is_finite() { c.goods[g.ix()].perish } else { 0.0 }).fold(0.0f32, f32::max);
            let mut ord = order.clone();
            ord.sort_by(|a, b| soon(b.0).total_cmp(&soon(a.0)));
            let mut sink = vec![0.0f32; n];
            let got = eat(w, &mut have, &ord, d, &mut sink);
            for g in 0..n { store[g] = if food[g] && have[g].is_finite() { have[g].max(0.0) * (1.0 - c.goods[g].perish.clamp(0.0, 1.0)) } else { 0.0 }; }
            if year == 2 {
                fed += (got / d).min(1.0);
                if let Some(x) = out.seasons.get_mut(s) { x.stored += (got / d).min(1.0) / x.days.max(1) as f32; }
                peak = peak.max((0..n).map(|g| store[g] * points_per_unit[g]).sum());
            }
        }
    }
    out.fed_stored = fed / DAYS_PER_YEAR as f32;
    // Keeping at the source: each seasonal crop's making smoothed over the year by its own store, the lines
    // downstream working from it every day.
    let (left, _, _) = flow(w, KEPT, food, rg);
    let mut order = eating(w, KEPT);
    let price = |pi: usize| c.practices[pi].inputs.iter().map(|(g, q)| q * c.good(*g).base_price.max(1e-3)).sum::<f32>().max(1e-3);
    order.sort_by(|a, b| (b.1 / price(b.0)).total_cmp(&(a.1 / price(a.0))));
    let mut have = left.clone();
    let mut sink = vec![0.0f32; n];
    out.kept = eat(w, &mut have, &order, f32::INFINITY, &mut sink);
    for (s, sf) in out.seasons.iter_mut().enumerate() {
        let mut order = eating(w, s);
        order.sort_by(|a, b| (b.1 / price(b.0)).total_cmp(&(a.1 / price(a.0))));
        let mut have = left.clone();
        let mut by = vec![0.0f32; n];
        sf.steady = eat(w, &mut have, &order, f32::INFINITY, &mut by);
        sf.steady_fresh = by.iter().enumerate().filter(|(g, x)| **x > 0.0 && c.goods[*g].perish >= crate::economy::book::FRESH).map(|(g, x)| (c.goods[g].perish.clamp(0.0, 1.0), *x)).collect();
    }
    out.store_peak = peak;
    out
}

/// How much of the food to be had reaches the hungry: a town with as much as it drains still eats under its
/// drain (what is made is not always where the hungry are when they are hungry, nor bought by those short of it),
/// and one with plenty over eats near all of it. eaten = had / (1 + had^EAT_REACH)^(1 / EAT_REACH), in shares of
/// the drain. Measured over calibration runs (seeds 1 and 7 at 600 people, days 8 to 56). Where a town eats
/// well under it, its food is going other ways than the most filling (seed 4 then eats near half its staple
/// grain raw or boiled at home, at a third or less of what its kitchens would make of it).
pub const EAT_REACH: f32 = 5.0;
pub fn eaten_from_had(had: f32) -> f32 { let h = had.max(0.0); h / (1.0 + h.powf(EAT_REACH)).powf(1.0 / EAT_REACH) }

/// See `FedOutlook`. `drain`: points of sustenance the town drains a day.
fn fed_outlook(food: &Food, drain: f32) -> FedOutlook {
    let mut out = FedOutlook::default();
    let d = drain.max(1e-3);
    // Fresh food (perishing a tenth a night or more) is made every day, the custom's days of rest too (its lines
    // work on a rota: `economy::book::fresh_daily`), and is about half eaten the day it is made and half the next
    // morning.
    out.nights_kept = 0.5;
    let (mut pts, mut lost) = (0.0f32, 0.0f32);
    for sf in &food.seasons {
        let l: f32 = sf.steady_fresh.iter().map(|(p, x)| x * (1.0 - (1.0 - p).powf(out.nights_kept))).sum();
        pts += sf.steady_fresh.iter().map(|(_, x)| x).sum::<f32>() * sf.days as f32;
        lost += l * sf.days as f32;
    }
    out.fresh_lost = if pts > 0.0 { lost / pts } else { 0.0 };
    let (mut eaten, mut fed, mut days) = (0.0f32, 0.0f32, 0.0f32);
    for sf in &food.seasons {
        let made = sf.steady / d;
        let loss = (sf.steady_fresh.iter().map(|(p, x)| x * (1.0 - (1.0 - p).powf(out.nights_kept))).sum::<f32>() / d).min(made);
        let e = eaten_from_had(made - loss);
        let f = fed_from_eaten(e);
        out.seasons.push((sf.name.clone(), made, loss, e, f));
        eaten += e * sf.days as f32;
        fed += f * sf.days as f32;
        days += sf.days as f32;
    }
    out.eaten = eaten / days.max(1.0);
    out.fed = fed / days.max(1.0);
    out
}

pub fn reckon(w: &World) -> Budget {
    let c = &w.codex;
    let n = c.goods.len();
    let mut out = Budget::default();
    let day = w.day();
    let present: Vec<&Person> = w.persons.iter().filter(|p| p.present).collect();
    out.people = present.len() as u32;
    let adults: Vec<&&Person> = present.iter().filter(|p| p.age_on(day) >= ADULT_AGE).collect();
    out.adults = adults.len() as u32;
    out.drain = out.people as f32 * c.want_fall[Want::Sustenance as usize];
    let mut food = vec![false; n];
    for p in &c.practices { if sustenance(p) > 0.0 { for (g, _) in &p.inputs { food[g.ix()] = true; } } }
    out.free_eating = c.practices.iter().filter(|p| c.practice_known(p.id) && p.inputs.is_empty()).map(sustenance).fold(0.0, f32::max);


    // Labour.
    let (_, slots) = work_slots(w);
    let work_days = (7 - c.culture.rest_days.iter().filter(|d| **d < 7).count()).max(1) as f32;
    out.day_hours = slots as f32 / SLOTS_PER_HOUR as f32 * work_days / 7.0;
    out.adult_hours = out.adults as f32 * out.day_hours;
    let mut crafts: Vec<Craft> = c.skills.iter().map(|s| Craft { name: s.name.clone(), ..Default::default() }).collect();
    for f in w.firms.iter().filter(|f| f.open) {
        if f.is_agency() {
            let posts = f.staff.len() as f32 + f.wanted.iter().map(|(_, k)| *k as f32).sum::<f32>();
            out.office_hours += posts * out.day_hours;
            continue;
        }
        for l in &f.lines {
            let r = c.recipe(l.recipe);
            let h = l.stations.max(1) as f32 * hours_a_day(&standard_terms(w, r, None));
            out.firm_hours += h;
            if !is_service(w, r) { out.later_stations += l.stations as u32; }
            let (all, _) = batch_hours(r);
            for (s, x) in &r.labour { if let Some(cr) = crafts.get_mut(s.ix()) { cr.demand += h * x / all; } }
        }
    }
    for (i, cr) in crafts.iter_mut().enumerate() {
        let s = SkillId(i as _);
        cr.qualified = adults.iter().filter(|p| s == c.common || p.mastery(s) >= 0.25).count() as u32;
        cr.engaged = adults.iter().filter(|p| p.jobs.iter().any(|e| e.skill == s)).count() as u32;
    }
    for b in &c.buildings { if let Some(cr) = crafts.get_mut(b.builder.ix()) { if cr.demand <= 0.0 { cr.demand = 0.0; } } }
    crafts.retain(|cr| cr.demand > 0.0 || c.buildings.iter().any(|b| b.builder.ix() < c.skills.len() && c.skills[b.builder.ix()].name == cr.name));
    crafts.sort_by(|a, b| b.demand.total_cmp(&a.demand));
    out.crafts = crafts;
    out.engaged = adults.iter().filter(|p| !p.jobs.is_empty()).count() as u32;

    // Food: the founded lines at full use on the land as founded; as far as the qualified can man them; on what
    // the land renews.
    let mut staff = vec![1.0f32; c.skills.len()];
    for cr in &out.crafts { if let Some(i) = c.skills.iter().position(|s| s.name == cr.name) { if i != c.common.ix() && cr.demand > 0.0 { staff[i] = (cr.qualified as f32 * out.day_hours / cr.demand).min(1.0); } } }
    out.founded = food_budget(w, &food, out.drain, &Regime { stock: true, staff: Vec::new() });
    out.staffed = food_budget(w, &food, out.drain, &Regime { stock: true, staff });
    out.sustained = food_budget(w, &food, out.drain, &Regime { stock: false, staff: Vec::new() });
    out.fed = fed_outlook(&out.staffed, out.drain);

    // Coin.
    out.base_wage = c.base_wage;
    out.median_wage = w.stats.median_wage;
    let plan = planner::plan(c);
    out.living = plan.basket.sessions.iter().enumerate().map(|(pi, s)| s * c.practices[pi].inputs.iter().map(|(g, q)| q * c.good(*g).base_price).sum::<f32>()).sum::<f32>()
        + plan.basket.kit.iter().enumerate().map(|(g, k)| k * c.goods[g].base_price / c.goods[g].life_days.max(1.0) / planner::HOUSEHOLD).sum::<f32>();
    let hh: Vec<&Household> = w.households.iter().filter(|h| h.members.iter().any(|m| w.persons[m.ix()].present)).collect();
    out.household = present.len() as f32 / hh.len().max(1) as f32;
    out.earners = out.engaged as f32 / hh.len().max(1) as f32;
    let rents: Vec<f32> = w.units.iter().filter(|u| matches!(u.kind, crate::space::UnitKind::Dwelling)).filter_map(|u| match u.tenure { crate::space::Tenure::Lease { tenant: Owner::Household(_), rent, .. } => Some(rent), _ => None }).collect();
    out.rent = rents.iter().sum::<f32>() / hh.len().max(1) as f32;
    let mut seen = vec![false; c.recipes.len()];
    for f in w.firms.iter().filter(|f| f.open) {
        for l in &f.lines {
            if std::mem::replace(&mut seen[l.recipe.ix()], true) { continue; }
            let r = c.recipe(l.recipe);
            let Some(&(g, q)) = r.outputs.first() else { continue };
            let cost = line_cost(w, r);
            let mean = if r.season.len() == c.seasons.len() && !r.season.is_empty() { r.season.iter().zip(&c.seasons).map(|(m, s)| m * s.days as f32).sum::<f32>() / DAYS_PER_YEAR as f32 } else { 1.0 };
            let worst = if r.season.len() == c.seasons.len() && !r.season.is_empty() { r.season.iter().cloned().fold(f32::INFINITY, f32::min) } else { 1.0 };
            let y = q * c.yield_now(r.id);
            out.prices.push(BreakEven { name: c.good(g).name.clone(), reference: c.good(g).base_price, mean: cost / (y * mean).max(1e-6), worst: cost / (y * worst).max(1e-6) });
        }
    }
    out.prices.sort_by(|a, b| (b.worst / b.reference.max(1e-6)).total_cmp(&(a.worst / a.reference.max(1e-6))));

    // Land.
    let for_sale: Vec<ParcelId> = w.housing.for_sale.iter().copied().filter(|p| w.parcels[p.ix()].building.is_none()).collect();
    out.for_sale = for_sale.len() as u32;
    out.vacant_stations = w.units.iter().filter(|u| matches!(u.kind, crate::space::UnitKind::Station) && matches!(u.tenure, crate::space::Tenure::Vacant)).count() as u32;
    let mut uses: Vec<LandUse> = Vec::new();
    let mut ids: Vec<RecipeId> = Vec::new();
    for f in w.firms.iter().filter(|f| f.open) {
        for l in &f.lines {
            let r = c.recipe(l.recipe);
            if r.site.is_none() { continue; }
            let (h, d) = line_cap(w, l, &Regime::default());
            let k = match ids.iter().position(|x| *x == r.id) { Some(k) => k, None => { ids.push(r.id); uses.push(LandUse { recipe: r.name.clone(), ..Default::default() }); uses.len() - 1 } };
            uses[k].stations += l.stations as u32;
            uses[k].by_hands += h;
            uses[k].by_land += d.min(1e6);
            let pc = &w.parcels[w.buildings[l.site.ix()].parcel.ix()];
            if let (Some((res, _)), Some(dep)) = (r.site, r.site.and_then(|(res, _)| pc.resources.iter().find(|d| d.res == res))) { uses[k].tiles += planner::deposit_tiles(c, res, dep.cap); }
            uses[k].area += pc.rect.area() as f32;
        }
    }
    for (k, rid) in ids.iter().enumerate() {
        let r = c.recipe(*rid);
        let Some(t) = c.buildings.get(r.building.ix()) else { continue };
        let Some((res, _)) = r.site else { continue };
        for p in &for_sale {
            let pc = &w.parcels[p.ix()];
            if pc.rect.w < t.min_size.0 as i32 || pc.rect.h < t.min_size.1 as i32 || pc.deposit(res) <= 0.0 { continue; }
            uses[k].free_parcels += 1;
            uses[k].free_stations += ((t.units_per_10 * pc.rect.area() as f32 / 10.0).round() as u32).max(1);
        }
    }
    out.land = uses;
    out
}

impl std::fmt::Display for Budget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let d = self.drain.max(1e-3);
        writeln!(f, "people {} (adults {}), sustenance drained {:.0} points a day", self.people, self.adults, self.drain)?;
        for (what, food) in [("the land as founded, its deposits spread over two years", &self.founded), ("the land as founded, manned as far as the qualified go", &self.staffed), ("the land on what it renews", &self.sustained)] {
            writeln!(f, "FOOD at full use of the founded lines, {what} (points a day, x the drain):")?;
            for s in &food.seasons {
                writeln!(f, "  {:<12} {:>2} days  {:>8.0}  {:>5.2}x  (of goods that keep {:>5.2}x; food lines bound by land {:>3.0}%)", s.name, s.days, s.points, s.points / d, s.keeps / d, 100.0 * s.land_bound)?;
            }
            let year: f32 = food.seasons.iter().map(|s| s.points * s.days as f32).sum::<f32>() / DAYS_PER_YEAR as f32;
            writeln!(f, "  year mean {:.2}x; fed eating each day's making {:.2}; with ideal keeping {:.2} (store peaks at {:.0} points, {:.1} days)", year / d, food.fed_bare, food.fed_stored, food.store_peak, food.store_peak / d)?;
            writeln!(f, "  every crop kept at the source to yield evenly: {:.0} points a day, {:.2}x", food.kept, food.kept / d)?;
            writeln!(f, "  from: {}", food.foods.iter().map(|(n, x, p)| format!("{n} {:.2}x (perish {:.3})", x / d, p)).collect::<Vec<_>>().join(", "))?;
        }
        if self.free_eating > 0.0 { writeln!(f, "  (a way of eating taking nothing gives {:.1} points)", self.free_eating)?; }
        let o = &self.fed;
        writeln!(f, "FED at 22:00, manned as far as the qualified go, each crop kept at its source and let go evenly, fresh food kept {:.2} nights on the mean day (losing {:.0}% of it): eaten {:.2}x, fed {:.2}", o.nights_kept, 100.0 * o.fresh_lost, o.eaten, o.fed)?;
        for (n, made, lost, e, fd) in &o.seasons { writeln!(f, "  {:<12} made {:.2}x, spoiled {:.2}x, eaten {:.2}x: fed {:.2}", n, made, lost, e, fd)?; }
        writeln!(f, "LABOUR (hours a day): lines at full use {:.0}, offices {:.0}; adults offer {:.0} ({:.1} h each); engaged at founding {}", self.firm_hours, self.office_hours, self.adult_hours, self.day_hours, self.engaged)?;
        writeln!(f, "  idle with every line and office manned through the day: {:.2} of the adults; a later half-day shift at every station making goods would take {} more (or {:.2} of the adults besides a day's work)",
            (1.0 - (self.firm_hours + self.office_hours) / self.adult_hours.max(1e-3)).max(0.0), self.later_stations, self.later_stations as f32 / self.adults.max(1) as f32)?;
        for cr in self.crafts.iter().take(14) {
            writeln!(f, "  {:<16} demand {:>7.0} h = {:>5.1} hands; qualified {:>4}, engaged {:>4}", cr.name, cr.demand, cr.demand / self.day_hours.max(1e-3), cr.qualified, cr.engaged)?;
        }
        let income = self.earners * self.median_wage.max(self.base_wage) * self.day_hours;
        writeln!(f, "COIN: wage {:.2} (median at founding {:.2}); subsistence standard {:.2} a person a day = {:.2} a household of {:.1}; rent {:.2} a household; earners {:.2} a household earn {:.2} a day", self.base_wage, self.median_wage, self.living, self.living * self.household, self.household, self.rent, self.earners, income)?;
        writeln!(f, "  break-even at the reference wage and input prices, x reference (mean day / leanest season), dearest first:")?;
        for p in self.prices.iter().take(10) {
            writeln!(f, "  {:<14} ref {:>6.2}  {:>5.2}x / {:>6.2}x", p.name, p.reference, p.mean / p.reference.max(1e-6), p.worst / p.reference.max(1e-6))?;
        }
        let mut r: Vec<f32> = self.prices.iter().map(|p| p.mean / p.reference.max(1e-6)).collect();
        r.sort_by(|a, b| a.total_cmp(b));
        if !r.is_empty() { writeln!(f, "  median break-even on the mean day {:.2}x reference over {} goods", r[r.len() / 2], r.len())?; }
        writeln!(f, "LAND: {} empty parcels on sale; {} vacant stations", self.for_sale, self.vacant_stations)?;
        for u in &self.land {
            writeln!(f, "  {:<18} stations {:>3} on {:>4.0} tiles holding it of {:>4.0}: batches a day by hands {:>7.1}, by land {:>7.1}; free parcels {:>3} holding {:>4} stations", u.recipe, u.stations, u.tiles, u.area, u.by_hands, u.by_land, u.free_parcels, u.free_stations)?;
        }
        Ok(())
    }
}

/// Whether a founded town can work at all, as four checks with their numbers (the reference town's record, `run
/// budget --town reference`): food on what the land renews, less what spoils, against the drain (at least 1.3);
/// every good some recipe, practice or building of the founding needs made in town from its own land all the way
/// down (and that land on the map); every craft the founded lines ask for held by enough adults; and the
/// buildings' daily upkeep within the builders' hours.
/// What a batch of a recipe costs at base prices and the base wage: its hours and its share of the overhead, its
/// inputs, its tools' wear.
fn line_cost(w: &World, r: &crate::codex::Recipe) -> f32 {
    let c = &w.codex;
    let (all, _) = batch_hours(r);
    r.inputs.iter().map(|(x, q)| q * c.thrift(r.id, *x) * c.good(*x).base_price).sum::<f32>()
        + r.tools.iter().map(|(x, q)| q * (all / 8.0) / c.good(*x).life_days.max(1.0) * c.good(*x).base_price).sum::<f32>()
        + (all + planner::overhead_per_batch(r)) * c.base_wage
}

pub fn viability(w: &World, b: &Budget) -> Vec<(String, bool)> {
    let c = &w.codex;
    let mut out = Vec::new();
    let made = b.sustained.seasons.iter().map(|s| s.steady * s.days as f32).sum::<f32>() / b.sustained.seasons.iter().map(|s| s.days as f32).sum::<f32>().max(1.0);
    let lost: f32 = b.fed.seasons.iter().map(|s| s.2).sum::<f32>() / b.fed.seasons.len().max(1) as f32;
    let food = made / b.drain.max(1e-3) - lost;
    out.push((format!("food on what the land renews, less spoilage: {food:.2}x the drain (at least 1.30)"), food >= 1.3));
    // Made locally: a recipe known at the founding whose inputs are, on land some parcel holds.
    let mut local = vec![false; c.goods.len()];
    for _ in 0..c.goods.len() {
        for r in c.recipes.iter().filter(|r| c.recipe_known(r.id)) {
            let land = r.site.is_none_or(|(res, _)| w.parcels.iter().any(|p| p.deposit(res) > 0.0));
            if land && r.inputs.iter().all(|(g, _)| local[g.ix()]) { for (g, _) in &r.outputs { local[g.ix()] = true; } }
        }
    }
    let mut needed: Vec<GoodId> = Vec::new();
    for r in c.recipes.iter().filter(|r| c.recipe_known(r.id)) { needed.extend(r.inputs.iter().chain(&r.tools).map(|x| x.0)); }
    for p in c.practices.iter().filter(|p| c.practice_known(p.id)) { needed.extend(p.inputs.iter().map(|x| x.0).chain(p.kit.iter().copied())); }
    for t in c.buildings.iter().filter(|t| c.building_known(t.id)) { needed.extend(t.materials.iter().map(|x| x.0)); }
    needed.sort();
    needed.dedup();
    let missing: Vec<String> = needed.iter().filter(|g| !local[g.ix()]).map(|g| c.good(*g).name.clone()).collect();
    out.push((format!("goods needed: {}, of them not made in town from its own land: {missing:?}", needed.len()), missing.is_empty()));
    // In use: what the standing buildings and the premises of the founded lines are built of, and what those lines
    // and the known practices take. Each must have a maker founded in town with hands, or traders who bring it.
    let mut used: Vec<GoodId> = Vec::new();
    for x in w.buildings.iter().filter(|x| x.standing) { used.extend(c.building(x.kind).materials.iter().map(|m| m.0)); }
    let lines: Vec<RecipeId> = w.firms.iter().filter(|f| f.open && !f.staff.is_empty()).flat_map(|f| f.lines.iter().map(|l| l.recipe)).collect();
    for r in lines.iter().map(|r| c.recipe(*r)) { used.extend(r.inputs.iter().chain(&r.tools).map(|x| x.0).chain(c.building(r.building).materials.iter().map(|m| m.0))); }
    for p in c.practices.iter().filter(|p| c.practice_known(p.id)) { used.extend(p.inputs.iter().map(|x| x.0).chain(p.kit.iter().copied())); }
    used.sort();
    used.dedup();
    let carried = |g: GoodId| c.outside.every_days > 0 && c.outside.capacity > 0.0 && c.good(g).tradeable && c.good(g).outside_price > 0.0;
    let made = |g: GoodId| lines.iter().any(|r| c.recipe(*r).outputs.iter().any(|o| o.0 == g));
    let unsupplied: Vec<String> = used.iter().filter(|g| !made(**g) && !carried(**g)).map(|g| c.good(*g).name.clone()).collect();
    out.push((format!("goods in use: {}, of them with no maker founded in town and no traders bringing them: {unsupplied:?}", used.len()), unsupplied.is_empty()));
    // And each such maker's line pays its way at base prices: wages (overhead too), inputs and tools' wear.
    let mut losing: Vec<String> = Vec::new();
    for r in lines.iter().map(|r| c.recipe(*r)).filter(|r| r.outputs.first().is_some_and(|o| used.contains(&o.0))) {
        let (cost, worth) = (line_cost(w, r), (0..r.outputs.len()).map(|i| planner::mean_output(c, r, i) * c.good(r.outputs[i].0).base_price).sum::<f32>());
        let name = format!("{} {worth:.2}/{cost:.2}", r.name);
        if worth < 0.98 * cost && !losing.contains(&name) { losing.push(name); }
    }
    out.push((format!("makers of goods in use whose batch at base prices is worth less than it costs (worth/cost): {losing:?}"), losing.is_empty()));
    let short: Vec<String> = b.crafts.iter().filter(|k| (k.qualified as f32) < k.demand / b.day_hours.max(1e-3)).map(|k| format!("{} {:.0}/{}", k.name, k.demand / b.day_hours.max(1e-3), k.qualified)).collect();
    out.push((format!("crafts asked for by the founded lines, held by fewer adults than the hands they need: {short:?}"), short.is_empty()));
    let upkeep: f32 = w.buildings.iter().filter(|x| x.standing).map(|x| crate::housing::upkeep_cost(w, x.id).hours).sum();
    let builders: Vec<SkillId> = c.buildings.iter().map(|t| t.builder).collect();
    let hands = w.persons.iter().filter(|p| p.present && w.is_adult(p.id) && builders.iter().any(|s| w.skill_of(p.id, *s) >= 0.25)).count() as f32;
    let hours = hands * b.day_hours * (7 - c.culture.rest_days.len()) as f32 / 7.0;
    out.push((format!("upkeep {upkeep:.0} builder-hours a day against {hours:.0} the {hands:.0} builders offer ({:.0}%, at most 80)", 100.0 * upkeep / hours.max(1e-3)), upkeep <= 0.8 * hours));
    out
}
