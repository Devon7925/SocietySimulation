//! Net present utility: what anything is worth to a person, built from their own preferences and learned from
//! futures rather than set by a rule.
//!
//! A person's utility at any moment is their wellbeing (`life::wellbeing`): its parts, each weighed by their own
//! preferences. Nothing else carries worth of its own. What anything more is worth to someone is what it does to
//! one value function: what they can expect to enjoy from here on, discounted by their patience, as a function of
//! where they stand (`State`):
//!
//!  * their body: each want's level, and the body's reserve (what it has lost to hunger);
//!  * their household's food, as the days its people would be fed eating it at their need, the food that spoils
//!    soonest first while the rest keeps as it keeps (so a store that keeps counts for the lean days ahead and one
//!    that rots does not); its stores of each other want, as days of need met; each kit or tool, as uses held.
//!    Each good counts toward the ways the house can use it with what it holds (`Way`: eaten or used as it is, or,
//!    for food, first made at home into something that is - a grain baked into loaves), shared among them as the
//!    futures' houses were seen to share their use of it (`uses_of`);
//!  * whether they are a child, and the share of their household that is;
//!  * the day of the year, which the household's food is weighed by (what a store is worth before the lean season
//!    and after the harvest differs).
//!
//! The value of each part of wellbeing (`N_PARTS`) is one such function, linear in those: each want by the two terms
//! wellbeing itself takes it in (`life::want_terms`), the reserve, the food and each other store on a log scale of
//! days of need, each kit by the log of its uses held; the food and the constant term each in a few harmonics of the year
//! (`Foresight::harmonics`). A person's value is the parts' values weighed by their preferences, at their own
//! discount (`delta`; the values are fitted at a few discounts spanning the town's patience,
//! `Foresight::patience_grid`, and read between them).
//!
//! The values are fitted to futures: now and then (`Foresight::cadence_days`) the world is copied and run ahead
//! (`Foresight::horizon_days`), some households first given or relieved of some of a good to see what that does
//! (`Foresight::probe_share`, `probe_days`) and some people one of their wants; each person's parts are summed over
//! the future as they come, hour by hour and discounted, and to that is added the value of where they stand at its
//! end (or death's, if they die: every part at its least, for ever); the coefficients are those that make the value
//! of where they stood at the start equal that, over everything seen (least-squares temporal differences, Bradtke
//! and Barto 1996), older futures counting for less (`Foresight::memory_days`). What chance moved as a future began
//! is its own instrument for the features it moved (instrumental variables), so that what a want or a store is
//! worth is read from those moves alone, not from the houses that happen to hold more; the value never falls with a
//! want met or a holding more (`Shape::signs`). Before the first day the town imagines a run of its
//! year (`Foresight::warmup` looks along it), so that people know their seasons from the start. Inside a future
//! nothing looks ahead again: the latest values serve.
//!
//! Every decision reads the value (`mv`, `worth`, `cost`, `want_worth`): the difference it makes to where they
//! stand, a cheap look-up of each person's coefficients for the day (`morning`). A coin is worth what it buys:
//! the best of what the house believes it can buy, per coin, at the prices it has seen.
use crate::codex::{GoodClass, Venue};
use crate::rng::{key, Rng};
use crate::types::*;
use serde::{Deserialize, Serialize};

/// The compute settings of looking ahead: the only numbers valuation rests on besides the world's facts and each
/// person's preferences. They trade cost against how sharp and how current the estimates are, and how finely the
/// value function can bend.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Foresight {
    /// Futures run at each look. 0: nobody looks ahead; what was learned stays.
    pub futures: u32,
    /// Days each future is run.
    pub horizon_days: u32,
    /// Days between looks.
    pub cadence_days: u32,
    /// Share of households given or relieved of some of a good as a future begins (to see what that does).
    pub probe_share: f32,
    /// The most a household is given, in days of its use of the good.
    pub probe_days: f32,
    /// Observations a running mean is taken over (a household's drawdown of each good; a partner's hours at home).
    pub window: u32,
    /// Days over which what a future showed counts for less and less (by half over about two-thirds of it).
    pub memory_days: u32,
    /// Looks taken along an imagined run of the town before the first day.
    pub warmup: u32,
    /// Harmonics of the year the food and constant terms are taken in.
    pub harmonics: u32,
    /// Points a larder's days are summed over, to take the food term in the year's harmonics on the days the food
    /// would be eaten (`food_terms`).
    pub season_nodes: u32,
    /// Discounts the values are fitted at, spanning the town's patience.
    pub patience_grid: u32,
    /// The longest a divisible task (a stint of making or raising a roof) runs before the person chooses again:
    /// how often people reconsider, not what anything is worth.
    pub stint_slots: u32,
    /// How often a household looks again into what to buy or make (sooner once someone has shopped or made).
    pub reweigh_slots: u32,
}
impl Default for Foresight {
    fn default() -> Self {
        Foresight { futures: 1, horizon_days: 1, cadence_days: 1, probe_share: 0.5, probe_days: 90.0, window: 12, memory_days: DAYS_PER_YEAR, warmup: DAYS_PER_YEAR, harmonics: 1, season_nodes: 24, patience_grid: 3, stint_slots: 16, reweigh_slots: 8 }
    }
}

/// What is valued: a point of a want, a coin, or a unit of a good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Want(Want), Coin, Good(GoodId) }

/// A holding, for valuing what someone has or would give up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holding { Coin, Good(GoodId) }
impl Holding { pub fn kind(self) -> Kind { match self { Holding::Coin => Kind::Coin, Holding::Good(g) => Kind::Good(g) } } }

/// What the futures have shown, kept in the world.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ExpectState {
    /// Looks taken so far, and the day of the last.
    pub looks: u32,
    pub last_day: i32,
    /// (No longer measured: what a point of each want left of each want at a future's horizon. The value function
    /// carries it.)
    pub carry: Vec<[Seen; N_WANT]>,
    /// Mean price of each good over the futures' days.
    pub price: Vec<f32>,
    /// `use_qty` per good, as of the last look.
    pub uses: Vec<f32>,
    /// The value function.
    pub value: Value,
    /// Units of each good a future's houses have drawn for each use (by good: the use, `Way::via`, and units), since
    /// it was last read. Kept only in futures.
    pub drawn: Vec<Vec<(u32, f64)>>,
    /// Promises the futures have seen fall due, and kept (in part, by the share handed over), each older look
    /// counting for less: (kept, due, gifts given).
    pub promises: (f64, f64, f64),
    /// What those promises and gifts were worth to those they were made to (the sum of its logarithm, and how many
    /// were worth anything), summed the same way (`agree::typical`).
    #[serde(default)]
    pub deeds: (f64, f64),
}

/// The value function: its layout, what it rests on, its coefficients, and everyone's for the day.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Value {
    /// Goods that are kit or tools (each counted on its own; what is used up is counted by the want it answers).
    pub kit: Vec<GoodId>,
    /// The daily discounts fitted at.
    pub grid: Vec<f32>,
    /// Features (the full layout, `Shape`).
    pub dim: u32,
    /// What the futures showed, each older look counting for less: the number of observations; sums of features at
    /// the start by features at the start (`c`), at the end (`e`); of features at the end by features at the end
    /// (`f`); of features at the start and at the end by the discounted parts (`b`, `d`: by discount and part); and
    /// of the squared discounted parts (`rr`).
    pub n: f64,
    pub c: Vec<f64>,
    pub e: Vec<f64>,
    pub f: Vec<f64>,
    pub b: Vec<f64>,
    pub d: Vec<f64>,
    pub rr: Vec<f64>,
    /// The same with the instruments in place of the features at the start (`Window::z`): by features at the start
    /// (`cz`) and at the end (`ez`), by the discounted parts (`bz`); and each instrument's sum of squares (`zz`).
    pub cz: Vec<f64>,
    pub ez: Vec<f64>,
    pub bz: Vec<f64>,
    pub zz: Vec<f64>,
    /// Coefficients, by discount, part and feature.
    pub theta: Vec<f32>,
    /// The coefficients people act on: every fit so far averaged, each older fit counting for less at the
    /// statistics' own rate (as `n` is kept), and how much weight the average holds.
    pub acted: Vec<f32>,
    pub acted_n: f64,
    /// Points of each want a unit of each good gives used the best known way it is the chief good of (by good, then
    /// want).
    pub pts: Vec<f32>,
    /// The known ways a house can put each good to use itself (by good): `want_points`'s, each with what it needs.
    pub ways: Vec<Vec<Way>>,
    /// What the futures' houses were seen to put each good to (by good: the use, `Way::via`, and units drawn for it,
    /// older futures counting for less as in the value function's statistics).
    pub seen_use: Vec<Vec<(u32, f64)>>,
    /// What one person's own ways would need of each good a day (`rate` before a house has seen its own), as of
    /// the morning.
    pub need: Vec<f32>,
    /// Each person's coefficients for the day (by person; empty for the absent), on the day's features (`Shape`).
    pub coef: Vec<Vec<f32>>,
    /// The days a promise made today may fall due (`agree::next_season`), and each person's coefficients for each.
    #[serde(default)]
    pub due_days: Vec<i32>,
    #[serde(default)]
    pub due_coefs: Vec<Vec<Vec<f32>>>,
    pub day: i32,
}

/// A way a house can put a unit of a good to use: the points of each want it gives, and what the house must hold
/// besides (kit and tools, at least `life::KIT_HELD` of each; the other goods that go into it, some of each); and
/// what it begins with (`via`: the practice it is used in, or the recipe it is first made into), as uses are seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Way { pub yields: Vec<(u8, f32)>, pub kit: Vec<GoodId>, pub with: Vec<GoodId>, pub via: u32 }
impl Way {
    fn y(&self, k: usize) -> f32 { self.yields.iter().filter(|x| x.0 as usize == k).map(|x| x.1).sum() }
}

/// What has been seen of something measured: the running mean and mean square over the last `window` or so, and
/// how many it rests on.
pub type Seen = (f32, f32, u32);

/// What a household believes of the world beyond its door, from its own dealings and its own futures: prices it has
/// seen or paid, and how fast it goes through each good. Each house knows only what it has seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Belief {
    pub price: Vec<(GoodId, f32, i32)>,
    /// Units of each good it went through a day in its futures (by good), and looks each rests on.
    pub rate: Vec<(f32, u32)>,
    /// What working each recipe it has worked yields in each season, as a multiple of its plain yield: the mean of
    /// what it found, and the days that rests on (see `season_mult`).
    pub season: Vec<(RecipeId, Vec<(f32, f32)>)>,
}
impl Belief {
    /// What the house believes working a recipe yields on a day of the year, as a multiple of its plain yield: the
    /// seasonal round its way of life remembers (the codex's seasons, as one year's days of experience of each),
    /// moved by what it has itself found working it since (`found`). A belief, held and revised like any other.
    pub fn season_mult(&self, c: &crate::codex::Codex, r: &crate::codex::Recipe, doy: u32) -> f32 {
        let s = c.season_on(doy % DAYS_PER_YEAR).ix();
        let remembered = if r.season.len() == c.seasons.len() { r.season.get(s).copied().unwrap_or(1.0) } else { 1.0 };
        match self.season.iter().find(|x| x.0 == r.id).and_then(|x| x.1.get(s)).filter(|x| x.1 > 0.0) { Some(x) => x.0, None => remembered }
    }
    /// The house found working a recipe on a day of the year yield `x` times its plain yield, over `days` of work.
    pub fn found(&mut self, c: &crate::codex::Codex, r: &crate::codex::Recipe, doy: u32, x: f32, days: f32) {
        if !(x.is_finite() && days > 0.0) { return; }
        let n = c.seasons.len().max(1);
        let s = c.season_on(doy % DAYS_PER_YEAR).ix().min(n - 1);
        let i = match self.season.iter().position(|e| e.0 == r.id) { Some(i) => i, None => { self.season.push((r.id, Vec::new())); self.season.len() - 1 } };
        let row = &mut self.season[i].1;
        if row.len() != n {
            *row = (0..n).map(|k| (if r.season.len() == n { r.season[k] } else { 1.0 }, c.seasons[k].days as f32)).collect();
        }
        let e = &mut row[s];
        e.1 += days;
        e.0 += (x - e.0) * days / e.1;
    }
    /// The price they believe a good goes for, if they have seen it.
    pub fn price(&self, g: GoodId) -> Option<f32> { self.price.iter().find(|x| x.0 == g).map(|x| x.1) }
    /// They saw (or paid) a price.
    pub fn saw(&mut self, g: GoodId, price: f32, day: i32) {
        if !(price.is_finite() && price > 0.0) { return; }
        match self.price.iter_mut().find(|x| x.0 == g) { Some(x) => { x.1 = price; x.2 = day; } None => self.price.push((g, price, day)) }
    }
}

