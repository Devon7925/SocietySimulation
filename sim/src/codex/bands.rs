//! A codex as bands of foragers find it: what the land gives to hands alone is known, and everything else lies ahead
//! on a path of discovery.
//!
//! Known at the founding (the foragers' ways):
//!  * **gathering**: every way of winning a raw good from the land (a recipe on a resource, with no inputs), on its
//!    own seasons, drawing on ground that comes back or does not (`ResourceDef::renewal`). Tools help where there are
//!    any, but hands alone will do, more slowly (`economy::produce::home_rate`): the tools themselves may lie ahead;
//!  * **handwork**: ways of making something from what is gathered (one step from the land), tools or none, and the
//!    ways of keeping food made so (drying, smoking: a step whose food keeps better than what went into it);
//!  * **living**: the practices whose goods and kit are all of these, done at home, out of doors or anywhere (never at
//!    premises someone keeps);
//!  * **shelter**: the poorest dwelling whose stuff is all gathered or handmade - and, where the world has none, a
//!    shelter of the commonest gathered stuff, raised by hand.
//!
//! Everything else is put behind the world's techs: a tech that granted anything beyond these is unknown at the
//! founding, and what was known with no tech at all is put behind new techs, one for each step further from the land
//! its goods lie (each needing the one before), so that the path leads on from the foragers' ways to the rest. The
//! capabilities and the multipliers on yields and inputs are reckoned again from the techs still known.
use super::*;

/// What a day of an adult forager's food comes to, in kilocalories: about 2,250 (energy expenditure of Hadza adults
/// 1,900-2,600 by doubly labelled water, Pontzer et al. 2012; the 2,000-2,500 Kelly 2013, ch. 4, takes for
/// foragers' needs).
pub const KCAL_A_DAY: f32 = 2250.0;

/// Kinds of wild food, as the foraging record sorts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forage { Root, Seed, Fruit, Sap, Fungus, Game, Fish }

/// What foragers win of each kind of wild food, in kilocalories an hour of the work of getting it to where it can be
/// eaten. Plant foods: middling values of the post-encounter return rates compiled by Kelly (2013, The Lifeways of
/// Hunter-Gatherers, 2nd ed., table 3-3; from Simms 1987, O'Connell & Hawkes 1981, Hawkes, Hill & O'Connell 1982,
/// Hurtado & Hill 1990 and others): roots and tubers 1,000-6,000 (1,500 taken), seeds and grains 100-1,700 (600),
/// fruits and nuts 600-4,700 (1,500), honey and sap 1,000-3,300 (2,000); fungi, for which the compilations give
/// nothing, as greens, a few hundred (500). Game, whose post-encounter rates (often over 10,000) say little of what
/// hunting yields over the hours it takes: the long-run mean of Ache hunting with search included, about 830 (Hill,
/// Hawkes, Hurtado & Kaplan 1987; Ache men's foraging of all kinds about 1,340). Fish: hook-and-line and reef
/// foraging run from several hundred to a few thousand an hour (Meriam shellfishing about 1,500, Bird & Bliege Bird;
/// Ache fishing over 2,000 where they fish at all, Hawkes, Hill & O'Connell 1982): 1,000 taken.
pub fn forage_kcal_an_hour(k: Forage) -> f32 {
    match k {
        Forage::Root => 1500.0, Forage::Seed => 600.0, Forage::Fruit => 1500.0, Forage::Sap => 2000.0, Forage::Fungus => 500.0,
        Forage::Game => 830.0, Forage::Fish => 1000.0,
    }
}

/// Hours a day a forager works at getting food, on average over the year: "a few". Kelly (2013, table 1-1)
/// compiles foraging time across living foragers at roughly two to six hours a day; Hadza women forage about four
/// hours a day (Marlowe 2010), !Kung adults about two and a half on the days averaged over the week (Lee 1979).
pub const FORAGING_HOURS: f32 = 4.0;
/// The share of a band who do that work: among the Dobe !Kung about 65 per cent of the people (the adults short of
/// old age) fed the rest (Lee 1968, "What hunters do for a living"; Lee 1979).
pub const WORKING_SHARE: f32 = 0.65;

/// Set how long winning each wild food takes from what foragers are found to win (`forage_kcal_an_hour`, by `kind`
/// of what is gathered): a unit's food is what the best known way of eating it (as gathered, or after the one step
/// of handwork it needs to be eaten at all, such as cutting up a kill) yields of a day's need (`KCAL_A_DAY`); the
/// work - the gathering, and that step - is scaled so that at a household's pace (`economy::produce::HOME_PACE`),
/// with the tools the foragers can make, it wins that many kilocalories an hour on average over the days it is
/// gathered on, the days weighed by how much the land gives on them (returns are measured where and when people
/// forage, which is when a food is in season: an in-season average, not the best day's). Nothing else changes.
pub fn forage_rates(c: &mut Codex, kind: impl Fn(GoodId) -> Option<Forage>) {
    let kcal_a_point = KCAL_A_DAY / c.want_fall[Want::Sustenance as usize].max(1e-3);
    let days = year_mults(c);
    let mut scaled = vec![false; c.recipes.len()];
    for r in 0..c.recipes.len() {
        let rec = &c.recipes[r];
        if rec.site.is_none() || !rec.inputs.is_empty() || !c.recipe_known(rec.id) { continue; }
        let Some(&(g, _)) = rec.outputs.first() else { continue };
        let Some(k) = kind(g) else { continue };
        // The way the food is eaten with the least handwork, the best of those.
        let ws: Vec<Way> = ways(c).into_iter().filter(|w| w.gather.ix() == r).collect();
        let fewest = ws.iter().map(|w| w.steps.len()).min();
        let Some(way) = ws.into_iter().filter(|w| Some(w.steps.len()) == fewest).max_by(|a, b| a.in_season(&days[r]).total_cmp(&b.in_season(&days[r]))) else { continue };
        let target = forage_kcal_an_hour(k) / kcal_a_point;
        let step = way.steps.first().copied().filter(|s| !scaled[s.ix()]);
        // Points an hour, in season, with the work scaled by f (the gathering, and the step if it is this way's own).
        let at = |f: f32| { let mut w = way.clone(); w.a *= f; if step.is_some() { w.b *= f; } w.in_season(&days[r]) };
        let (mut lo, mut hi) = (1e-3f32.ln(), 1e3f32.ln());
        if !(at(lo.exp()) > target && at(hi.exp()) < target) { continue; }
        for _ in 0..40 { let mid = 0.5 * (lo + hi); if at(mid.exp()) > target { lo = mid; } else { hi = mid; } }
        let f = (0.5 * (lo + hi)).exp();
        for (_, q) in c.recipes[r].labour.iter_mut() { *q *= f; }
        if let Some(s) = step { for (_, q) in c.recipes[s.ix()].labour.iter_mut() { *q *= f; } scaled[s.ix()] = true; }
        scaled[r] = true;
    }
}

/// Starch digested in the small intestine from a starchy root eaten raw and eaten cooked. Freshly cooked potato:
/// all but about 3% (Englyst & Cummings 1987, Am J Clin Nutr 45:423, ileostomy subjects). Raw potato: its granules
/// resist digestion (resistant starch of type 2), about half its starch measured so in potato varieties (Englyst,
/// Kingman & Cummings 1992 classify raw potato and banana starch as resistant; varietal RS2 near 50%).
const ROOT_STARCH_RAW: f32 = 0.50;
const ROOT_STARCH_COOKED: f32 = 0.97;

/// What cooking adds to the food a unit of a kind of wild food gives, as a multiple of what it gives raw: starchy
/// roots by the starch digested cooked against raw; seeds and grains not at all (their starch granules, of the A
/// type, are digested raw too, if slowly: Englyst et al. 1992); fruit, sap and fungi not at all (nothing measured
/// says cooking gives more of them).
pub fn cooking_gain(k: Forage) -> f32 {
    match k { Forage::Root => ROOT_STARCH_COOKED / ROOT_STARCH_RAW, _ => 1.0 }
}

/// Make the food the foragers know add up (call before `forage_rates`, which reads it). What a unit of a good gives
/// eaten raw is what it gives cooked (its best known way of eating with fire or a pot) over what cooking adds
/// (`cooking_gain`, by `kind`); and what a unit of anything the foragers make from food gives is the food that
/// went into it, shared over what came out (keeping and preparing change how long food keeps and how it is eaten,
/// not how much food it is). Each known way of eating what was made takes as much of it as holds its meal.
pub fn digest(c: &mut Codex, kind: impl Fn(GoodId) -> Option<Forage>) {
    let n = c.goods.len();
    let sust = |p: &Practice| p.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum::<f32>();
    let known: Vec<PracticeId> = c.practices.iter().filter(|p| c.practice_known(p.id) && sust(p) > 0.0 && !p.inputs.is_empty()).map(|p| p.id).collect();
    let raw = |p: &Practice| p.inputs.len() == 1 && p.kit.is_empty();
    // Raw against cooked, good by good.
    for g in 0..n {
        let Some(k) = kind(GoodId(g as u16)) else { continue };
        let of_g: Vec<PracticeId> = known.iter().copied().filter(|x| c.practice(*x).inputs[0].0.ix() == g).collect();
        let cooked = of_g.iter().map(|x| c.practice(*x)).filter(|p| !raw(p)).map(|p| sust(p) / p.inputs[0].1.max(1e-6)).fold(0.0f32, f32::max);
        if cooked <= 0.0 { continue; }
        let raws: Vec<PracticeId> = of_g.iter().copied().filter(|x| raw(c.practice(*x))).collect();
        for x in &raws {
            let p = &mut c.practices[x.ix()];
            let q = p.inputs[0].1;
            for y in p.yields.iter_mut().filter(|(k, _)| *k == Want::Sustenance) { y.1 = cooked / cooking_gain(k) * q; }
        }
    }
    // The food in a unit of each good: its best way of eating, and for what is made, what went into it.
    let best = |c: &Codex, g: usize| known.iter().map(|x| c.practice(*x)).filter(|p| p.inputs[0].0.ix() == g).map(|p| sust(p) / p.inputs[0].1.max(1e-6)).fold(0.0f32, f32::max);
    let mut food: Vec<f32> = (0..n).map(|g| best(c, g)).collect();
    let made: Vec<usize> = c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.site.is_none() && !r.inputs.is_empty()).map(|r| r.id.ix()).collect();
    let mut set = vec![false; n];
    for _ in 0..n.max(1) {
        let mut changed = false;
        for &ri in &made {
            let r = &c.recipes[ri];
            let into: f32 = r.inputs.iter().map(|(g, q)| q * c.thrift(r.id, *g) * food[g.ix()]).sum();
            if into <= 0.0 { continue; }
            // Shared over the outputs that are food (eaten, or made into what is).
            let outs: Vec<(GoodId, f32)> = r.outputs.iter().copied().filter(|(o, _)| food[o.ix()] > 0.0 || set[o.ix()]).collect();
            let units: f32 = outs.iter().map(|(_, q)| q * c.yield_now(r.id)).sum();
            if units <= 0.0 { continue; }
            let e = into / units;
            for (o, _) in outs { if !set[o.ix()] || (food[o.ix()] - e).abs() > 1e-6 * e { changed |= (food[o.ix()] - e).abs() > 1e-6 * e; food[o.ix()] = e; set[o.ix()] = true; } }
        }
        if !changed { break; }
    }
    // A way of eating what was made stays the meal it is (its food, its time); it takes as much of what was made as
    // holds that food.
    for x in &known {
        let p = &mut c.practices[x.ix()];
        let g = p.inputs[0].0;
        if !set[g.ix()] || food[g.ix()] <= 0.0 { continue; }
        let s: f32 = p.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum();
        p.inputs[0].1 = s / food[g.ix()];
    }
}