/// A running mean over the last `window` observations or so.
fn learn(m: &mut (f32, u32), x: f32, window: u32) {
    if !x.is_finite() { return; }
    m.1 = (m.1 + 1).min(window.max(1));
    m.0 += (x - m.0) / m.1 as f32;
}

// ------------------------------------------------------------ the person's side

/// A person's daily discount factor: their patience is the weight a year ahead carries against today.
pub fn delta(w: &World, p: PersonId) -> f32 {
    let pat = w.get_person(p).map_or(0.5, |x| x.prefs[Pref::Patience]);
    discount_of(pat)
}
fn discount_of(patience: f32) -> f32 { patience.clamp(1e-4, 1.0 - 1e-6).powf(1.0 / DAYS_PER_YEAR as f32) }

/// How a person weighs the parts: their preferences, as `life::reweigh` weighs them into the total.
pub fn weights(prefs: &Prefs) -> [f32; N_PARTS] {
    let mut wt = [0.0; N_PARTS];
    let s: f32 = (0..N_PARTS).map(|k| prefs.0[k].max(0.0)).sum();
    for k in 0..N_PARTS { wt[k] = if s > 1e-6 { prefs.0[k].max(0.0) / s } else { 0.0 }; }
    wt
}

/// Weigh parts by a person's preferences.
fn weigh(w: &World, p: PersonId, parts: &[f32; N_PARTS]) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let wt = weights(&per.prefs);
    (0..N_PARTS).map(|j| wt[j] * parts[j]).sum()
}

/// What a slot of this person's time is worth to them in itself: the leisure a free slot gives, at the margin,
/// weighed by their preferences (what anything else they do with it must make up for, besides what it does to
/// where they stand).
pub fn slot_worth(w: &World, p: PersonId) -> f32 { free_slot(w, p) }

/// What a free slot (one not spent at work or asleep) is worth to this person today: the leisure their own hours
/// give, at the margin, weighed by their preferences.
pub fn free_slot(w: &World, p: PersonId) -> f32 {
    let v = weigh(w, p, &crate::life::free_slope(w, p));
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// What relishing `servings` more of food today is worth to this person (the pleasure of eating, `life::relish`):
/// a day's leisure, weighed by their preferences. (Felt now and gone by the night: no part of where they stand.)
pub fn relish_worth(w: &World, p: PersonId, servings: f32) -> f32 {
    let v = weigh(w, p, &crate::life::relish_slope(w, p, servings));
    if v.is_finite() { v } else { 0.0 }
}

/// Present members of a household.
fn heads(w: &World, h: HouseholdId) -> f32 { w.households[h.ix()].members.iter().filter(|m| w.persons[m.ix()].present).count().max(1) as f32 }

/// The least of a good one use of it takes (by the known practices that use it).
pub fn use_qty(w: &World, g: GoodId) -> f32 {
    match w.expect.uses.get(g.ix()) { Some(q) => *q, None => use_qty_of(w, g) }
}
fn use_qty_of(w: &World, g: GoodId) -> f32 {
    let c = &w.codex;
    c.practices.iter().filter_map(|p| p.inputs.iter().find(|(x, _)| *x == g).map(|(_, q)| *q).or(if p.kit.contains(&g) { Some(1.0) } else { None }))
        .fold(f32::MAX, f32::min).min(1e6).max(1e-3)
}

/// The rate a household goes through a good, a day: what its futures showed, or, before they have shown anything,
/// what its own ways would need of it.
pub fn rate(w: &World, hh: HouseholdId, g: GoodId) -> f32 {
    if let Some(r) = w.households[hh.ix()].belief.rate.get(g.ix()).filter(|x| x.1 > 0 && x.0 > 0.0) { return r.0; }
    let need = w.expect.value.need.get(g.ix()).copied().unwrap_or_else(|| need_rate(w, g, 0));
    need * heads(w, hh)
}
fn need_rate(w: &World, g: GoodId, depth: usize) -> f32 {
    let c = &w.codex;
    let mut r = 0.0f32;
    for pr in c.practices.iter().filter(|x| c.practice_known(x.id)) {
        if let Some((_, q)) = pr.inputs.iter().find(|(x, _)| *x == g) { r += q * sessions_a_day(w, pr); }
    }
    if r == 0.0 && depth < 4 {
        for rc in c.recipes.iter().filter(|x| c.recipe_known(x.id)) {
            let Some((_, q)) = rc.inputs.iter().find(|(x, _)| *x == g) else { continue };
            let Some((o, n)) = rc.outputs.first() else { continue };
            r = r.max(need_rate(w, *o, depth + 1) * q / n.max(1e-6));
        }
    }
    r
}
/// A day's sessions of a practice one person would keep to for the want it chiefly answers (that want's fall a
/// day over what a session gives it).
fn sessions_a_day(w: &World, pr: &crate::codex::Practice) -> f32 {
    pr.yields.iter().filter(|(_, y)| *y > 0.0).map(|(k, y)| w.codex.want_fall[*k as usize] / y).fold(0.0f32, f32::max)
}

// ------------------------------------------------------------ the value function's shape

/// The layout of the features: the terms each part's value is linear in. Each term is a feature of where they
/// stand, the food terms and the constant each also in the year's harmonics.
#[derive(Clone, Copy, Debug)]
struct Shape { s: usize, kit: usize }
impl Shape {
    fn of(w: &World) -> Shape { Shape { s: 1 + 2 * w.settings.foresight.harmonics as usize, kit: w.expect.value.kit.len() } }
    /// The day's features: the constant, each want's two terms, the reserve and the peril, child, dependants, the
    /// food, the stores of each other want, each kit, and how they stand in their circle (`agree::circle`: regard
    /// and trust).
    fn base(&self) -> usize { 1 + 2 * N_WANT + 2 + 2 + 1 + (N_WANT - 1) + self.kit + 2 }
    fn want(&self, k: usize) -> usize { 1 + 2 * k }
    fn reserve(&self) -> usize { 1 + 2 * N_WANT }
    fn peril(&self) -> usize { self.reserve() + 1 }
    fn child(&self) -> usize { self.reserve() + 2 }
    fn food(&self) -> usize { self.child() + 2 }
    /// The store of a want other than sustenance (by its index, sustenance's skipped).
    fn store(&self, k: usize) -> usize { self.food() + k }
    fn kit(&self, i: usize) -> usize { self.food() + N_WANT + i }
    fn regard(&self) -> usize { self.food() + N_WANT + self.kit }
    fn trusted(&self) -> usize { self.regard() + 1 }
    /// Whether a day's feature is one the futures move by chance as they begin (`explore`): a want, or what a house
    /// holds.
    fn explored(&self, i: usize) -> bool { (i >= self.want(0) && i < self.reserve()) || i >= self.food() }
    /// Whether a day's feature is taken in the year's harmonics.
    fn seasonal(&self, i: usize) -> bool { i == 0 || i == self.food() }
    fn dim(&self) -> usize { self.base() + (self.s - 1) * 2 }
    /// The day's coefficients: one for each day's feature, then the food term's harmonics after the first (the
    /// food is valued on the days it would be eaten, so its harmonics are not folded onto the day), then the day
    /// of the year they are for.
    fn day_len(&self) -> usize { self.base() + self.s }
    /// The food term's `q`th harmonic in the day's features and coefficients.
    fn food_h(&self, q: usize) -> usize { if q == 0 { self.food() } else { self.base() + q - 1 } }
    fn doy(&self) -> usize { self.base() + self.s - 1 }
    /// Which way each full coefficient must lie for the value never to fall with more of a want met or more of a
    /// holding (wellbeing rises with every want, and a good can always be left unused): +1 not below nothing, -1
    /// not above, 0 either way. A seasonal term's harmonics are bounded with its mean (`bound_seasons`).
    fn signs(&self) -> Vec<i8> {
        let mut out = Vec::with_capacity(self.dim());
        for i in 0..self.base() {
            let sign: i8 = if i >= self.want(0) && i < self.reserve() { if (i - self.want(0)) % 2 == 0 { 1 } else { -1 } }
                else if i == self.reserve() || i >= self.food() { 1 } else if i == self.peril() { -1 } else { 0 };
            if self.seasonal(i) { out.push(sign); for _ in 1..self.s { out.push(0); } } else { out.push(sign); }
        }
        out
    }
    /// A seasonal term that must not fall below nothing kept so on every day of the year: its harmonics scaled back
    /// to no more than its mean.
    fn bound_seasons(&self, theta: &mut [f64]) {
        let mut j = 0;
        for i in 0..self.base() {
            if !self.seasonal(i) { j += 1; continue; }
            if i == self.food() {
                let amp: f64 = theta[j + 1..j + self.s].iter().map(|x| x.abs()).sum();
                if amp > theta[j] { let f = theta[j].max(0.0) / amp; for x in &mut theta[j + 1..j + self.s] { *x *= f; } }
            }
            j += self.s;
        }
    }
    /// The full features from the day's (the food's harmonics already among them) and the year's harmonics on
    /// the day.
    fn full(&self, base: &[f32], harm: &[f32], out: &mut Vec<f32>) {
        out.clear();
        for (i, x) in base.iter().enumerate().take(self.base()) {
            if i == self.food() { for q in 0..self.s { out.push(base.get(self.food_h(q)).copied().unwrap_or(0.0)); } }
            else if self.seasonal(i) { for q in harm { out.push(x * q); } } else { out.push(*x); }
        }
    }
    /// The full coefficients folded onto the day's features (the food's kept by harmonic).
    fn fold(&self, theta: &[f32], harm: &[f32], out: &mut [f32]) {
        let mut j = 0;
        for i in 0..self.base() {
            if i == self.food() { for q in 0..self.s { out[self.food_h(q)] = theta[j + q]; } j += self.s; }
            else if self.seasonal(i) { out[i] = (0..self.s).map(|q| theta[j + q] * harm[q]).sum(); j += self.s; } else { out[i] = theta[j]; j += 1; }
        }
    }
}

/// The food term in the year's harmonics, between larders of `from` and `to` days: each day a larder would feed
/// its people, from the day of the year `doy`, taken in the harmonics of the day it would be eaten, weighed as
/// the log scale of days weighs it (`days_level`: the `t`th day by 1/(1+t)). The first is the change in
/// `days_level` itself. (Summed along the log of the days at points no further apart than a `season_nodes`th of
/// a year's.)
fn food_terms(w: &World, from: f32, to: f32, doy: f32, out: &mut [f32]) {
    let n = w.settings.foresight.harmonics as usize;
    let norm = (1.0 + DAYS_PER_YEAR as f32).ln();
    let (u0, u1) = ((1.0 + from.max(0.0)).ln(), (1.0 + to.max(0.0)).ln());
    out[0] = (u1 - u0) / norm;
    for x in out.iter_mut().skip(1) { *x = 0.0; }
    if u1 == u0 { return; }
    let m = ((u1 - u0).abs() / norm * w.settings.foresight.season_nodes.max(1) as f32).ceil().max(1.0) as u32;
    let du = (u1 - u0) / m as f32;
    for i in 0..m {
        let t = (u0 + (i as f32 + 0.5) * du).exp() - 1.0;
        let a = std::f32::consts::TAU * (doy + t) / DAYS_PER_YEAR as f32;
        for k in 1..=n {
            if 2 * k >= out.len() { break; }
            out[2 * k - 1] += (a * k as f32).cos() * du / norm;
            out[2 * k] += (a * k as f32).sin() * du / norm;
        }
    }
}

/// What going from a larder of `from` days to one of `to` does to the food term, by a day's coefficients.
fn food_gain(w: &World, c: &[f32], from: f32, to: f32) -> f32 {
    let sh = Shape::of(w);
    let mut t = [0.0f32; 16];
    let t = &mut t[..sh.s.min(16)];
    food_terms(w, from, to, c.get(sh.doy()).copied().unwrap_or(0.0), t);
    (0..t.len()).map(|q| c.get(sh.food_h(q)).copied().unwrap_or(0.0) * t[q]).sum()
}

/// The year's harmonics on a day: 1, then the cosine and sine of each.
fn harmonics(w: &World, doy: u32) -> Vec<f32> {
    let n = w.settings.foresight.harmonics as usize;
    let a = std::f32::consts::TAU * (doy % DAYS_PER_YEAR) as f32 / DAYS_PER_YEAR as f32;
    let mut out = vec![1.0];
    for k in 1..=n { out.push((a * k as f32).cos()); out.push((a * k as f32).sin()); }
    out
}

/// The value of a want at a level, by its two coefficients on wellbeing's own terms of it.
#[inline]
fn want_value(c: &[f32], level: f32) -> f32 { let t = crate::life::want_terms(level); c[0] * t[0] + c[1] * t[1] }

/// Days of a want's need held as a level: on a log scale, a year's at 1.
#[inline]
fn days_level(days: f32) -> f32 { (1.0 + days.max(0.0)).ln() / (1.0 + DAYS_PER_YEAR as f32).ln() }
/// A kit held, as a level: the log of one more than the uses of it held.
#[inline]
fn kit_level(w: &World, g: GoodId, held: f32) -> f32 { (1.0 + held.max(0.0) / use_qty(w, g)).ln() }
/// The body's reserve as a level, `more` points of sustenance taken into the body (or, below nothing, drawn from it)
/// besides. A loss is counted as a share of all the body could give of itself before it could not live
/// (`body::WASTED_LIMIT`, at the person's age), so a day of loss made up counts alike however deep the loss (the
/// nearness of death is `peril_level`'s). What is laid on past the full is counted in days of need, and counts for
/// less the more is laid on. (Counting the surplus too as a share of the whole store let laying on fat take the
/// worth of food in the larder: section 30.)
#[inline]
fn reserve_level(w: &World, p: PersonId, more: f32) -> f32 {
    use crate::demography::body;
    let d = (body::reserve(w, p) + more) / w.codex.want_fall[Want::Sustenance as usize].max(1e-3);
    if d >= 0.0 { return 0.5 * (1.0 + d / (1.0 + d)); }
    let age = w.get_person(p).map(|x| x.age_on(w.day())).unwrap_or(0.0);
    0.5 * (1.0 + d / (body::WASTED_LIMIT / body::waste_a_day(age)).max(1e-3))
}

/// How near death by want they stand: one over one more than the days of need they could still live on what is in
/// them - in the stomach (the sustenance want, a day's need at full) and in the body before it could not live
/// (`body::days_left`). The reserve's level is steepest by a well-fed body and flat by a starving one, this the
/// other way about; between them the value function can take the shape the futures show (design notes, section
/// 26). `more` points of sustenance eaten besides (below nothing, drawn).
#[inline]
fn peril_level(w: &World, p: PersonId, more: f32) -> f32 {
    let need = w.codex.want_fall[Want::Sustenance as usize].max(1e-3);
    let t = (crate::demography::body::days_left(w, p) + (crate::life::want_now(w, p, Want::Sustenance) + more) / need).max(0.0);
    1.0 / (1.0 + t)
}
#[inline]
fn pts(w: &World, g: GoodId, k: usize) -> f32 { w.expect.value.pts.get(g.ix() * N_WANT + k).copied().unwrap_or(0.0) }

/// Points of each want a unit of a good gives this house, the best way it can put it to use with what it holds.
fn house_pts(w: &World, hh: HouseholdId, g: GoodId) -> [f32; N_WANT] {
    let mut out = [0.0f32; N_WANT];
    for x in house_ways(w, hh, g) { for (k, y) in &x.yields { out[*k as usize] = out[*k as usize].max(*y); } }
    out
}

/// The ways this house can put a good to use with what it holds.
fn house_ways<'a>(w: &'a World, hh: HouseholdId, g: GoodId) -> impl Iterator<Item = &'a Way> + 'a {
    let house = &w.households[hh.ix()];
    w.expect.value.ways.get(g.ix()).map(|v| v.as_slice()).unwrap_or(&[]).iter()
        .filter(move |x| x.kit.iter().all(|t| house.has(*t) >= crate::life::KIT_HELD) && x.with.iter().all(|t| house.has(*t) > 0.0))
}