/// Each recipe's multiplier on its yield for each day of the year (its season's; 1 where it knows no seasons).
pub fn year_mults(c: &Codex) -> Vec<Vec<f32>> {
    c.recipes.iter().map(|r| (0..crate::types::DAYS_PER_YEAR).map(|d| if r.season.len() == c.seasons.len() && !r.season.is_empty() { r.season[c.season_on(d).ix()].max(0.0) } else { 1.0 }).collect()).collect()
}

/// A way from the land to a meal that the foragers know: a gathering, the steps of handwork after it (none, one, or
/// a step and then a way of keeping what it made), and the best known way of eating what comes of them.
#[derive(Clone, Debug)]
pub struct Way {
    pub gather: RecipeId,
    pub steps: Vec<RecipeId>,
    /// What is eaten, and the points of sustenance a unit of it comes to.
    pub eaten: GoodId,
    pub points: f32,
    /// The practice it is eaten by.
    pub practice: PracticeId,
    /// Units eaten for each unit gathered (the steps' yields on their inputs; 1 with no step).
    pub per: f32,
    /// Hours of gathering a unit gathered takes at a multiplier of one, and hours of handwork for a unit gathered,
    /// both at a household's pace with the tools the foragers can make (bare hands where they cannot make them).
    pub a: f32,
    pub b: f32,
    /// The handwork hours for a unit gathered, step by step (summing to `b`).
    pub bs: Vec<f32>,
    /// Share a day of the stock lost as it is kept, in the best-keeping of its forms.
    pub perish: f32,
    /// Ground drawn for a unit gathered at a multiplier of one, and the holding it is drawn from.
    pub draw: f32,
    pub res: ResourceId,
}

impl Way {
    /// Points of sustenance an hour of the work wins on a day the land gives `m` times its mean.
    pub fn rate(&self, m: f32) -> f32 { if m <= 0.0 { 0.0 } else { self.points * self.per / (self.a / m + self.b).max(1e-9) } }
    /// Its rate on the days it is worked, weighed by what the land gives on them.
    pub fn in_season(&self, mults: &[f32]) -> f32 {
        let w: f32 = mults.iter().sum();
        if w <= 0.0 { 0.0 } else { mults.iter().map(|m| m * self.rate(*m)).sum::<f32>() / w }
    }
    /// The tools and kit it takes: the gathering's and the steps' tools, and the eating's kit.
    pub fn means(&self, c: &Codex) -> Vec<(GoodId, f32)> {
        let mut v: Vec<(GoodId, f32)> = c.recipe(self.gather).tools.clone();
        for s in &self.steps { v.extend(c.recipe(*s).tools.iter().copied()); }
        v.extend(c.practice(self.practice).kit.iter().map(|g| (*g, 1.0)));
        v
    }
}