/// What a household holds, as the value function reads it: its food as (good, days of its people's need, share
/// lost a day), the food that spoils soonest first; the days of need of each other want its stores would meet;
/// and its people. What it holds of a good counts toward the uses houses were seen to put that good to in the
/// futures (`uses_of`), never by what the value function makes of those uses, so that no reading of a store can
/// bear itself out. Worked out once for as many valuations as are made of it.
pub struct Larder { hh: HouseholdId, food: Vec<(GoodId, f32, f32)>, fed: f32, store: [f32; N_WANT], n: f32 }

/// A household's larder as it stands.
pub fn larder(w: &World, hh: HouseholdId) -> Larder {
    let n = heads(w, hh);
    let fall = &w.codex.want_fall;
    let mut l = Larder { hh, food: Vec::new(), fed: 0.0, store: [0.0; N_WANT], n };
    for (g, q) in w.households[hh.ix()].stock.iter().enumerate().filter(|(_, q)| **q > 0.0) {
        let g = GoodId(g as u16);
        for (share, ys) in uses_of(w, hh, g) {
            for k in 0..N_WANT {
                if ys[k] <= 0.0 { continue; }
                let days = share * q * ys[k] / (fall[k].max(1e-3) * n);
                if k != Want::Sustenance as usize { l.store[k] += days; continue; }
                match l.food.iter_mut().find(|f| f.0 == g) { Some(f) => f.1 += days, None => l.food.push((g, days, w.codex.good(g).perish.clamp(0.0, 1.0))) }
            }
        }
    }
    l.food.sort_by(|a, b| b.2.total_cmp(&a.2));
    l.fed = fed_days(&l.food, None);
    l
}

/// The uses this house would put a good to, as the futures' houses were seen to put it (`Value::seen_use`), among
/// the ways this house can use it: each use's share of what it holds, and the points of each want a unit given to
/// it yields. A good no house was seen to put to any of those uses counts toward every want it could serve.
fn uses_of(w: &World, hh: HouseholdId, g: GoodId) -> Vec<(f32, [f32; N_WANT])> {
    let seen = w.expect.value.seen_use.get(g.ix());
    let mut out: Vec<(u32, f64, [f32; N_WANT])> = Vec::new();
    for x in house_ways(w, hh, g) {
        let i = match out.iter().position(|o| o.0 == x.via) {
            Some(i) => i,
            None => { out.push((x.via, seen.and_then(|v| v.iter().find(|s| s.0 == x.via)).map_or(0.0, |s| s.1), [0.0; N_WANT])); out.len() - 1 }
        };
        for (k, y) in &x.yields { let o = &mut out[i].2[*k as usize]; *o = o.max(*y); }
    }
    let all: f64 = out.iter().map(|o| o.1).sum();
    if !(all > 0.0) { return vec![(1.0, house_pts(w, hh, g))]; }
    out.into_iter().filter(|o| o.1 > 0.0).map(|o| ((o.1 / all) as f32, o.2)).collect()
}

/// A use of a good: begun in a practice, or in a recipe it is first made into.
pub fn via_practice(id: crate::codex::PracticeId) -> u32 { id.0 as u32 }
pub fn via_recipe(id: crate::codex::RecipeId) -> u32 { 1 << 16 | id.0 as u32 }

/// In a future, a house drew `q` of a good for a use (`via_practice`, `via_recipe`): noted, to be read as the town
/// learns what its goods are put to.
pub fn note_use(w: &mut World, g: GoodId, via: u32, q: f32) {
    if !w.is_fork() || !(q > 0.0) { return; }
    let d = &mut w.expect.drawn;
    if d.len() <= g.ix() { d.resize(g.ix() + 1, Vec::new()); }
    match d[g.ix()].iter_mut().find(|x| x.0 == via) { Some(x) => x.1 += q as f64, None => d[g.ix()].push((via, q as f64)) }
}

/// What a future's houses were seen to draw for each use since last read, folded into what the town knows of
/// them (older futures counting for less as in `fold_in`).
fn fold_uses(w: &mut World, f: &mut World) {
    let cfg = w.settings.foresight;
    let keep = (1.0 - cfg.cadence_days.max(1) as f64 / cfg.memory_days.max(1) as f64).clamp(0.0, 1.0);
    let drawn = std::mem::take(&mut f.expect.drawn);
    let seen = &mut w.expect.value.seen_use;
    for v in seen.iter_mut() { for x in v.iter_mut() { x.1 *= keep; } }
    if seen.len() < drawn.len() { seen.resize(drawn.len(), Vec::new()); }
    for (g, v) in drawn.into_iter().enumerate() {
        for (via, q) in v { match seen[g].iter_mut().find(|x| x.0 == via) { Some(x) => x.1 += q, None => seen[g].push((via, q)) } }
    }
}

/// What `q` of a good put to one use does to a house's larder, by a set of coefficients.
fn way_worth(w: &World, c: &[f32], l: &Larder, g: GoodId, ys: &[f32; N_WANT], q: f32) -> f32 {
    let sh = Shape::of(w);
    let fall = &w.codex.want_fall;
    let days = |k: usize| q * ys[k] / (fall[k].max(1e-3) * l.n);
    let mut v = 0.0f32;
    let k0 = Want::Sustenance as usize;
    if ys[k0] > 0.0 {
        let more = (g, days(k0), w.codex.good(g).perish.clamp(0.0, 1.0));
        v += food_gain(w, c, l.fed, fed_days(&l.food, Some(more)));
    }
    for k in 1..N_WANT { if ys[k] > 0.0 { v += c[sh.store(k)] * (days_level(l.store[k] + days(k)) - days_level(l.store[k])); } }
    v
}