/// The ways from the land to a meal the foragers know (see `Way`).
pub fn ways(c: &Codex) -> Vec<Way> {
    use crate::economy::produce::{HOME_BARE, HOME_PACE};
    let made: Vec<bool> = (0..c.goods.len()).map(|g| c.recipes.iter().any(|r| c.recipe_known(r.id) && r.outputs.iter().any(|(o, _)| o.ix() == g))).collect();
    // A household's pace on a recipe: with tools where the foragers can make them all, at bare hands' otherwise.
    let pace = |r: &Recipe| HOME_PACE * if r.tools.iter().all(|(t, _)| made[t.ix()]) { 1.0 } else { HOME_BARE };
    let hours = |r: &Recipe| r.labour.iter().map(|(_, q)| *q).sum::<f32>();
    // The best known way of eating each good.
    let mut eat: Vec<Option<(f32, PracticeId)>> = vec![None; c.goods.len()];
    for p in c.practices.iter().filter(|p| c.practice_known(p.id) && p.kit.iter().all(|g| made[g.ix()])) {
        let y: f32 = p.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum();
        let Some(&(g, q)) = p.inputs.first() else { continue };
        if y > 0.0 && p.inputs.iter().skip(1).all(|(x, _)| made[x.ix()]) && eat[g.ix()].is_none_or(|e| y / q.max(1e-3) > e.0) { eat[g.ix()] = Some((y / q.max(1e-3), p.id)); }
    }
    // Handwork on a good: (recipe, what it makes, units made for each unit put in, hours for each unit put in).
    let steps_on = |g: GoodId| -> Vec<(RecipeId, GoodId, f32, f32)> {
        c.recipes.iter().filter(|s| c.recipe_known(s.id) && s.site.is_none() && s.inputs.first().is_some_and(|(x, _)| *x == g) && s.inputs.iter().skip(1).all(|(x, _)| made[x.ix()]))
            .filter_map(|s| { let q = s.inputs[0].1 * c.thrift(s.id, g); let &(o, m) = s.outputs.first()?; (q > 0.0).then(|| (s.id, o, m * c.yield_now(s.id) / q, hours(s) / (pace(s) * q))) }).collect()
    };
    let mut out = Vec::new();
    for r in c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.inputs.is_empty()) {
        let (Some((res, per_batch)), Some(&(g, n))) = (r.site, r.outputs.first()) else { continue };
        let n = n * c.yield_now(r.id);
        if n <= 0.0 { continue; }
        let base = Way { gather: r.id, steps: Vec::new(), eaten: g, points: 0.0, practice: PracticeId(0), per: 1.0, a: hours(r) / (pace(r) * n), b: 0.0, bs: Vec::new(), perish: c.good(g).perish, draw: per_batch / n, res };
        let mut chains = vec![base];
        // A step of handwork, and then a way of keeping what it made (a step whose output keeps better).
        for depth in 0..2 {
            let mut more = Vec::new();
            for w in chains.iter().filter(|w| w.steps.len() == depth) {
                for (s, o, per, h) in steps_on(w.eaten) {
                    if w.steps.contains(&s) || (depth == 1 && c.good(o).perish >= c.good(w.eaten).perish) { continue; }
                    let mut x = w.clone();
                    x.steps.push(s);
                    x.b += h * w.per;
                    x.bs.push(h * w.per);
                    x.per *= per;
                    x.eaten = o;
                    x.perish = x.perish.min(c.good(o).perish);
                    more.push(x);
                }
            }
            chains.extend(more);
        }
        for mut w in chains {
            if let Some((pts, pr)) = eat[w.eaten.ix()] { w.points = pts; w.practice = pr; out.push(w); }
        }
    }
    out
}

/// A band's seasonal round, for a head of it: what it gathers and puts by through the year to eat its need every
/// day, working at most `hours` a head a day.
#[derive(Clone, Debug, Default)]
pub struct Round {
    /// Whether the need is met every day of the year, year after year.
    pub fed: bool,
    /// Points of sustenance held in store entering each day of the year, and the way it was put by (the way last
    /// used to store).
    pub store: Vec<f32>,
    pub kept: Vec<Option<usize>>,
    /// Hours worked each day of the year.
    pub worked: Vec<f32>,
    /// Ground drawn from each holding each day of the year.
    pub draws: Vec<Vec<f32>>,
    /// Hours a year worked by each way.
    pub hours: Vec<f32>,
    /// Days from each day of the year to the next on which the day's hours cannot win the day's need.
    pub ahead: Vec<f32>,
}

impl Round {
    /// Whether the round uses a way.
    pub fn uses(&self, way: usize) -> bool { self.hours.get(way).is_some_and(|h| *h > 0.0) }
    /// Hours a year worked at each craft (skill), by the ways' labour: a way's hours shared between its gathering
    /// and its steps as their hours for a unit gathered are on a day of the mean, and within each by its labour.
    pub fn crafts(&self, c: &Codex, ways: &[Way]) -> Vec<(SkillId, f32)> {
        let mut out: Vec<(SkillId, f32)> = Vec::new();
        let mut add = |r: &Recipe, h: f32| {
            let all: f32 = r.labour.iter().map(|(_, q)| *q).sum::<f32>().max(1e-9);
            for (s, q) in &r.labour { match out.iter_mut().find(|x| x.0 == *s) { Some(x) => x.1 += h * q / all, None => out.push((*s, h * q / all)) } }
        };
        for (i, w) in ways.iter().enumerate() {
            let h = self.hours.get(i).copied().unwrap_or(0.0);
            if h <= 0.0 { continue; }
            let whole = (w.a + w.b).max(1e-9);
            add(c.recipe(w.gather), h * w.a / whole);
            for (s, b) in w.steps.iter().zip(&w.bs) { add(c.recipe(*s), h * b / whole); }
        }
        out
    }
}

/// The round (see `Round`) of a head of a band whose need is `need` points of sustenance a day and who can work
/// `hours` a day, on the foragers' `ways`: each day it eats what the best way of that day wins, working as long as
/// that takes; on days when its hours cannot win the day's need, it draws the shortfall from store; on days with
/// hours to spare it puts by, by the way that wins most of what will still be there when the next short day comes,
/// as much as the short days ahead will need and no more (the least store that carries it through, reckoned back
/// from them). Liebig's law of the minimum as foragers live it: the year is fed only if its leanest stretch is.
pub fn round(c: &Codex, ways: &[Way], need: f32, hours: f32) -> Round { round_with(c, ways, need, hours, &year_mults(c)) }