/// Days a larder would keep its people fed, eaten at their need with nothing more coming in, the food that spoils
/// soonest eaten first while the rest keeps as it keeps (the larder's food, with `more` days of need
/// of one good added).
fn fed_days(food: &[(GoodId, f32, f32)], more: Option<(GoodId, f32, f32)>) -> f32 {
    let mut t = 0.0f32;
    let mut eat = |a: f32, p: f32| {
        let left = a * (1.0 - p).powf(t);
        // Eaten at a day's need a day while a share `p` of what is left goes off: ln(1 + p a) / p days (a days if
        // it does not go off).
        t += if p > 1e-6 { (1.0 + p * left).ln() / p } else { left };
    };
    let mut pending = more.filter(|m| !food.iter().any(|f| f.0 == m.0));
    for (g, a, p) in food {
        if let Some(m) = pending.filter(|m| m.2 > *p) { eat(m.1.max(0.0), m.2); pending = None; }
        let a = a + more.filter(|m| m.0 == *g).map_or(0.0, |m| m.1);
        eat(a.max(0.0), *p);
    }
    if let Some(m) = pending { eat(m.1.max(0.0), m.2); }
    t
}

/// Where a person stands, as the day's features.
fn features(w: &World, p: PersonId, sh: &Shape, l: &Larder, out: &mut Vec<f32>) {
    out.clear();
    out.resize(sh.day_len(), 0.0);
    let Some(per) = w.get_person(p) else { return };
    out[0] = 1.0;
    for k in ALL_WANTS { out[sh.want(k as usize)..sh.want(k as usize) + 2].copy_from_slice(&crate::life::want_terms(crate::life::want_now(w, p, k))); }
    out[sh.reserve()] = reserve_level(w, p, 0.0);
    out[sh.peril()] = peril_level(w, p, 0.0);
    let day = w.day();
    out[sh.child()] = (per.age_on(day) < ADULT_AGE) as u8 as f32;
    let house = &w.households[per.household.ix()];
    let present: Vec<&Person> = house.members.iter().map(|m| &w.persons[m.ix()]).filter(|m| m.present).collect();
    out[sh.child() + 1] = present.iter().filter(|m| m.age_on(day) < ADULT_AGE).count() as f32 / present.len().max(1) as f32;
    let mut t = vec![0.0f32; sh.s];
    food_terms(w, 0.0, l.fed, (day.max(0) as u32 % DAYS_PER_YEAR) as f32, &mut t);
    for q in 0..sh.s { out[sh.food_h(q)] = t[q]; }
    for k in 1..N_WANT { out[sh.store(k)] = days_level(l.store[k]); }
    for (i, g) in w.expect.value.kit.iter().enumerate() { out[sh.kit(i)] = kit_level(w, *g, house.has(*g)); }
    out[sh.regard()] = per.memory.regard;
    out[sh.trusted()] = per.memory.trusted;
}

// ------------------------------------------------------------ what things are worth

/// This person's coefficients for the day (worked out now for someone not yet reckoned today).
fn coef(w: &World, p: PersonId) -> std::borrow::Cow<'_, [f32]> {
    let v = &w.expect.value;
    match v.coef.get(p.ix()).filter(|c| v.day == w.day() && !c.is_empty()) {
        Some(c) => std::borrow::Cow::Borrowed(c.as_slice()),
        None => std::borrow::Cow::Owned(coef_of(w, p, &harmonics(w, w.day().max(0) as u32))),
    }
}

fn coef_of(w: &World, p: PersonId, harm: &[f32]) -> Vec<f32> {
    let sh = Shape::of(w);
    let v = &w.expect.value;
    let dim = sh.dim();
    let mut out = vec![0.0f32; sh.day_len()];
    // (The day of the year the coefficients are for, from its harmonics.)
    out[sh.doy()] = if harm.len() > 2 { (harm[2].atan2(harm[1]) / std::f32::consts::TAU).rem_euclid(1.0) * DAYS_PER_YEAR as f32 } else { 0.0 };
    let Some(per) = w.get_person(p).filter(|x| x.present) else { return Vec::new() };
    if v.theta.len() != v.grid.len() * N_PARTS * dim || v.grid.is_empty() { return out; }
    let wt = weights(&per.prefs);
    // Between the two discounts fitted that bracket theirs (on the log of what a day's waiting takes away).
    let z = |d: f32| (1.0 - d).max(1e-9).ln();
    let zp = z(delta(w, p));
    let mut a = vec![0.0f32; v.grid.len()];
    let zs: Vec<f32> = v.grid.iter().map(|d| z(*d)).collect();
    let (lo, hi) = (0..zs.len()).fold((0, 0), |(lo, hi), k| (if zs[k] < zs[lo] { k } else { lo }, if zs[k] > zs[hi] { k } else { hi }));
    if zp <= zs[lo] { a[lo] = 1.0; } else if zp >= zs[hi] { a[hi] = 1.0; } else {
        let below = (0..zs.len()).filter(|k| zs[*k] <= zp).max_by(|x, y| zs[*x].total_cmp(&zs[*y])).unwrap_or(lo);
        let above = (0..zs.len()).filter(|k| zs[*k] >= zp).min_by(|x, y| zs[*x].total_cmp(&zs[*y])).unwrap_or(hi);
        if below == above { a[below] = 1.0; } else { let f = (zp - zs[below]) / (zs[above] - zs[below]); a[below] = 1.0 - f; a[above] = f; }
    }
    let mut theta = vec![0.0f32; dim];
    for (k, ak) in a.iter().enumerate() {
        if *ak == 0.0 { continue; }
        for j in 0..N_PARTS {
            let x = ak * wt[j];
            if x == 0.0 { continue; }
            let src = if v.acted.len() == v.theta.len() { &v.acted } else { &v.theta };
            let row = &src[(k * N_PARTS + j) * dim..(k * N_PARTS + j + 1) * dim];
            for d in 0..dim { theta[d] += x * row[d]; }
        }
    }
    sh.fold(&theta, harm, &mut out);
    if out.iter().all(|x| x.is_finite()) { out } else { vec![0.0; sh.day_len()] }
}

/// Of `pts` points eaten into a stomach at `level`, those the body would otherwise give before the next sitting:
/// what the stomach would fall short of over as long a wait as the last since they sat to eat today (none if they
/// have not eaten today), less what it falls short of with them.
fn spared(w: &World, p: PersonId, level: f32, pts: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let Some(last) = per.mind.recent.iter().rev().find(|(x, _)| w.codex.practice(*x).yields.iter().any(|(k, y)| *k == Want::Sustenance && *y > 0.0)).map(|r| r.1) else { return 0.0 };
    let wait = w.slot.saturating_sub(last) as f32;
    let fall = w.codex.want_fall[Want::Sustenance as usize] * per.want_rate(Want::Sustenance, w.slot) * wait / SLOTS_PER_DAY as f32;
    let short = |at: f32| (fall - at).max(0.0);
    (short(level) - short(level + pts)).max(0.0)
}

/// The value of `points` more of a want to this person, from where it stands now (capped at the top), and of what
/// a body making up a loss takes up past it (`life::room`), into the body's reserve, or would have given before
/// they next eat (`spared`).
pub fn want_worth(w: &World, p: PersonId, want: Want, points: f32) -> f32 {
    if !points.is_finite() || points == 0.0 { return 0.0; }
    let sh = Shape::of(w);
    let c = coef(w, p);
    if c.len() != sh.day_len() { return 0.0; }
    let level = crate::life::want_now(w, p, want);
    let pts = points.min(100.0 - level).max(-level);
    let cw = &c[sh.want(want as usize)..sh.want(want as usize) + 2];
    let mut v = want_value(cw, level + pts) - want_value(cw, level);
    // What is eaten moves the body's standing too: past the full, what a body making up a loss takes up
    // (`life::room`) is in its reserve, and all of it, in the stomach or the body, puts off the end (`peril_level`).
    // A fall past the empty stomach is drawn from the body (`demography::body::reckon`).
    if want == Want::Sustenance {
        let body = if points < 0.0 { points - pts } else { (points - pts).max(0.0).min(crate::life::room(w, p, want)) };
        // And what the stomach would run short of before they next sit to eat, had they not eaten it, the body would
        // have given: as long a wait as their last (the slots since they last sat to eat today), at the rate the
        // want falls for them now.
        let body = body + if pts > 0.0 { spared(w, p, level, pts) } else { 0.0 };
        v += c[sh.reserve()] * (reserve_level(w, p, body) - reserve_level(w, p, 0.0));
        v += c[sh.peril()] * (peril_level(w, p, pts + body) - peril_level(w, p, 0.0));
    }
    if v.is_finite() { v } else { 0.0 }
}

/// What `qty` more of a good does to where this person stands (`qty` < 0: what giving it up costs, negative).


/// `good_worth` by a given set of the person's coefficients.
#[cfg(test)]
fn good_worth_by(w: &World, p: PersonId, c: &[f32], g: GoodId, qty: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    good_worth_in(w, c, &larder(w, per.household), g, qty)
}

/// `good_worth_by` with the house's larder worked out.
fn good_worth_in(w: &World, c: &[f32], l: &Larder, g: GoodId, qty: f32) -> f32 {
    let sh = Shape::of(w);
    if c.len() != sh.day_len() { return 0.0; }
    let hh = l.hh;
    let held = w.households[hh.ix()].has(g);
    let q = qty.max(-held);
    let mut out = 0.0f32;
    // Shared among its uses as the larder shares what is held (`uses_of`).
    for (share, ys) in uses_of(w, hh, g) { out += way_worth(w, c, l, g, &ys, share * q); }
    if let Some(i) = w.expect.value.kit.iter().position(|x| *x == g) { out += c[sh.kit(i)] * (kit_level(w, g, held + q) - kit_level(w, g, held)); }
    if out.is_finite() { out } else { 0.0 }
}

/// A good's marginal value by a set of coefficients and a larder, with `extra` more of it.
fn good_mv(w: &World, c: &[f32], l: &Larder, g: GoodId, extra: f32) -> f32 {
    let u = use_qty(w, g).max(1e-3);
    (good_worth_in(w, c, l, g, extra + u) - good_worth_in(w, c, l, g, extra)) / u
}

/// What a coin is worth to this person: the most it buys of what the house believes it can buy, at the prices it
/// has seen.
fn coin_mv(w: &World, p: PersonId, l: &Larder) -> f32 {
    let b = &w.households[l.hh.ix()].belief;
    let c = coef(w, p);
    let v = b.price.iter().filter(|(_, pr, _)| *pr > 0.0).map(|(g, pr, _)| good_mv(w, &c, l, *g, 0.0).max(0.0) / pr).fold(0.0f32, f32::max);
    if v.is_finite() { v } else { 0.0 }
}

/// A kind's marginal value to this person (utility per unit), with `extra` more of it: the slope of their value
/// where they stand. A coin: the most a coin buys of what the house believes it can buy.
pub fn mv(w: &World, p: PersonId, k: Kind, extra: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    match k {
        Kind::Want(_) => mv_in(w, p, None, k, extra),
        _ => mv_in(w, p, Some(&larder(w, per.household)), k, extra),
    }
}