/// `round`, on what each recipe is believed to yield on each day of the year (`mults`, by recipe, as `year_mults`).
pub fn round_with(c: &Codex, ways: &[Way], need: f32, hours: f32, mults: &[Vec<f32>]) -> Round {
    const N: usize = crate::types::DAYS_PER_YEAR as usize;
    let m = |w: &Way, d: usize| mults.get(w.gather.ix()).and_then(|x| x.get(d)).copied().unwrap_or(1.0);
    let mut out = Round { store: vec![0.0; N], kept: vec![None; N], worked: vec![0.0; N], draws: vec![vec![0.0; c.resources.len()]; N], hours: vec![0.0; ways.len()], ahead: vec![N as f32; N], fed: false };
    if ways.is_empty() || need <= 0.0 { out.fed = need <= 0.0; return out; }
    // The best way of each day, and what the day's hours win by it against the need.
    let best: Vec<usize> = (0..N).map(|d| (0..ways.len()).max_by(|a, b| ways[*a].rate(m(&ways[*a], d)).total_cmp(&ways[*b].rate(m(&ways[*b], d)))).unwrap_or(0)).collect();
    let fresh: Vec<f32> = (0..N).map(|d| ways[best[d]].rate(m(&ways[best[d]], d))).collect();
    let short: Vec<f32> = (0..N).map(|d| (need - hours * fresh[d]).max(0.0)).collect();
    let spare: Vec<f32> = (0..N).map(|d| if fresh[d] > 0.0 { (hours - need / fresh[d]).max(0.0) } else { 0.0 }).collect();
    // Days from each day to the next short one.
    let mut ahead = vec![N as f32; N];
    for _ in 0..2 { for d in (0..N).rev() { let next = (d + 1) % N; ahead[d] = if short[next] > 0.0 { 1.0 } else { (ahead[next] + 1.0).min(N as f32) }; } }
    // The way to put by with on each day with hours to spare, and the way the store is in on each day.
    let keep: Vec<usize> = (0..N).map(|d| (0..ways.len()).max_by(|a, b| {
        let v = |i: usize| ways[i].rate(m(&ways[i], d)) * (1.0 - ways[i].perish).max(0.0).powf(ahead[d]);
        v(*a).total_cmp(&v(*b))
    }).unwrap_or(0)).collect();
    out.ahead = ahead.clone();
    let mut held = vec![keep[0]; N];
    for _ in 0..2 { for d in 0..N { held[d] = if spare[d] > 0.0 { keep[d] } else { held[(d + N - 1) % N] }; } }
    let cap: Vec<f32> = (0..N).map(|d| spare[d] * ways[keep[d]].rate(m(&ways[keep[d]], d))).collect();
    // The least store entering each day that carries the band through, reckoned back round the year until it settles.
    let mut need_in = vec![0.0f32; N + 1];
    let mut settled = false;
    for _ in 0..8 {
        let before = need_in[0];
        for d in (0..N).rev() {
            let next = if d + 1 == N { need_in[0] } else { need_in[d + 1] };
            let keep_frac = (1.0 - ways[held[d]].perish).max(1e-3);
            need_in[d] = (next / keep_frac + short[d] - cap[d]).max(0.0);
        }
        if (need_in[0] - before).abs() <= 1e-3 * need { settled = true; break; }
    }
    out.fed = settled;
    // Where no store carries the band through on these hours, the most its spare hours can put by is the best it can
    // do: everything they win beyond the day's need goes by, kept as it keeps, drawn on the short days (twice round
    // the year, to come to the year's own cycle from an empty larder).
    if !settled {
        let mut s = 0.0f32;
        for _ in 0..2 {
            for d in 0..N {
                need_in[d] = s;
                let keep_frac = (1.0 - ways[held[d]].perish).max(1e-3);
                s = (s + cap[d] - short[d]).max(0.0) * keep_frac;
            }
        }
        need_in[N] = need_in[0];
    }
    // The round itself, from the settled store: putting by only what the days ahead need.
    let mut store = need_in[0];
    for d in 0..N {
        out.store[d] = store;
        out.kept[d] = (store > 0.0).then_some(held[d]);
        let w = &ways[best[d]];
        let fresh_h = if short[d] > 0.0 { hours } else { need / fresh[d].max(1e-9) };
        let next = if d + 1 == N { need_in[0] } else { need_in[d + 1] };
        let keep_frac = (1.0 - ways[held[d]].perish).max(1e-3);
        let put = if spare[d] > 0.0 { (next / keep_frac - store).clamp(0.0, cap[d]) } else { 0.0 };
        let k = &ways[keep[d]];
        let put_h = if put > 0.0 { put / k.rate(m(k, d)).max(1e-9) } else { 0.0 };
        out.worked[d] = fresh_h + put_h;
        let mw = m(w, d).max(1e-6);
        if fresh_h > 0.0 { out.draws[d][w.res.ix()] += fresh_h * w.rate(mw) / (w.points * w.per) * w.draw / mw; out.hours[best[d]] += fresh_h; }
        if put > 0.0 { let mk = m(k, d).max(1e-6); out.draws[d][k.res.ix()] += put / (k.points * k.per) * k.draw / mk; out.hours[keep[d]] += put_h; }
        store = ((store + put - short[d]).max(0.0)) * keep_frac;
    }
    out
}

/// The fewest hours a day a head of a band must work, on the foragers' ways, to eat its need every day of the year.
pub fn least_hours(c: &Codex) -> f32 {
    let ws = ways(c);
    let need = c.want_fall[Want::Sustenance as usize];
    let (mut lo, mut hi) = (0.0f32, 24.0f32);
    if !round(c, &ws, need, hi).fed { return f32::INFINITY; }
    for _ in 0..24 { let mid = 0.5 * (lo + hi); if round(c, &ws, need, mid).fed { hi = mid; } else { lo = mid; } }
    hi
}

/// The hours a head of a band works on the foragers' ways: a forager's ordinary hours over the band
/// (`FORAGING_HOURS` times `WORKING_SHARE`), or the fewest that feed it through the year where its land takes more.
pub fn band_hours(c: &Codex) -> f32 {
    let ordinary = FORAGING_HOURS * WORKING_SHARE;
    let least = least_hours(c);
    if least.is_finite() { ordinary.max(least) } else { ordinary }
}

/// Whether the foragers' ways feed a band through every stretch of the year within ordinary hours: the fewest hours
/// a head must work (`least_hours`), over the share of the band who work, within `FORAGING_HOURS`.
pub fn bands_fed(c: &Codex) -> bool { least_hours(c) / WORKING_SHARE <= FORAGING_HOURS }

/// What the bands know: which goods, recipes, practices and building types are theirs at the founding.
pub struct Foraging {
    pub goods: Vec<bool>,
    pub recipes: Vec<bool>,
    pub practices: Vec<bool>,
    pub buildings: Vec<bool>,
    pub shelter: Option<BuildingTypeId>,
}

/// The foragers' ways in this codex (as it stands, before anything is put behind a tech).
pub fn foraging(c: &Codex) -> Foraging {
    let ng = c.goods.len();
    let mut goods = vec![false; ng];
    let mut recipes = vec![false; c.recipes.len()];
    let known = |r: &Recipe| c.has(r.tech);
    for r in &c.recipes {
        if known(r) && r.site.is_some() && r.inputs.is_empty() {
            recipes[r.id.ix()] = true;
            for (g, _) in &r.outputs { goods[g.ix()] = true; }
        }
    }
    // One step on, by hand.
    let gathered = goods.clone();
    for r in &c.recipes {
        if recipes[r.id.ix()] || !known(r) || r.site.is_some() { continue; }
        let made = r.outputs.first().is_some_and(|(g, _)| c.good(*g).class != GoodClass::Service);
        if made && !r.inputs.is_empty() && r.inputs.iter().all(|(g, _)| gathered[g.ix()]) {
            recipes[r.id.ix()] = true;
            for (g, _) in &r.outputs { goods[g.ix()] = true; }
        }
    }
    // And the ways of keeping food: drying or smoking what they gather or cut, so that it lasts (Testart 1982).
    let eaten = |g: GoodId| c.practices.iter().any(|p| p.inputs.first().is_some_and(|(x, _)| *x == g) && p.yields.iter().any(|(w, y)| *w == Want::Sustenance && *y > 0.0));
    let handy = goods.clone();
    for r in &c.recipes {
        if recipes[r.id.ix()] || !known(r) || r.site.is_some() || r.inputs.is_empty() { continue; }
        let Some(&(o, _)) = r.outputs.first() else { continue };
        let keeps = c.good(o).perish < c.good(r.inputs[0].0).perish;
        if keeps && eaten(o) && r.inputs.iter().all(|(g, _)| handy[g.ix()]) {
            recipes[r.id.ix()] = true;
            for (g, _) in &r.outputs { goods[g.ix()] = true; }
        }
    }
    let mut practices = vec![false; c.practices.len()];
    for p in &c.practices {
        let here = matches!(p.venue, Venue::Home | Venue::Outdoors | Venue::Anywhere | Venue::Visit);
        practices[p.id.ix()] = c.practice_known(p.id) && here && p.inputs.iter().all(|(g, _)| goods[g.ix()]) && p.kit.iter().all(|g| goods[g.ix()]);
    }
    let mut buildings = vec![false; c.buildings.len()];
    let mut shelter: Option<(f32, BuildingTypeId)> = None;
    for b in &c.buildings {
        match b.class {
            BuildingClass::Ground => buildings[b.id.ix()] = true,
            BuildingClass::Dwelling if b.materials.iter().all(|(g, _)| goods[g.ix()]) && c.building_known(b.id) => {
                // The poorest such: the least work to raise.
                let work = b.build_hours + b.materials.iter().map(|(_, q)| q).sum::<f32>();
                if shelter.is_none_or(|s| work < s.0) { shelter = Some((work, b.id)); }
            }
            _ => {}
        }
    }
    if let Some((_, s)) = shelter { buildings[s.ix()] = true; }
    Foraging { goods, recipes, practices, buildings, shelter: shelter.map(|s| s.1) }
}