/// `mv` with this person's house's larder worked out (`larder`; needed for a good or a coin).
pub fn mv_in(w: &World, p: PersonId, l: Option<&Larder>, k: Kind, extra: f32) -> f32 {
    if w.get_person(p).is_none() { return 0.0; }
    let v = match k {
        Kind::Want(want) => {
            let sh = Shape::of(w);
            let c = coef(w, p);
            if c.len() != sh.day_len() { return 0.0; }
            // A point's worth where they stand (the last point below full, at the full).
            let x = (crate::life::want_now(w, p, want) + extra).clamp(0.0, 99.0);
            let cw = &c[sh.want(want as usize)..sh.want(want as usize) + 2];
            want_value(cw, x + 1.0) - want_value(cw, x)
        }
        Kind::Good(g) => match l { Some(l) => good_mv(w, &coef(w, p), l, g, extra), None => 0.0 },
        Kind::Coin => match l { Some(l) => coin_mv(w, p, l), None => 0.0 },
    };
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// What `qty` more of a holding is worth to this person (`qty` < 0: what giving it up costs them), as their
/// household holds it now: the difference it makes to their value; never below nothing for more of a good, nor
/// above nothing for less.
pub fn worth(w: &World, p: PersonId, h: Holding, qty: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    if !qty.is_finite() || qty == 0.0 { return 0.0; }
    worth_in(w, p, &larder(w, per.household), h, qty)
}

/// `worth` with this person's house's larder worked out (`larder`).
pub fn worth_in(w: &World, p: PersonId, l: &Larder, h: Holding, qty: f32) -> f32 {
    if !qty.is_finite() || qty == 0.0 { return 0.0; }
    match h {
        Holding::Good(g) => {
            let v = good_worth_in(w, &coef(w, p), l, g, qty);
            if qty > 0.0 { v.max(0.0) } else { v.min(0.0) }
        }
        Holding::Coin => qty * coin_mv(w, p, l),
    }
}

/// Points of sustenance a unit of a good gives eaten the best way this house can.
pub fn sust_pts(w: &World, hh: HouseholdId, g: GoodId) -> f32 { house_pts(w, hh, g)[Want::Sustenance as usize] }

/// What eating `qty` of a good now, the best way their house can, would be worth to them, `had` points of
/// sustenance eaten before it (as given in the same hand: each helping more is worth what it adds).
fn eat_worth(w: &World, p: PersonId, hh: HouseholdId, g: GoodId, qty: f32, had: f32) -> f32 {
    let y = qty * sust_pts(w, hh, g);
    want_worth(w, p, Want::Sustenance, had + y) - want_worth(w, p, Want::Sustenance, had)
}

/// What `qty` of a good handed to this person is worth to them, by their own value function: kept in their house's
/// larder (`worth_in`, the larder `l` as it now stands); or, when that larder holds no food, the better of that and
/// eating it now as their body would take it (`eat_worth`: a starving body's reserve and peril with it), `had`
/// points of sustenance already handed them in the same hand. A house with food eats from it before it eats a
/// gift, so there the gift's worth is what it adds to the larder. (What a person's own house holds is not valued
/// so: eating it is weighed against keeping it, `plan::score_cand`.)
pub fn gift_worth(w: &World, p: PersonId, l: &Larder, g: GoodId, qty: f32, had: f32) -> f32 {
    let keep = worth_in(w, p, l, Holding::Good(g), qty);
    if crate::life::larder_days(w, l.hh) > 0.0 { return keep; }
    keep.max(eat_worth(w, p, l.hh, g, qty, had))
}

/// What giving up `qty` of a holding costs this person (positive).
pub fn cost(w: &World, p: PersonId, h: Holding, qty: f32) -> f32 { -worth(w, p, h, -qty.max(0.0)) }

/// `cost` with this person's house's larder worked out.
pub fn cost_in(w: &World, p: PersonId, l: &Larder, h: Holding, qty: f32) -> f32 { -worth_in(w, p, l, h, -qty.max(0.0)) }

/// The size of the value function: its features (with the food term's harmonics) and of them, the kits.
pub fn value_size(w: &World) -> (usize, usize) { let sh = Shape::of(w); (sh.dim(), sh.kit) }

/// What a person's regard and the trust put in them are worth to them now, a unit of each (`standing_worth`).
pub fn standing_coefs(w: &World, p: PersonId) -> (f32, f32) {
    let sh = Shape::of(w);
    let c = coef(w, p);
    (c.get(sh.regard()).copied().unwrap_or(0.0), c.get(sh.trusted()).copied().unwrap_or(0.0))
}

/// What a change in how a person stands in their circle - their regard there by `dr`, the trust put in them by
/// `dt` - is worth to them now.
pub fn standing_worth(w: &World, p: PersonId, dr: f32, dt: f32) -> f32 {
    let sh = Shape::of(w);
    let c = coef(w, p);
    let v = c.get(sh.regard()).copied().unwrap_or(0.0) * dr + c.get(sh.trusted()).copied().unwrap_or(0.0) * dt;
    if v.is_finite() { v } else { 0.0 }
}

/// How a person looks to a day ahead: their coefficients for that day of the year, and what waiting till then
/// takes away at their own discount.
pub struct Outlook { c: Vec<f32>, pub disc: f32 }

pub fn outlook(w: &World, p: PersonId, day: i32) -> Outlook {
    let wait = (day - w.day()).max(0);
    let v = &w.expect.value;
    let kept = if v.day == w.day() { v.due_days.iter().position(|d| *d == day).and_then(|k| v.due_coefs.get(k)?.get(p.ix())).filter(|c| !c.is_empty()) } else { None };
    let c = match kept { Some(c) => c.clone(), None => coef_of(w, p, &harmonics(w, day.max(0) as u32)) };
    Outlook { c, disc: delta(w, p).powi(wait) }
}

/// What `qty` of a good coming to the house (below nothing: going from it) on the outlook's day is worth now, the
/// larder as it stands: never below nothing for more, nor above nothing for less.
pub fn worth_on(w: &World, o: &Outlook, l: &Larder, g: GoodId, qty: f32) -> f32 {
    if !qty.is_finite() || qty == 0.0 { return 0.0; }
    let v = o.disc * good_worth_in(w, &o.c, l, g, qty);
    if qty > 0.0 { v.max(0.0) } else { v.min(0.0) }
}

// ------------------------------------------------------------ looking ahead

/// Called by the engine as each step begins: in the world itself, the imagined year and a first look before the
/// first day, then a look every `cadence_days` at a day's start; and everyone's coefficients for the day.
pub fn on_step(w: &mut World) {
    let cfg = w.settings.foresight;
    if !w.is_fork() && cfg.futures > 0 {
        if w.expect.looks == 0 {
            imagine_year(w);
            look(w);
        } else if w.day() - w.expect.last_day >= cfg.cadence_days.max(1) as i32 && w.slot_of_day() == look_slot(w) {
            look(w);
        }
    }
    if w.slot_of_day() == 0 || w.expect.value.day != w.day() || w.expect.value.coef.len() < w.persons.len() { morning(w); }
}

/// The slot of a day a look falls at (any hour alike, so that the values are fitted to where people stand at every
/// hour of the day).
fn look_slot(w: &World) -> u32 { Rng::event(w.seed, w.day().max(0) as u32 * SLOTS_PER_DAY, key("look"), &0u32).index(SLOTS_PER_DAY as usize) as u32 }

/// Everyone's coefficients for the day, and what a unit of each good gives of each want used the best way known.
/// (Someone come into the world since is reckoned then.)
pub fn morning(w: &mut World) {
    ensure_layout(w);
    let harm = harmonics(w, w.day().max(0) as u32);
    let fresh = w.expect.value.day != w.day() || w.slot_of_day() == 0;
    if fresh {
        let (pts, ways) = want_points(w);
        w.expect.value.pts = pts;
        w.expect.value.ways = ways;
        w.expect.value.need = (0..w.codex.goods.len()).map(|g| need_rate(w, GoodId(g as u16), 0)).collect();
        w.expect.value.coef.clear();
        w.expect.value.due_days = vec![crate::agree::next_season(w)];
        w.expect.value.due_coefs = vec![Vec::new(); w.expect.value.due_days.len()];
    }
    let from = w.expect.value.coef.len();
    let more: Vec<Vec<f32>> = (from..w.persons.len()).map(|i| coef_of(w, PersonId(i as u32), &harm)).collect();
    w.expect.value.coef.extend(more);
    let n = w.expect.value.due_days.len();
    w.expect.value.due_coefs.resize(n, Vec::new());
    for k in 0..n {
        let due = harmonics(w, w.expect.value.due_days[k].max(0) as u32);
        let from = w.expect.value.due_coefs[k].len();
        let more: Vec<Vec<f32>> = (from..w.persons.len()).map(|i| coef_of(w, PersonId(i as u32), &due)).collect();
        w.expect.value.due_coefs[k].extend(more);
    }
    w.expect.value.day = w.day();
}

/// The ways a house can put each good to use itself, and the points of each want a unit gives the best of them (by
/// good, then want): eaten or used as it is at home or anywhere, or, for food, first made at home into something
/// that is eaten (a grain baked into loaves), the chief input of a recipe counting for what the recipe makes of it.
/// (A raw good is not counted toward the other wants through what it could be made into: counted so, a food that
/// can be made into a festive drink was worth more to a house as a store of company than as a meal, and the hungry
/// kept it uneaten - design notes, section 21. What is made counts toward those wants once it is made.)
fn want_points(w: &World) -> (Vec<f32>, Vec<Vec<Way>>) {
    let c = &w.codex;
    let mut ways: Vec<Vec<Way>> = vec![Vec::new(); c.goods.len()];
    let service = |g: &GoodId| c.good(*g).class == GoodClass::Service;
    let chief = |inputs: &[(GoodId, f32)]| inputs.iter().max_by(|a, b| (a.1 * c.good(a.0).base_price).total_cmp(&(b.1 * c.good(b.0).base_price))).copied();
    // Kept unless a way already there needs no more and gives as much.
    fn add(v: &mut Vec<Way>, x: Way) -> bool {
        let covers = |a: &Way, b: &Way| a.via == b.via && b.yields.iter().all(|(k, y)| a.y(*k as usize) >= *y) && a.kit.iter().all(|t| b.kit.contains(t)) && a.with.iter().all(|t| b.with.contains(t));
        if x.yields.is_empty() || v.iter().any(|a| covers(a, &x)) { return false; }
        v.retain(|a| !covers(&x, a));
        v.push(x);
        true
    }
    for pr in c.practices.iter().filter(|x| c.practice_known(x.id) && matches!(x.venue, Venue::Home | Venue::Anywhere) && !x.inputs.iter().any(|(g, _)| service(g))) {
        let Some((g, q)) = chief(&pr.inputs) else { continue };
        let with: Vec<GoodId> = pr.inputs.iter().map(|x| x.0).filter(|x| *x != g).collect();
        let yields: Vec<(u8, f32)> = pr.yields.iter().filter(|x| x.1 > 0.0).map(|(k, y)| (*k as u8, y / q.max(1e-3))).collect();
        add(&mut ways[g.ix()], Way { yields, kit: pr.kit.clone(), with, via: via_practice(pr.id) });
    }
    // Food through the recipes a house can work at home, as far as they chain (each pass one link more; no chain
    // is longer than there are goods).
    for _ in 0..c.goods.len() {
        let mut changed = false;
        for r in c.recipes.iter().filter(|r| r.site.is_none() && c.recipe_known(r.id) && !r.inputs.iter().any(|(g, _)| service(g))) {
            let Some((g, q)) = chief(&r.inputs) else { continue };
            for (o, n) in &r.outputs {
                if *o == g { continue; }
                for x in ways[o.ix()].clone() {
                    let mut kit: Vec<GoodId> = r.tools.iter().map(|t| t.0).collect();
                    for t in &x.kit { if !kit.contains(t) { kit.push(*t); } }
                    let mut with: Vec<GoodId> = r.inputs.iter().map(|t| t.0).filter(|t| *t != g).collect();
                    for t in &x.with { if !with.contains(t) && *t != g { with.push(*t); } }
                    let yields: Vec<(u8, f32)> = x.yields.iter().filter(|(k, _)| *k == Want::Sustenance as u8).map(|(k, y)| (*k, n * y / q.max(1e-3))).collect();
                    if yields.is_empty() { continue; }
                    changed |= add(&mut ways[g.ix()], Way { yields, kit, with, via: via_recipe(r.id) });
                }
            }
        }
        if !changed { break; }
    }
    let mut pts = vec![0.0f32; c.goods.len() * N_WANT];
    for (g, v) in ways.iter().enumerate() { for x in v { for (k, y) in &x.yields { let o = &mut pts[g * N_WANT + *k as usize]; *o = o.max(*y); } } }
    (pts, ways)
}

/// The value function's layout, set once: the goods that are kit or tools (in the codex, known yet or not, and not
/// themselves used up as the chief good of some practice), and the discounts it is fitted at (spanning the town's
/// patience as it is founded).
fn ensure_layout(w: &mut World) {
    if !w.expect.value.grid.is_empty() { return; }
    let c = &w.codex;
    let mut chief = vec![false; c.goods.len()];
    let mut kit = vec![false; c.goods.len()];
    for pr in &c.practices {
        if let Some(g) = crate::life::principal(w, pr) { chief[g.ix()] = true; }
        for g in &pr.kit { kit[g.ix()] = true; }
    }
    for r in &c.recipes { for (g, _) in &r.tools { kit[g.ix()] = true; } }
    let mut pat: Vec<f32> = w.persons.iter().filter(|p| p.present).map(|p| p.prefs[Pref::Patience]).collect();
    pat.sort_by(|a, b| a.total_cmp(b));
    let n = w.settings.foresight.patience_grid.max(1) as usize;
    let grid: Vec<f32> = if pat.is_empty() { vec![discount_of(0.5)] } else { (0..n).map(|k| discount_of(pat[(((k as f32 + 0.5) / n as f32) * pat.len() as f32) as usize % pat.len()])).collect() };
    let v = &mut w.expect.value;
    v.kit = (0..c.goods.len()).filter(|g| kit[*g] && !chief[*g] && c.goods[*g].class != GoodClass::Service).map(|g| GoodId(g as u16)).collect();
    v.grid = grid;
    let dim = Shape::of(w).dim();
    let v = &mut w.expect.value;
    let k = v.grid.len();
    v.dim = dim as u32;
    v.n = 0.0;
    v.c = vec![0.0; dim * dim];
    v.e = vec![0.0; dim * dim];
    v.f = vec![0.0; dim * dim];
    v.b = vec![0.0; k * N_PARTS * dim];
    v.d = vec![0.0; k * N_PARTS * dim];
    v.rr = vec![0.0; k * N_PARTS];
    v.cz = vec![0.0; dim * dim];
    v.ez = vec![0.0; dim * dim];
    v.bz = vec![0.0; k * N_PARTS * dim];
    v.zz = vec![0.0; dim];
    v.theta = vec![0.0; k * N_PARTS * dim];
    v.acted = Vec::new();
    v.acted_n = 0.0;
}

/// A future being watched: where each person stood as it began, what came to them since (discounted at each
/// discount fitted at), and whether they died; and what each house went through.
struct Window {
    start: Vec<Vec<f32>>,
    /// Each person's instruments: the features chance moved as the future began, by how far it moved them (what
    /// else moves them goes with much else that tells for how a house fares); the others as they stand.
    z: Vec<Vec<f32>>,
    doy: u32,
    r: Vec<f64>,
    died: Vec<Option<f32>>,
    gone: Vec<bool>,
    hours: u32,
    used: Vec<Vec<f32>>,
    held_days: Vec<Vec<u32>>,
    price: Vec<f64>,
    days: u32,
    slots: u32,
    /// The promises the future had seen kept (in part, by the share) and fall due as it began (`agree::AgreeState`).
    promised: (f64, f64, f64),
    deeds: (f64, f64),
}

impl Window {
    fn open(f: &World) -> Window {
        let sh = Shape::of(f);
        let n = f.persons.len();
        let start = all_features(f, &sh);
        let k = f.expect.value.grid.len();
        Window {
            z: start.clone(), start, doy: f.day().max(0) as u32 % DAYS_PER_YEAR, r: vec![0.0; n * k * N_PARTS], died: vec![None; n], gone: vec![false; n], hours: 0,
            used: f.households.iter().map(|h| h.used.clone()).collect(), held_days: f.households.iter().map(|h| vec![0; h.stock.len()]).collect(),
            price: vec![0.0; f.codex.goods.len()], days: 0, slots: 0, promised: (f.agree.fut_kept, f.agree.fut_due, f.agree.fut_gave), deeds: f.agree.fut_value,
        }
    }
    /// A future begun by chance moving some wants and holdings (`explore`), its instruments those moves.
    fn explored(f: &mut World) -> Window {
        let sh = Shape::of(f);
        let before = all_features(f, &sh);
        explore(f);
        let mut win = Window::open(f);
        for (z, b) in win.z.iter_mut().zip(before) {
            for i in 0..z.len() { if sh.explored(i) { z[i] -= b.get(i).copied().unwrap_or(z[i]); } }
        }
        win
    }
    /// An hour of the future has passed: each person's parts over it, discounted to its start.
    fn hour(&mut self, f: &World) {
        let t = self.hours as f32 / 24.0;
        let k = f.expect.value.grid.len();
        for i in 0..self.start.len() {
            if self.start[i].is_empty() || self.gone[i] || self.died[i].is_some() { continue; }
            let per = &f.persons[i];
            if !per.alive { self.died[i] = Some(t); continue; }
            if !per.present { self.gone[i] = true; continue; }
            let parts = crate::life::parts_now(f, PersonId(i as u32));
            for (kk, d) in f.expect.value.grid.iter().enumerate() {
                let disc = d.powf(t) as f64 / 24.0;
                let base = (i * k + kk) * N_PARTS;
                for j in 0..N_PARTS { self.r[base + j] += disc * parts[j] as f64; }
            }
        }
        self.hours += 1;
    }
    /// A slot of the future has passed.
    fn tick(&mut self, f: &World) {
        self.slots += 1;
        if self.slots % SLOTS_PER_HOUR == 0 { self.hour(f); }
        if self.slots % SLOTS_PER_DAY == 0 { self.day(f); }
    }
    /// A day of the future has passed: what each house held, and the prices.
    fn day(&mut self, f: &World) {
        for (h, v) in f.households.iter().zip(self.held_days.iter_mut()) { for (g, x) in h.stock.iter().enumerate() { if *x > 0.0 { if let Some(b) = v.get_mut(g) { *b += 1; } } } }
        for g in 0..self.price.len().min(f.stats.price.len()) { self.price[g] += f.stats.price[g] as f64; }
        self.days += 1;
    }
}

/// Everyone's day features as they stand (nothing for the absent).
fn all_features(f: &World, sh: &Shape) -> Vec<Vec<f32>> {
    let mut x = Vec::new();
    let mut larders: Vec<Option<Larder>> = (0..f.households.len()).map(|_| None).collect();
    (0..f.persons.len()).map(|i| {
        let per = &f.persons[i];
        if !per.present { return Vec::new(); }
        let l = larders[per.household.ix()].get_or_insert_with(|| larder(f, per.household));
        features(f, PersonId(i as u32), sh, l, &mut x);
        x.clone()
    }).collect()
}

/// What a future showed, folded into the value function's statistics (older ones counting for less).
fn fold_in(w: &mut World, win: &Window, f: &World) {
    let sh = Shape::of(w);
    let dim = sh.dim();
    let cfg = w.settings.foresight;
    let grid = w.expect.value.grid.clone();
    let k = grid.len();
    let keep = (1.0 - cfg.cadence_days.max(1) as f64 / cfg.memory_days.max(1) as f64).clamp(0.0, 1.0);
    let v = &mut w.expect.value;
    if v.c.len() != dim * dim { return; }
    if v.cz.len() != dim * dim {
        let k = v.grid.len();
        (v.cz, v.ez, v.bz, v.zz) = (vec![0.0; dim * dim], vec![0.0; dim * dim], vec![0.0; k * N_PARTS * dim], vec![0.0; dim]);
    }
    v.n *= keep;
    for x in v.c.iter_mut().chain(v.e.iter_mut()).chain(v.f.iter_mut()).chain(v.b.iter_mut()).chain(v.d.iter_mut()).chain(v.rr.iter_mut())
        .chain(v.cz.iter_mut()).chain(v.ez.iter_mut()).chain(v.bz.iter_mut()).chain(v.zz.iter_mut()) { *x *= keep; }
    // How often promises falling due in the future were kept: what anyone expects of a promise they know nothing
    // more of (`agree::prior`).
    let pr = &mut w.expect.promises;
    pr.0 = keep * pr.0 + (f.agree.fut_kept - win.promised.0);
    pr.1 = keep * pr.1 + (f.agree.fut_due - win.promised.1);
    pr.2 = keep * pr.2 + (f.agree.fut_gave - win.promised.2);
    w.expect.deeds.0 = keep * w.expect.deeds.0 + (f.agree.fut_value.0 - win.deeds.0);
    w.expect.deeds.1 = keep * w.expect.deeds.1 + (f.agree.fut_value.1 - win.deeds.1);
    let v = &mut w.expect.value;
    let (h0, h1) = (harmonics(f, win.doy), harmonics(f, f.day().max(0) as u32));
    let (mut x0, mut x1, mut base, mut z) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..win.start.len() {
        if win.start[i].is_empty() || win.gone[i] { continue; }
        sh.full(&win.start[i], &h0, &mut x0);
        sh.full(&win.z[i], &h0, &mut z);
        let mut r: Vec<f64> = win.r[i * k * N_PARTS..(i + 1) * k * N_PARTS].to_vec();
        match win.died[i] {
            // Dead: every part at its least from then on, for ever.
            Some(t) => {
                x1.clear();
                x1.resize(dim, 0.0);
                for (kk, d) in grid.iter().enumerate() { let tail = -(d.powf(t) as f64) / (1.0 - *d as f64).max(1e-9); for j in 0..N_PARTS { r[kk * N_PARTS + j] += tail; } }
            }
            None => { let p = PersonId(i as u32); features(f, p, &sh, &larder(f, f.persons[i].household), &mut base); sh.full(&base, &h1, &mut x1); }
        }
        let nz: Vec<usize> = (0..dim).filter(|a| x0[*a] != 0.0).collect();
        let nz1: Vec<usize> = (0..dim).filter(|a| x1[*a] != 0.0).collect();
        v.n += 1.0;
        for &a in &nz {
            let xa = x0[a] as f64;
            for &bb in &nz { v.c[a * dim + bb] += xa * x0[bb] as f64; }
            for &bb in &nz1 { v.e[a * dim + bb] += xa * x1[bb] as f64; }
            for q in 0..k * N_PARTS { v.b[q * dim + a] += xa * r[q]; }
        }
        for &a in &nz1 {
            let xa = x1[a] as f64;
            for &bb in &nz1 { v.f[a * dim + bb] += xa * x1[bb] as f64; }
            for q in 0..k * N_PARTS { v.d[q * dim + a] += xa * r[q]; }
        }
        for q in 0..k * N_PARTS { v.rr[q] += r[q] * r[q]; }
        for a in (0..dim).filter(|a| z[*a] != 0.0) {
            let za = z[a] as f64;
            v.zz[a] += za * za;
            for &bb in &nz { v.cz[a * dim + bb] += za * x0[bb] as f64; }
            for &bb in &nz1 { v.ez[a * dim + bb] += za * x1[bb] as f64; }
            for q in 0..k * N_PARTS { v.bz[q * dim + a] += za * r[q]; }
        }
    }
}

/// The coefficients: for each discount and part, those that make the value of where each stood equal what came to
/// them and the value of where they came to, over everything seen (`(C + l I - g E) theta = B`, g the discount
/// over a future's days), pulled toward nothing by `l` as far as the data bear out: the ridge that would best
/// predict an observation left out of the fit (generalized cross-validation, Golub, Heath and Wahba 1979) of the
/// values those coefficients stood at before. Then what people act on (`Value::acted`): while warming up, the fit
/// itself; after, the fits averaged (Polyak-Ruppert averaging of a stochastic approximation), the older counting
/// for less at the statistics' own rate, so that one month's futures move it only by their share.
fn refit(w: &mut World, average: bool) {
    let sh = Shape::of(w);
    let dim = sh.dim();
    let days = w.settings.foresight.horizon_days.max(1) as f64;
    let v = &mut w.expect.value;
    if v.c.len() != dim * dim || v.cz.len() != dim * dim || v.n < 2.0 { return; }
    let Some((eig, q)) = eigen(&v.c, dim) else { return };
    let sign = sh.signs();
    let k = v.grid.len();
    let n = v.n;
    let mut theta = v.theta.clone();
    for kk in 0..k {
        let g = (v.grid[kk] as f64).powf(days);
        for j in 0..N_PARTS {
            let col = kk * N_PARTS + j;
            let old: Vec<f64> = v.theta[col * dim..(col + 1) * dim].iter().map(|x| *x as f64).collect();
            // What the old values make of the targets: sum of features by target, sum of squared targets.
            let xy: Vec<f64> = (0..dim).map(|a| v.b[col * dim + a] + g * (0..dim).map(|bb| v.e[a * dim + bb] * old[bb]).sum::<f64>()).collect();
            let fo: Vec<f64> = (0..dim).map(|a| (0..dim).map(|bb| v.f[a * dim + bb] * old[bb]).sum::<f64>()).collect();
            let yy = v.rr[col] + 2.0 * g * (0..dim).map(|a| old[a] * v.d[col * dim + a]).sum::<f64>() + g * g * (0..dim).map(|a| old[a] * fo[a]).sum::<f64>();
            let z: Vec<f64> = (0..dim).map(|i| (0..dim).map(|a| q[a * dim + i] * xy[a]).sum()).collect();
            let gcv = |l: f64| {
                let (mut fit, mut df) = (0.0, 0.0);
                for i in 0..dim { let e = eig[i].max(0.0); fit += z[i] * z[i] * (2.0 / (e + l) - e / ((e + l) * (e + l))); df += e / (e + l); }
                let rss = (yy - fit).max(0.0);
                let dof = (n - df).max(1e-9);
                n * rss / (dof * dof)
            };
            let top: f64 = eig.iter().sum::<f64>().max(1e-12);
            let (mut a, mut b) = ((top * 1e-12).ln(), top.ln());
            let phi = (5f64.sqrt() - 1.0) / 2.0;
            for _ in 0..60 {
                let (m1, m2) = (b - phi * (b - a), a + phi * (b - a));
                if gcv(m1.exp()) < gcv(m2.exp()) { b = m2; } else { a = m1; }
            }
            let l = (0.5 * (a + b)).exp();
            // Solved with the coefficients that come out the wrong way held at nothing, until none do (each pass
            // holds one more: at most as many passes as coefficients).
            let mut held = vec![false; dim];
            let mut done: Option<Vec<f64>> = None;
            for _ in 0..=dim {
                // Each feature's equation by its instrument, pulled toward nothing in proportion to what the
                // instrument has seen.
                let mut m: Vec<f64> = (0..dim * dim).map(|i| v.cz[i] - g * v.ez[i]).collect();
                for i in 0..dim { m[i * dim + i] += l * if v.c[i * dim + i] > 0.0 { v.zz[i] / v.c[i * dim + i] } else { 1.0 }; }
                let mut rhs: Vec<f64> = v.bz[col * dim..(col + 1) * dim].to_vec();
                for i in (0..dim).filter(|i| held[*i]) {
                    for x in 0..dim { m[i * dim + x] = 0.0; m[x * dim + i] = 0.0; }
                    m[i * dim + i] = 1.0;
                    rhs[i] = 0.0;
                }
                if !solve(&mut m, &mut rhs, dim, 1) || !rhs.iter().all(|x| x.is_finite()) { break; }
                let worst = (0..dim).filter(|i| !held[*i] && sign[*i] as f64 * rhs[*i] < 0.0).max_by(|a, b| (rhs[*a].abs()).total_cmp(&rhs[*b].abs()));
                match worst { Some(i) => held[i] = true, None => { done = Some(rhs); break; } }
            }
            if let Some(mut rhs) = done {
                sh.bound_seasons(&mut rhs);
                for d in 0..dim { theta[col * dim + d] = rhs[d] as f32; }
            }
        }
    }
    v.theta = theta;
    let keep = (1.0 - w.settings.foresight.cadence_days.max(1) as f64 / w.settings.foresight.memory_days.max(1) as f64).clamp(0.0, 1.0);
    let v = &mut w.expect.value;
    if !average || v.acted.len() != v.theta.len() { v.acted = v.theta.clone(); v.acted_n = 1.0; } else {
        let old = v.acted_n * keep;
        v.acted_n = old + 1.0;
        for (a, t) in v.acted.iter_mut().zip(&v.theta) { *a = ((old * *a as f64 + *t as f64) / v.acted_n) as f32; }
    }
}

/// The eigenvalues and eigenvectors (columns, row-major) of a symmetric matrix, by Jacobi rotations.
fn eigen(m: &[f64], n: usize) -> Option<(Vec<f64>, Vec<f64>)> {
    let mut a = m.to_vec();
    let mut v = vec![0.0f64; n * n];
    for i in 0..n { v[i * n + i] = 1.0; }
    for _ in 0..100 {
        let off: f64 = (0..n).flat_map(|i| (0..n).filter(move |j| *j != i).map(move |j| (i, j))).map(|(i, j)| a[i * n + j] * a[i * n + j]).sum();
        let scale: f64 = (0..n).map(|i| a[i * n + i] * a[i * n + i]).sum::<f64>().max(1e-300);
        if off <= 1e-24 * scale { break; }
        for p in 0..n {
            for qq in p + 1..n {
                let apq = a[p * n + qq];
                if apq.abs() <= 1e-300 { continue; }
                let theta = (a[qq * n + qq] - a[p * n + p]) / (2.0 * apq);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (akp, akq) = (a[k * n + p], a[k * n + qq]);
                    a[k * n + p] = c * akp - s * akq;
                    a[k * n + qq] = s * akp + c * akq;
                }
                for k in 0..n {
                    let (apk, aqk) = (a[p * n + k], a[qq * n + k]);
                    a[p * n + k] = c * apk - s * aqk;
                    a[qq * n + k] = s * apk + c * aqk;
                }
                for k in 0..n {
                    let (vkp, vkq) = (v[k * n + p], v[k * n + qq]);
                    v[k * n + p] = c * vkp - s * vkq;
                    v[k * n + qq] = s * vkp + c * vkq;
                }
            }
        }
    }
    let e: Vec<f64> = (0..n).map(|i| a[i * n + i]).collect();
    e.iter().all(|x| x.is_finite()).then_some((e, v))
}