/// Make a codex the bands' (see the module comment). Idempotent: a codex already the bands' is left as it is.
pub fn wild(c: &mut Codex) {
    let mut f = foraging(c);
    if f.shelter.is_none() { f.shelter = Some(raise_shelter(c, &f)); f.buildings.push(true); }
    let shelter = f.shelter.unwrap();
    c.landmarks.house = shelter;
    // Techs that granted anything beyond the foragers' ways are not yet found; what they granted of the foragers'
    // ways is known without them.
    let nt = c.techs.len();
    c.known.resize(nt, false);
    for t in 0..nt {
        if !c.known[t] { continue; }
        let beyond = c.techs[t].grants.iter().any(|g| match g {
            TechGrant::Recipe { recipe } => !f.recipes[recipe.ix()],
            TechGrant::Practice { practice } => !f.practices[practice.ix()],
            TechGrant::Building { building } => !f.buildings.get(building.ix()).copied().unwrap_or(false),
            _ => true,
        });
        if beyond { c.known[t] = false; }
    }
    for r in c.recipes.iter_mut() { if f.recipes[r.id.ix()] { r.tech = None; } }
    for p in c.practices.iter_mut() { if f.practices[p.id.ix()] { p.tech = None; } }
    for b in c.buildings.iter_mut() { if f.buildings.get(b.id.ix()).copied().unwrap_or(false) { b.tech = None; } }
    // What was known with no tech, and is beyond the foragers' ways: behind new techs, a step from the land at a time.
    let step_of_good = |c: &Codex, g: GoodId| c.good(g).tier.max(1) as usize;
    let mut steps: Vec<Vec<TechGrant>> = Vec::new();
    let put = |steps: &mut Vec<Vec<TechGrant>>, k: usize, g: TechGrant| { if steps.len() < k { steps.resize(k, Vec::new()); } steps[k - 1].push(g); };
    for r in &c.recipes {
        if r.tech.is_some() || f.recipes[r.id.ix()] { continue; }
        let k = r.outputs.iter().map(|(g, _)| step_of_good(c, *g)).max().unwrap_or(1);
        put(&mut steps, k, TechGrant::Recipe { recipe: r.id });
    }
    for p in &c.practices {
        if p.tech.is_some() || f.practices[p.id.ix()] { continue; }
        let k = p.inputs.iter().map(|(g, _)| step_of_good(c, *g)).chain(p.kit.iter().map(|g| step_of_good(c, *g))).max().unwrap_or(1);
        put(&mut steps, k, TechGrant::Practice { practice: p.id });
    }
    for b in &c.buildings {
        if b.tech.is_some() || f.buildings.get(b.id.ix()).copied().unwrap_or(false) { continue; }
        let k = b.materials.iter().map(|(g, _)| step_of_good(c, *g)).max().unwrap_or(1);
        put(&mut steps, k, TechGrant::Building { building: b.id });
    }
    let old_techs = c.techs.len();
    let field = c.fields.first().map(|x| x.id).unwrap_or(FieldId(0));
    let cost = if c.techs.is_empty() { 100.0 } else { c.techs.iter().map(|t| t.cost).sum::<f32>() / c.techs.len() as f32 };
    let mut prev: Option<TechId> = None;
    for (i, grants) in steps.into_iter().enumerate() {
        if grants.is_empty() { continue; }
        let id = TechId(c.techs.len() as u16);
        for g in &grants {
            match g {
                TechGrant::Recipe { recipe } => c.recipes[recipe.ix()].tech = Some(id),
                TechGrant::Practice { practice } => c.practices[practice.ix()].tech = Some(id),
                TechGrant::Building { building } => c.buildings[building.ix()].tech = Some(id),
                _ => {}
            }
        }
        let name = format!("the {} step from the land", ordinal(i + 1));
        c.techs.push(TechDef { id, name, gloss: "ways of making and living a step further from what the land gives to bare hands".into(), field, requires: prev.into_iter().collect(), cost: cost * (i + 1) as f32, guess: cost * (i + 1) as f32, grants, clarity: 0.5, materials: Vec::new(), progress: 0.0 });
        c.known.push(false);
        prev = Some(id);
    }
    // Every other tech not yet found that stood on nothing waits on the step its own grants stand at.
    let made_step = |c: &Codex, g: &TechGrant| -> usize { match g {
        TechGrant::Recipe { recipe } => c.recipes[recipe.ix()].outputs.iter().map(|(x, _)| step_of_good(c, *x)).max().unwrap_or(1),
        TechGrant::Practice { practice } => c.practices[practice.ix()].inputs.iter().map(|(x, _)| step_of_good(c, *x)).max().unwrap_or(1),
        TechGrant::Building { building } => c.buildings[building.ix()].materials.iter().map(|(x, _)| step_of_good(c, *x)).max().unwrap_or(1),
        _ => 1,
    } };
    let step_techs: Vec<TechId> = (old_techs..c.techs.len()).map(|t| TechId(t as u16)).collect();
    for t in 0..old_techs {
        if c.known[t] || !c.techs[t].requires.is_empty() || step_techs.is_empty() { continue; }
        let k = c.techs[t].grants.iter().map(|g| made_step(c, g)).max().unwrap_or(1).min(step_techs.len());
        c.techs[t].requires.push(step_techs[k - 1]);
    }
    reckon(c);
}

fn ordinal(n: usize) -> &'static str { ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"].get(n - 1).copied().unwrap_or("further") }

/// Capabilities and the multipliers on yields and inputs, from the techs known (and nothing else).
pub fn reckon(c: &mut Codex) {
    c.capability = [0; N_CAPABILITY];
    c.yield_of = vec![1.0; c.recipes.len()];
    c.thrift_of.clear();
    for t in 0..c.techs.len() {
        if !c.known.get(t).copied().unwrap_or(false) { continue; }
        for g in c.techs[t].grants.clone() {
            match g {
                TechGrant::Capability { capability, levels } => c.capability[capability as usize] = c.capability[capability as usize].saturating_add(levels),
                TechGrant::Yield { recipe, factor } => if let Some(y) = c.yield_of.get_mut(recipe.ix()) { *y *= factor; },
                TechGrant::Thrift { recipe, good, factor } => c.thrift_of.push((recipe, good, factor)),
                _ => {}
            }
        }
    }
}

/// A shelter where the world has no dwelling of gathered stuff: raised by hand from the gathered stuff the poorest
/// dwelling the world knows is made of most (or, failing that, the commonest gathered stuff that is not food), with
/// the work its house takes for each tile, a single household's.
fn raise_shelter(c: &mut Codex, f: &Foraging) -> BuildingTypeId {
    let mut food = vec![false; c.goods.len()];
    for p in &c.practices { if p.yields.iter().any(|(w, y)| *w == Want::Sustenance && *y > 0.0) { for (g, _) in &p.inputs { food[g.ix()] = true; } } }
    let poorest = c.buildings.iter().filter(|b| b.class == BuildingClass::Dwelling).min_by(|a, b| a.quality.total_cmp(&b.quality)).cloned();
    let stuff = (0..c.goods.len()).filter(|g| f.goods[*g] && !food[*g] && c.goods[*g].class != GoodClass::Service)
        .max_by(|a, b| c.goods[*a].bulk.total_cmp(&c.goods[*b].bulk).then(b.cmp(a))).map(|g| GoodId(g as u16));
    let id = BuildingTypeId(c.buildings.len() as u16);
    let (hours, builder, style, q) = poorest.as_ref().map(|b| (b.build_hours, b.builder, b.style, b.quality)).unwrap_or((60.0, c.common, [0; 6], 0.3));
    let qty = poorest.as_ref().map(|b| b.materials.iter().map(|(_, q)| q).sum::<f32>()).unwrap_or(6.0);
    c.buildings.push(BuildingType {
        id, name: "shelter".into(), gloss: "a shelter of gathered stuff, raised by hand".into(), class: BuildingClass::Dwelling,
        min_size: (2, 2), max_size: (2, 2), max_storeys: 1, units_per_10: 2.5, materials: stuff.map(|g| vec![(g, qty)]).unwrap_or_default(),
        build_hours: hours, builder, upkeep: poorest.as_ref().map(|b| b.upkeep).unwrap_or(0.1), serves: Vec::new(), reach: 0, quality: q * 0.6, tech: None, style,
    });
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A generated world is found by foragers: they can eat from the land by hand and raise a shelter, nothing they
    /// know needs premises or tools they cannot make, and the rest of the world's ways lie ahead behind techs.
    #[test]
    fn a_generated_world_is_found_by_foragers() {
        for seed in 1..=8u64 {
            let c = crate::codex::gen::generate(seed, crate::codex::gen::GenOptions::default());
            assert!(crate::codex::gen::forager_fed(&c), "seed {seed}: the foragers cannot eat");
            assert!(c.building_known(c.landmarks.house) && c.building(c.landmarks.house).class == BuildingClass::Dwelling, "seed {seed}: no shelter");
            let f = foraging(&c);
            for r in c.recipes.iter().filter(|r| c.recipe_known(r.id)) {
                assert!(r.inputs.iter().all(|(g, _)| f.goods[g.ix()]), "seed {seed}: {} needs what foragers lack", r.name);
            }
            for p in c.practices.iter().filter(|p| c.practice_known(p.id)) { assert!(!matches!(p.venue, Venue::At(_)), "seed {seed}: {} needs premises", p.name); }
            let (kr, kp, unknown) = (c.recipes.iter().filter(|r| c.recipe_known(r.id)).count(), c.practices.iter().filter(|p| c.practice_known(p.id)).count(), c.known.iter().filter(|k| !**k).count());
            assert!(unknown > 0, "seed {seed}: nothing left to find");
            eprintln!("seed {seed}: {kr} of {} recipes, {kp} of {} practices known; {unknown} techs to find; shelter {}", c.recipes.len(), c.practices.len(), c.building(c.landmarks.house).name);
        }
    }

    /// Every generated world feeds its bands through every stretch of the year within a forager's ordinary hours,
    /// on the ways they know (game and fish among them, and a way of keeping food), and its round puts by no more
    /// than its lean stretches call for.
    #[test]
    fn a_generated_world_feeds_its_bands_through_the_year() {
        for seed in 1..=8u64 {
            let c = crate::codex::gen::generate(seed, crate::codex::gen::GenOptions::default());
            let h = least_hours(&c);
            assert!(h / WORKING_SHARE <= FORAGING_HOURS, "seed {seed}: a worker needs {:.2} hours a day", h / WORKING_SHARE);
            let ws = ways(&c);
            let need = c.want_fall[Want::Sustenance as usize];
            let rd = round(&c, &ws, need, FORAGING_HOURS * WORKING_SHARE);
            assert!(rd.fed, "seed {seed}: the round does not feed");
            assert!(rd.worked.iter().all(|x| *x <= FORAGING_HOURS * WORKING_SHARE + 1e-3), "seed {seed}: the round works past ordinary hours");
            eprintln!("seed {seed}: {:.2} hours a worker at least; {} ways; most held {:.1} days' need", h / WORKING_SHARE, ws.len(), rd.store.iter().cloned().fold(0.0f32, f32::max) / need);
        }
    }
}