/// Solve A X = B in place (A n by n, row-major; B as m columns of n, column by column) by elimination with partial
/// pivoting. False if A is singular.
fn solve(a: &mut [f64], b: &mut [f64], n: usize, m: usize) -> bool {
    for c in 0..n {
        let piv = (c..n).max_by(|x, y| a[x * n + c].abs().total_cmp(&a[y * n + c].abs())).unwrap_or(c);
        if a[piv * n + c].abs() < 1e-300 { return false; }
        if piv != c {
            for k in 0..n { a.swap(c * n + k, piv * n + k); }
            for j in 0..m { b.swap(j * n + c, j * n + piv); }
        }
        let d = a[c * n + c];
        for r in c + 1..n {
            let f = a[r * n + c] / d;
            if f == 0.0 { continue; }
            for k in c..n { a[r * n + k] -= f * a[c * n + k]; }
            for j in 0..m { b[j * n + r] -= f * b[j * n + c]; }
        }
    }
    for j in 0..m {
        for r in (0..n).rev() {
            let s: f64 = (r + 1..n).map(|k| a[r * n + k] * b[j * n + k]).sum();
            b[j * n + r] = (b[j * n + r] - s) / a[r * n + r];
        }
    }
    true
}

/// As a future begins, some households are given, or relieved of, some of a good, so that the futures show what
/// holding more or less of it does: a share of them (`probe_share`), each one good it could use, given up to
/// `probe_days` of its people's need of what the good answers (a kit: one for each of them), or relieved of up to
/// all it holds, by even chance.
fn explore(f: &mut World) {
    let cfg = f.settings.foresight;
    let kit = f.expect.value.kit.clone();
    let goods: Vec<GoodId> = (0..f.codex.goods.len()).map(|g| GoodId(g as u16)).filter(|g| kit.contains(g) || (0..N_WANT).any(|k| pts(f, *g, k) > 0.0)).collect();
    if goods.is_empty() { return; }
    for h in 0..f.households.len() {
        let hh = HouseholdId(h as u32);
        if f.households[h].members.iter().all(|m| !f.persons[m.ix()].present) { continue; }
        let mut r: Rng = f.dice(key("explore"), hh);
        if r.f32() >= cfg.probe_share { continue; }
        let g = goods[r.index(goods.len())];
        let heads = heads(f, hh);
        let a_day = (0..N_WANT).filter(|k| pts(f, g, *k) > 0.0).map(|k| f.codex.want_fall[k] / pts(f, g, k)).fold(0.0f32, f32::max) * heads;
        let most = if a_day > 0.0 { cfg.probe_days * a_day } else { use_qty(f, g) * heads };
        let (give, x) = (r.f32() < 0.5, r.f32());
        if give { crate::economy::give_stock(f, hh, g, x * most); }
        else if let Some(s) = f.households[h].stock.get_mut(g.ix()) { *s -= x * s.max(0.0); }
    }
    // And a share of people find one of their wants anywhere between empty and full.
    for i in 0..f.persons.len() {
        let p = PersonId(i as u32);
        if !f.persons[i].present { continue; }
        let mut r: Rng = f.dice(key("explore a want"), p);
        if r.f32() >= cfg.probe_share { continue; }
        let k = ALL_WANTS[r.index(N_WANT)];
        let to = 100.0 * r.f32();
        let now = crate::life::want_now(f, p, k);
        crate::life::add_want(f, p, k, to - now);
    }
    // And a share of people are remembered by one of those they are close to for a promise more, kept or broken,
    // or a gift more.
    for i in 0..f.persons.len() {
        let p = PersonId(i as u32);
        if !f.persons[i].present || f.persons[i].friends.is_empty() { continue; }
        let mut r: Rng = f.dice(key("explore standing"), p);
        if r.f32() >= cfg.probe_share { continue; }
        let o = f.persons[i].friends[r.index(f.persons[i].friends.len())].id;
        let mut d = [0.0f32; 3];
        d[r.index(3)] = crate::agree::typical(f);
        crate::agree::note(f, o, p, d[0], d[1], d[2]);
    }
}

/// The imagined year, once for each world it is imagined from: it is a matter of the world alone (it reads the world
/// and writes only what the town knows, `expect`), so a world founded alike - as tests found the same town many
/// times over - is given what was imagined for it before, and threads asking for the same world wait for the one
/// imagining it. (Kept for the run of the program, as many worlds as `REMEMBERED`.)
fn imagine_year(w: &mut World) {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    const REMEMBERED: usize = 32;
    static YEARS: OnceLock<Mutex<HashMap<(u64, u64, u32), Arc<OnceLock<ExpectState>>>>> = OnceLock::new();
    struct Hash(std::collections::hash_map::DefaultHasher);
    impl std::io::Write for Hash {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { std::hash::Hasher::write(&mut self.0, b); Ok(b.len()) }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let mut h = Hash(Default::default());
    if serde_json::to_writer(&mut h, &*w).is_err() { return warm_up(w); }
    let id = (std::hash::Hasher::finish(&h.0), w.seed, w.persons.len() as u32);
    let cell = {
        let mut years = YEARS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if years.len() >= REMEMBERED && !years.contains_key(&id) { years.retain(|_, c| c.get().is_none()); }
        years.entry(id).or_default().clone()
    };
    let known = cell.get_or_init(|| { warm_up(w); w.expect.clone() });
    w.expect = known.clone();
}

/// Before the first day: the town imagines its year - a copy of it run ahead `warmup` looks' worth of days, its
/// households now and then given or relieved of a good as a look would, each stretch of `horizon_days` taken as
/// a look and the values fitted afresh as they come, so that the imagined people learn as they go. What it showed
/// is what the town knows of its year from the start.
fn warm_up(w: &mut World) {
    ensure_layout(w);
    morning(w);
    let cfg = w.settings.foresight;
    let (h, cadence) = (cfg.horizon_days.max(1), cfg.cadence_days.max(1));
    let luck = w.seed ^ key("an imagined year");
    w.expect.uses = (0..w.codex.goods.len()).map(|g| use_qty_of(w, GoodId(g as u16))).collect();
    let mut f = crate::forecast::fork_of(w, luck);
    let start = f.day();
    let mut open: Vec<Window> = Vec::new();
    let mut opened = 0u32;
    while opened < cfg.warmup || !open.is_empty() {
        if opened < cfg.warmup && (f.day() - start) as u32 >= opened * cadence && f.slot_of_day() >= look_slot(&f) {
            open.push(Window::explored(&mut f));
            opened += 1;
        }
        crate::engine::step(&mut f);
        for x in open.iter_mut() { x.tick(&f); }
        let (done, rest): (Vec<Window>, Vec<Window>) = open.into_iter().partition(|x| x.slots >= h * SLOTS_PER_DAY);
        open = rest;
        for x in done {
            fold_in(w, &x, &f);
            fold_uses(w, &mut f);
            refit(w, false);
            f.expect.value = w.expect.value.clone();
            f.expect.promises = w.expect.promises;
            f.expect.deeds = w.expect.deeds;
            f.expect.value.day = i32::MIN;
            morning(&mut f);
            f.expect.looks += 1;
        }
    }
    w.expect.looks = f.expect.looks;
    w.expect.value.day = i32::MIN;
    morning(w);
}

/// One look ahead: a future (or `futures` of them) run from now, some households first given or relieved of a good;
/// what came to each person, and where they came to, fitted into the value function. Each house learns how fast it
/// went through each good, and the futures' prices are the expected ones.
pub fn look(w: &mut World) {
    ensure_layout(w);
    let cfg = w.settings.foresight;
    let horizon = cfg.horizon_days.max(1);
    let goods = w.codex.goods.len();
    w.expect.uses = (0..goods).map(|g| use_qty_of(w, GoodId(g as u16))).collect();
    let chronicle = std::mem::take(&mut w.chronicle);
    let history = std::mem::take(&mut w.history);
    let diaries: Vec<_> = w.persons.iter_mut().map(|p| std::mem::take(&mut p.diary)).collect();
    let nh = w.households.len();
    let mut seen_rate: Vec<Vec<(f32, u32)>> = vec![Vec::new(); nh];
    let mut price_sum = vec![0.0f64; goods];
    let mut price_n = 0u32;
    for s in 0..cfg.futures {
        let luck = w.seed ^ (w.slot as u64).wrapping_mul(0x2545_F491_4F6C_DD1D) ^ ((w.expect.looks as u64) << 32) ^ (s as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407);
        let mut f = crate::forecast::fork_of(w, luck);
        // (How fast each house goes through its goods is read before anyone is given or relieved of any.)
        let start: Vec<Vec<f32>> = f.households.iter().map(|h| h.used.clone()).collect();
        let mut win = Window::explored(&mut f);
        win.used = start;
        for _ in 0..horizon * SLOTS_PER_DAY {
            crate::engine::step(&mut f);
            win.tick(&f);
        }
        fold_in(w, &win, &f);
        fold_uses(w, &mut f);
        for g in 0..goods { price_sum[g] += win.price.get(g).copied().unwrap_or(0.0); }
        price_n += win.days;
        // How fast each house went through each good while it had any to go through (a day it held none says
        // nothing of how fast it would use one), where it held or used any.
        for h in 0..nh.min(f.households.len()) {
            let (u0, u1) = (&win.used[h], &f.households[h].used);
            let v = &mut seen_rate[h];
            v.resize(goods, (0.0, 0));
            for g in 0..goods {
                let used = u1.get(g).copied().unwrap_or(0.0) - u0.get(g).copied().unwrap_or(0.0);
                let days = win.held_days[h].get(g).copied().unwrap_or(0);
                if used > 0.0 || days > 0 { v[g].0 += used / days.max(1) as f32; v[g].1 += 1; }
            }
        }
    }
    refit(w, true);
    for (h, v) in seen_rate.into_iter().enumerate() {
        let b = &mut w.households[h].belief;
        b.rate.resize(goods, (0.0, 0));
        for (g, (sum, n)) in v.into_iter().enumerate() { if n > 0 { learn(&mut b.rate[g], sum / n as f32, cfg.window); } }
    }
    w.chronicle = chronicle;
    w.history = history;
    for (p, d) in w.persons.iter_mut().zip(diaries) { p.diary = d; }
    if price_n > 0 { w.expect.price = price_sum.iter().map(|s| (*s / price_n as f64) as f32).collect(); }
    w.expect.looks += 1;
    w.expect.last_day = w.day();
    w.expect.value.day = i32::MIN;
    morning(w);
}

/// For the `run` diagnostics: each part's value of a point of a want where this person stands (at their discount,
/// unweighed), beside what a point does to the part now, a day of it (wellbeing's own slope).
pub fn want_by_part(w: &World, p: PersonId, want: Want) -> String {
    let sh = Shape::of(w);
    let v = &w.expect.value;
    let dim = sh.dim();
    if v.theta.len() != v.grid.len() * N_PARTS * dim || v.grid.is_empty() { return String::new(); }
    let zs: Vec<f32> = v.grid.iter().map(|d| (1.0 - d).max(1e-9).ln()).collect();
    let zp = (1.0 - delta(w, p)).max(1e-9).ln();
    let k = (0..zs.len()).min_by(|a, b| (zs[*a] - zp).abs().total_cmp(&(zs[*b] - zp).abs())).unwrap_or(0);
    let harm = harmonics(w, w.day().max(0) as u32);
    let now = crate::life::part_slope(w, p, want);
    let x = crate::life::want_now(w, p, want).min(99.0);
    let wt = weights(&w.persons[p.ix()].prefs);
    (0..N_PARTS).map(|j| {
        let mut out = vec![0.0f32; sh.day_len()];
        sh.fold(&v.theta[(k * N_PARTS + j) * dim..(k * N_PARTS + j + 1) * dim], &harm, &mut out);
        let cw = &out[sh.want(want as usize)..sh.want(want as usize) + 2];
        format!("{j}: w{:.2} V {:.2e} now {:.2e}", wt[j], want_value(cw, x + 1.0) - want_value(cw, x), now[j])
    }).collect::<Vec<_>>().join("; ")
}

/// A person's value function as it stands for them today, term by term (for the `run` diagnostics).
pub fn describe(w: &World, p: PersonId) -> String {
    let sh = Shape::of(w);
    let c = coef(w, p);
    if c.len() != sh.day_len() { return "no value".into(); }
    let f = |a: usize| c[a..a + 2].iter().map(|x| format!("{x:.2}")).collect::<Vec<_>>().join("/");
    let mut s = format!("const {:.1}; wants {}; reserve {:.2} peril {:.2}; child {:.2} deps {:.2}; food {:.2}; stores {}", c[0],
        ALL_WANTS.iter().map(|k| format!("{} {}", k.name(), f(sh.want(*k as usize)))).collect::<Vec<_>>().join(" "), c[sh.reserve()], c[sh.peril()], c[sh.child()], c[sh.child() + 1],
        c[sh.food()],
        (1..N_WANT).map(|k| format!("{} {:.2}", ALL_WANTS[k].name(), c[sh.store(k)])).collect::<Vec<_>>().join(" "));
    let kit: Vec<String> = w.expect.value.kit.iter().enumerate().map(|(i, g)| format!("{} {:.2}", w.codex.good(*g).name, c[sh.kit(i)])).collect();
    s += &format!("; kit {}", kit.join(" "));
    s
}

/// A house's food as this person values it (for reports): the larder's days fed, and for each food held or
/// eaten, its sustenance a unit the best way the house can, how much it loses a day, the days of need held, and
/// what one more unit and one less are worth to them.
pub fn food_report(w: &World, p: PersonId) -> String {
    let Some(per) = w.get_person(p) else { return String::new() };
    let l = larder(w, per.household);
    let c = coef(w, p);
    let sh = Shape::of(w);
    let h = |q: usize| c.get(sh.food_h(q)).copied().unwrap_or(0.0);
    // (A day's food is worth most eaten on the day of the year where the first harmonic peaks.)
    let peak = if sh.s > 2 { (h(2).atan2(h(1)) / std::f32::consts::TAU).rem_euclid(1.0) * DAYS_PER_YEAR as f32 } else { 0.0 };
    let mut s = format!("fed {:.0} d, food coef {:.2} by season {:+.2}/{:+.2} (most on day {:.0}):", fed_days(&l.food, None), h(0), h(1), h(2), peak);
    for g in (0..w.codex.goods.len()).map(|g| GoodId(g as u16)) {
        let y = house_pts(w, l.hh, g)[Want::Sustenance as usize];
        if y <= 0.0 { continue; }
        let held = w.households[l.hh.ix()].has(g);
        let uses: String = uses_of(w, l.hh, g).iter().map(|(x, ys)| format!(" {:.2}:{}", x, (0..N_WANT).filter(|k| ys[*k] > 0.0).map(|k| format!("{:?}", ALL_WANTS[k])).collect::<Vec<_>>().join("+"))).collect();
        s += &format!(" {} {:.1}pt/u p{:.3} {:.1}d +1 {:.2e} -1 {:.2e} uses{uses};", w.codex.good(g).name, y, w.codex.good(g).perish, held * y / (w.codex.want_fall[Want::Sustenance as usize] * l.n), good_worth_in(w, &c, &l, g, 1.0), -good_worth_in(w, &c, &l, g, -1.0));
    }
    s
}

#[cfg(test)]
mod tests;
