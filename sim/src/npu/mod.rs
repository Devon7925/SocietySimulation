//! Net present utility: what anything is worth to a person, built from their own preferences and learned from
//! futures rather than set by a rule.
//!
//! A person's utility at any moment is their wellbeing (`life::wellbeing`): its parts, each weighed by their own
//! preferences. Nothing else carries worth of its own. What anything more is worth to someone is what it does for
//! that utility, now and later, discounted by their patience:
//!
//!  * **a point of a want** is worth what it adds to their parts today (`life::part_slope`, at its level) for every
//!    day it lasts: the share of a point still there a day on (`ExpectState::persist`) is measured in the futures,
//!    by giving a point and seeing what is left of it at the horizon against a copy that was not given it;
//!  * **a unit of a good** is worth the best use it will be put to - eaten or used in a practice (the points it
//!    yields, less the other things that practice uses up), made into something worth more (`Codex::recipes`: what
//!    it makes, less the other inputs and the hours), or kit that makes a practice possible - discounted to when it
//!    will be used: the unit at the margin waits behind what the house already holds, drawn down at the rate the
//!    house goes through it (measured in its own futures, `Belief::rate`), and perishes as it waits;
//!  * **a coin** is worth what it buys: the best of what the house believes it can buy, per coin, at the prices it
//!    has seen. Where there is nothing to buy, nothing.
//!
//! Each morning everyone's use-values are reckoned afresh from their state and preferences (`morning`), and every
//! decision reads them (`mv`, `worth`, `cost`): a cheap look-up. Now and then (`Foresight::cadence_days`) the world
//! is copied and run ahead (`Foresight::horizon_days`) twice with the same luck, a control and a copy in which some
//! people (`Foresight::probe_share`) are given want points; each house learns from the control how fast it went
//! through each thing (its own drawdown), and the probes show how long a point lasts. Inside a future nothing looks
//! ahead again. Everything is drawn from the world's own luck and kept in the world, so a run and a save carry on
//! alike.
use crate::codex::{GoodClass, Venue};
use crate::rng::Rng;
use crate::types::*;
use serde::{Deserialize, Serialize};

/// The compute settings of looking ahead: the only numbers valuation rests on besides the world's facts and each
/// person's preferences. They trade cost against how sharp and how current the estimates are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Foresight {
    /// Pairs of futures (control and probed) run at each look. 0: nobody looks ahead; what was learned stays.
    pub futures: u32,
    /// Days each future is run.
    pub horizon_days: u32,
    /// Days between looks.
    pub cadence_days: u32,
    /// Share of households one of whose members is given want points in a probed future.
    pub probe_share: f32,
    /// The size of a probe: a want's fall in a day, times this.
    pub probe_size: f32,
    /// Looks what is learned is averaged over (older ones count for less as newer come).
    pub window: u32,
    /// Looks run one after another before the first day, so that people know their world from the start.
    pub warmup: u32,
    /// The longest a divisible task (a stint of making or raising a roof) runs before the person chooses again:
    /// how often people reconsider, not what anything is worth.
    pub stint_slots: u32,
    /// How often a household looks again into what to buy or make (sooner once someone has shopped or made).
    pub reweigh_slots: u32,
}
impl Default for Foresight {
    fn default() -> Self { Foresight { futures: 1, horizon_days: 3, cadence_days: 2, probe_share: 0.8, probe_size: 0.5, window: 12, warmup: 4, stint_slots: 16, reweigh_slots: 8 } }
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
    /// For each want a point of which was given, what it left of every want at a future's horizon, per point (mean
    /// over probes, and how many it rests on): the diagonal is how much of the point lasted (its `horizon_days`-th
    /// root a day), the rest what it did to the others (a meal missed tells on health days later).
    pub carry: Vec<[Seen; N_WANT]>,
    /// The body's reserve (`demography::body::reserve`) as a state like a want: what a point of each want, and of
    /// the reserve itself (last), left of the reserve at the horizon (by state); and what a point of reserve left of
    /// each want.
    pub reserve: Vec<Seen>,
    pub from_reserve: Vec<Seen>,
    /// Per state (each want, then the reserve) and band of the body's wasting (`demography::body::band`, state by
    /// state): the chance of dying over the horizon a point of it took away (the day's hazard, summed over the
    /// horizon, in the control less in the probe, per point).
    pub survive: Vec<Seen>,
    /// Each person's utility a day as their futures went (`Wellbeing::total`, mean over looks, and how many it rests
    /// on): what living on is worth to them a day.
    pub fare: Vec<(f32, u32)>,
    /// Each person's want levels as their futures went, on the hour (mean over looks, and how many it rests on):
    /// where they can expect to stand when what they keep now comes to be used.
    pub level: Vec<([f32; N_WANT], u32)>,
    /// What a slot of each person's time was worth in their futures at the margin: the worth a slot of the best thing
    /// they could have done instead of what they chose, over the time they gave it (mean over looks, and how many it
    /// rests on).
    pub slot: Vec<(f32, u32)>,
    /// Within a future: each person's last choice (its worth a slot, and when), and the worth and slots so far.
    #[serde(skip)]
    pub chosen: Vec<(f32, u32, f64, u32)>,
    /// Each person's worth this morning of what a point of each want leaves at the horizon (by person).
    pub cont: Vec<[f32; N_WANT]>,
    /// Mean price of each good over the futures' days.
    pub price: Vec<f32>,
    /// `use_qty` per good, as of the last look.
    pub uses: Vec<f32>,
    /// Everyone's use-value of each good this morning (by person; empty for the absent), and the day reckoned.
    pub values: Vec<Vec<Uses>>,
    pub valued_day: i32,
    /// Everyone's ladder for each good they could win by their own hands this morning (by person; see `ladder`).
    pub ladders: Vec<Vec<(GoodId, Ladder)>>,
    /// Each household's lean stretch as it believes it this morning (by household; see `lean`).
    pub lean: Vec<Lean>,
    /// Paired goods probes: what a few more units of a good did for a house in a future, against a copy with the
    /// same luck that was not given them, per unit, less what it was reckoned worth when given (`prior_worth`): by
    /// good, and by how many days' use of it the house held (`held_band`). The realised difference is every member's
    /// utility hour by hour over the horizon (their parts, weighed by their own preferences and discounted by their
    /// own patience), the deaths it averted, and what it left at the horizon - of each want and the reserve, of every
    /// good and of coin - at its worth then (bootstrapped from the estimates of the day). Read shrunk by its noise
    /// (`probed`), as a correction to what the analytic reckoning makes of a unit.
    pub goods: Vec<Seen>,
}

/// Bands of a house's holdings of a good, by days of its use held, on a doubling scale (0 under a day, 1 under
/// three, 2 under seven...): a state description, not a weight; the last takes all beyond.
pub const HELD_BANDS: usize = 16;

/// A day's use of a good to a household: what it goes through a day, or, for what it does not use daily, the least
/// one use of it takes; None for what nothing it knows uses.
fn day_use(w: &World, hh: HouseholdId, g: GoodId) -> Option<f32> {
    let r = rate(w, hh, g);
    if r > 0.0 && r.is_finite() { return Some(r); }
    let q = use_qty(w, g);
    (q < 1e6).then_some(q)
}

/// Which band `held` units of a good are to a household (`ExpectState::goods`).
pub fn held_band(w: &World, hh: HouseholdId, g: GoodId, held: f32) -> usize {
    let Some(scale) = day_use(w, hh, g) else { return HELD_BANDS - 1 };
    let x = (1.0 + held.max(0.0) / scale.max(1e-9)).log2();
    if x.is_finite() { (x.floor() as usize).min(HELD_BANDS - 1) } else { HELD_BANDS - 1 }
}

/// What the futures' paired probes say a unit of a good is worth to a house holding `held`, beyond what the analytic
/// reckoning makes of it: the band's mean, shrunk by empirical Bayes toward nothing - by how much of the spread of
/// the good's bands' means is more than their noise (the spread of true corrections, `tau2`, against the band's own
/// noise). Where the probes cannot tell a correction from noise, none.
fn probed(w: &World, hh: HouseholdId, g: GoodId, held: f32) -> f32 {
    let Some(cells) = w.expect.goods.get(g.ix() * HELD_BANDS..(g.ix() + 1) * HELD_BANDS) else { return 0.0 };
    let noise = |c: &Seen| (c.1 - c.0 * c.0).max(0.0) / (c.2.max(2) - 1) as f32;
    let (mut sum, mut k) = (0.0f32, 0u32);
    for c in cells.iter().filter(|c| c.2 >= 2) { sum += c.0 * c.0 - noise(c); k += 1; }
    let tau2 = if k > 0 { (sum / k as f32).max(0.0) } else { 0.0 };
    let c = &cells[held_band(w, hh, g, held)];
    if c.2 < 2 || tau2 <= 0.0 { return 0.0; }
    let v = c.0 * tau2 / (tau2 + noise(c));
    if v.is_finite() { v } else { 0.0 }
}

/// What a household believes it must hold today to see its people through the lean stretch ahead: its seasonal
/// round (`codex::bands::round_with`) on what it believes each way of winning food yields on each day of the year
/// (`Belief::season_mult`), its people's need, and the hours its adults can give a day at a forager's ordinary
/// pace (`codex::bands::FORAGING_HOURS`, a fact of how people live by the land, not a choice), or what their land
/// takes where it takes more (`codex::bands::band_hours`): the least store
/// that carries it through, in points of sustenance; the good it is best kept in; and the days until the first
/// day its hours will fall short.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lean { pub store: f32, pub good: Option<GoodId>, pub points: f32, pub ahead: f32 }

/// Each household's `Lean` this morning.
fn leans(w: &World) -> Vec<Lean> {
    let c = &w.codex;
    let ways = crate::codex::bands::ways(c);
    if ways.is_empty() { return vec![Lean::default(); w.households.len()]; }
    let doy = (w.day().max(0) as u32 % DAYS_PER_YEAR) as usize;
    let need = c.want_fall[Want::Sustenance as usize];
    let day = w.day();
    let a_worker = crate::codex::bands::band_hours(c) / crate::codex::bands::WORKING_SHARE;
    (0..w.households.len()).map(|h| {
        let house = &w.households[h];
        let present: Vec<&Person> = house.members.iter().map(|m| &w.persons[m.ix()]).filter(|p| p.present).collect();
        if present.is_empty() { return Lean::default(); }
        let adults = present.iter().filter(|p| p.age_on(day) >= ADULT_AGE).count() as f32;
        let hours = a_worker * adults / present.len() as f32;
        let mults: Vec<Vec<f32>> = c.recipes.iter().map(|r| if r.site.is_some() && r.inputs.is_empty() { (0..DAYS_PER_YEAR).map(|d| house.belief.season_mult(c, r, d)).collect() } else { Vec::new() }).collect();
        let rd = crate::codex::bands::round_with(c, &ways, need, hours, &mults);
        // Where no store carries the house through on its hours (the round does not settle), there is no lean
        // stretch a store could see it through: none is believed needed beyond what the ladder makes of each day.
        if !rd.fed { return Lean::default(); }
        let k = rd.kept.get(doy).copied().flatten().map(|k| &ways[k]);
        Lean { store: rd.store.get(doy).copied().unwrap_or(0.0) * present.len() as f32, good: k.map(|k| k.eaten), points: k.map_or(0.0, |k| k.points), ahead: rd.ahead.get(doy).copied().unwrap_or(0.0) }
    }).collect()
}

/// When a good held will be used, and what it will save then, over the year ahead: the worth of a unit held on
/// each day's worth of the household's use of it, best first (see `valuations`), and the units a day it uses.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ladder { pub rate: f32, pub steps: Vec<f32> }
impl Ladder {
    /// The unit at the margin with `held` before it.
    fn at(&self, held: f32, f: f32) -> f32 {
        if self.rate <= 0.0 || self.steps.is_empty() { return 0.0; }
        let span = self.rate;
        let k = (held.max(0.0) / span) as usize;
        match self.steps.get(k) { Some(v) => *v, None => self.steps.last().copied().unwrap_or(0.0) * f.powf((held - span * self.steps.len() as f32).max(0.0) / self.rate) }
    }
    /// `q` more after `held`: the steps it spans, each at its worth.
    fn worth(&self, held: f32, q: f32, f: f32) -> f32 {
        if q <= 0.0 { return 0.0; }
        let span = self.rate.max(1e-9);
        let (mut x, mut sum) = (held.max(0.0), 0.0);
        let end = held.max(0.0) + q;
        // Past the year's steps the rest goes at the last step's worth, waiting on.
        for _ in 0..self.steps.len() + 1 {
            if x >= end - 1e-9 { break; }
            let next = ((x / span).floor() + 1.0) * span;
            let to = next.min(end);
            sum += (to - x) * self.at(x, f);
            x = to;
        }
        if x < end - 1e-9 { sum += (end - x) * self.at(x, f); }
        if sum.is_finite() { sum } else { 0.0 }
    }
}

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

/// What has been seen of something measured: the running mean and mean square over the last `window` or so, and
/// how many it rests on.
pub type Seen = (f32, f32, u32);

fn learn_seen(m: &mut Seen, x: f32, window: u32) {
    if !x.is_finite() { return; }
    m.2 = (m.2 + 1).min(window.max(1));
    m.0 += (x - m.0) / m.2 as f32;
    m.1 += (x * x - m.1) / m.2 as f32;
}

/// The mean of what was seen, shrunk toward nothing by as much as it could be noise (positive-part James-Stein:
/// a mean no bigger than its own standard error counts for nothing).
fn read_seen(m: &Seen) -> f32 {
    if m.2 < 2 { return 0.0; }
    let var = (m.1 - m.0 * m.0).max(0.0) / (m.2 - 1) as f32;
    let shrink = if m.0 * m.0 > 0.0 { (1.0 - var / (m.0 * m.0)).max(0.0) } else { 0.0 };
    m.0 * shrink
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
    pat.clamp(1e-4, 1.0 - 1e-6).powf(1.0 / DAYS_PER_YEAR as f32)
}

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

/// In a future, someone chose, and the best thing they passed over was worth `rate` a slot: the slots since their
/// last choice are priced at that.
pub fn chose(w: &mut World, p: PersonId, rate: f32) {
    let slot = w.slot;
    let n = w.persons.len();
    let c = &mut w.expect.chosen;
    if c.len() < n { c.resize(n, (0.0, u32::MAX, 0.0, 0)); }
    let e = &mut c[p.ix()];
    if e.1 != u32::MAX && slot > e.1 && e.0.is_finite() { e.2 += e.0 as f64 * (slot - e.1) as f64; e.3 += slot - e.1; }
    *e = (rate, slot, e.2, e.3);
}

/// What a slot of this person's time is worth at the margin: what their futures showed the best use they passed over
/// to be worth a slot (until one has, what an hour of their own is worth to them).
pub fn slot_worth(w: &World, p: PersonId) -> f32 {
    match w.expect.slot.get(p.ix()).filter(|x| x.1 > 0) { Some(x) => x.0.max(0.0), None => free_slot(w, p) }
}

/// What a free slot (one not spent at work or asleep) is worth to this person today: the leisure their own hours
/// give, at the margin, weighed by their preferences.
pub fn free_slot(w: &World, p: PersonId) -> f32 {
    let v = weigh(w, p, &crate::life::free_slope(w, p));
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// Present members of a household.
fn heads(w: &World, h: HouseholdId) -> f32 { w.households[h.ix()].members.iter().filter(|m| w.persons[m.ix()].present).count().max(1) as f32 }

/// A day of a household's spending per head (0 where it has spent nothing).
pub fn spend_per_head(w: &World, hh: HouseholdId) -> f32 {
    let own = w.households[hh.ix()].econ.spend_avg / heads(w, hh);
    if own > 0.0 && own.is_finite() { own } else { 0.0 }
}

/// The least of a good one use of it takes (by the known practices that use it).
pub fn use_qty(w: &World, g: GoodId) -> f32 {
    match w.expect.uses.get(g.ix()) { Some(q) => *q, None => use_qty_of(w, g) }
}
fn use_qty_of(w: &World, g: GoodId) -> f32 {
    let c = &w.codex;
    c.practices.iter().filter_map(|p| p.inputs.iter().find(|(x, _)| *x == g).map(|(_, q)| *q).or(if p.kit.contains(&g) { Some(1.0) } else { None }))
        .fold(f32::MAX, f32::min).min(1e6).max(1e-3)
}

/// The price a good is expected to sell for: the futures' mean (its going price until anyone has looked).
pub fn expected_price(w: &World, g: GoodId) -> f32 {
    w.expect.price.get(g.ix()).copied().filter(|x| *x > 0.0).unwrap_or_else(|| crate::economy::market_price(w, g))
}

// ------------------------------------------------------------ what things are worth

/// A point of a want's worth to this person, at `level`: what it adds to their parts a day while it lasts, then
/// what it leaves of every want at the horizon, at those wants' worth (`cont`, reckoned each morning). Until
/// anything is measured, only the day it is given.
fn point_at(w: &World, p: PersonId, want: Want, level: f32) -> f32 {
    let cont = match w.expect.cont.get(p.ix()).filter(|_| w.expect.valued_day == w.day() && w.expect.cont.len() == w.persons.len()) {
        Some(c) => c[want as usize],
        None => continuation(w, p)[want as usize],
    };
    let v = flow_at(w, p, want, level) + cont;
    if v.is_finite() { v } else { 0.0 }
}

/// What being alive is worth to this person against being dead, a day at a time and held as long as they look
/// ahead: the utility their futures showed them living (`ExpectState::fare`; as they fare today until measured)
/// against death's, discounted by their patience and by their chance of living on. Death's utility is the one
/// thing no future can show: it is taken as every part at its least (-1), the floor of the scale the parts are
/// measured on (design notes, section 10).
pub fn life_worth(w: &World, p: PersonId) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let h = crate::demography::death_hazard(w, p).clamp(0.0, 1.0);
    let u = match w.expect.fare.get(p.ix()).filter(|x| x.1 > 0) { Some(x) => x.0, None => per.wellbeing.total };
    let v = (1.0 + u.clamp(-1.0, 1.0)) / (1.0 - delta(w, p) * (1.0 - h)).max(1e-6);
    if v.is_finite() { v } else { 0.0 }
}

/// What a point adds to the parts over the horizon while it lasts (discounted), and to their chance of living on
/// (the deaths a point of it averted in the futures, at the worth of their life).
fn flow_at(w: &World, p: PersonId, want: Want, level: f32) -> f32 {
    let slope = weigh(w, p, &crate::life::part_slope_at(w, p, want, level));
    let h = w.settings.foresight.horizon_days.max(1);
    let rho = carried(w, want as usize, want as usize).clamp(0.0, 1.0).powf(1.0 / h as f32);
    let x = delta(w, p) * rho;
    slope * (0..h).map(|t| x.powi(t as i32)).sum::<f32>() + survived(w, p, want as usize) * life_worth(w, p)
}

/// What a point of a want is worth to this person for each slot they hold it, as they stand now: what it adds to
/// their parts that slot, and to their chance of living on (the deaths a point averted over the horizon, spread
/// over its days). What putting off something that gives it costs them, a slot at a time.
pub fn point_flow(w: &World, p: PersonId, want: Want) -> f32 {
    let level = crate::life::want_now(w, p, want);
    let h = w.settings.foresight.horizon_days.max(1) as f32;
    let v = (weigh(w, p, &crate::life::part_slope_at(w, p, want, level)) + survived(w, p, want as usize) * life_worth(w, p) / h) / SLOTS_PER_DAY as f32;
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// What anything is worth less for waiting a slot, to this person: their patience, a slot's share of it.
pub fn slot_discount(w: &World, p: PersonId) -> f32 { 1.0 - delta(w, p).powf(1.0 / SLOTS_PER_DAY as f32) }

/// The reserve has no part of its own in wellbeing: its flow is the deaths a point of it averted.
fn reserve_flow(w: &World, p: PersonId) -> f32 { survived(w, p, RESERVE) * life_worth(w, p) }

/// The index of the body's reserve among the states the futures carry (after the wants).
const RESERVE: usize = N_WANT;
const STATES: usize = N_WANT + 1;

/// The chance of dying over the horizon a point of a state was seen to take away from bodies as wasted as this
/// person's.
fn survived(w: &World, p: PersonId, i: usize) -> f32 {
    w.expect.survive.get(i * crate::demography::body::BANDS + crate::demography::body::band(w, p)).map_or(0.0, read_seen)
}

/// What a point of want `i` was seen to leave of want `j` at the horizon, per point (0 until seen); read within
/// what a point can do (a point leaves no more than a point).
fn carried(w: &World, i: usize, j: usize) -> f32 {
    let x = if j == RESERVE { w.expect.reserve.get(i).map_or(0.0, read_seen) }
        else if i == RESERVE { w.expect.from_reserve.get(j).map_or(0.0, read_seen) }
        else { w.expect.carry.get(i).map_or(0.0, |r| read_seen(&r[j])) };
    x.clamp(-1.0, 1.0)
}

/// The worth to this person of what a point of each want leaves at the horizon: the discounted sum over wants of
/// what it leaves times that want's worth, each want's worth being its flow plus its own continuation (solved).
pub fn continuation(w: &World, p: PersonId) -> [f32; N_WANT] {
    let dh = delta(w, p).powi(w.settings.foresight.horizon_days.max(1) as i32);
    let v = worths(w, p);
    let mut out = [0.0f32; N_WANT];
    for i in 0..N_WANT {
        let x: f32 = dh * (0..STATES).map(|j| carried(w, i, j) * v[j]).sum::<f32>();
        out[i] = if x.is_finite() { x } else { 0.0 };
    }
    out
}

/// What a point of the body's reserve is worth to this person: its own flow and what it leaves at the horizon.
pub fn reserve_worth(w: &World, p: PersonId) -> f32 { let v = worths(w, p)[RESERVE]; if v.is_finite() { v } else { 0.0 } }

/// What relishing `servings` more of food today is worth to this person (the pleasure of eating, `life::relish`):
/// a day's leisure, weighed by their preferences.
pub fn relish_worth(w: &World, p: PersonId, servings: f32) -> f32 {
    let v = weigh(w, p, &crate::life::relish_slope(w, p, servings));
    if v.is_finite() { v } else { 0.0 }
}

/// The worth of a point of each want and of the reserve, flow and what it leaves, solved together.
fn worths(w: &World, p: PersonId) -> Vec<f32> {
    let h = w.settings.foresight.horizon_days.max(1);
    let dh = delta(w, p).powi(h as i32);
    let mut a = [0.0f32; STATES];
    for k in ALL_WANTS { a[k as usize] = flow_at(w, p, k, crate::life::want_now(w, p, k)); }
    a[RESERVE] = reserve_flow(w, p);
    // (I - dh M) v = a over the wants and the reserve, by elimination with partial pivoting.
    let mut m = [[0.0f64; STATES + 1]; STATES];
    for i in 0..STATES { for j in 0..STATES { m[i][j] = if i == j { 1.0 } else { 0.0 } - dh as f64 * carried(w, i, j) as f64; } m[i][STATES] = a[i] as f64; }
    let mut ok = true;
    for c in 0..STATES {
        let piv = (c..STATES).max_by(|x, y| m[*x][c].abs().total_cmp(&m[*y][c].abs())).unwrap_or(c);
        m.swap(c, piv);
        if m[c][c].abs() < 1e-9 { ok = false; break; }
        for r in 0..STATES { if r != c { let f = m[r][c] / m[c][c]; for k in c..=STATES { m[r][k] -= f * m[c][k]; } } }
    }
    (0..STATES).map(|i| if ok { (m[i][STATES] / m[i][i]) as f32 } else { a[i] }).collect()
}

/// A day's sessions of a practice one person would keep to for the want it chiefly answers (that want's fall a
/// day over what a session gives it).
fn sessions_a_day(w: &World, pr: &crate::codex::Practice) -> f32 {
    pr.yields.iter().filter(|(_, y)| *y > 0.0).map(|(k, y)| w.codex.want_fall[*k as usize] / y).fold(0.0f32, f32::max)
}

/// Where a person can expect a want to stand, by their futures (where it stands now, until one has shown it).
pub fn expected_level(w: &World, p: PersonId, want: Want) -> f32 {
    match w.expect.level.get(p.ix()).filter(|x| x.1 > 0) { Some(x) => x.0[want as usize], None => crate::life::want_now(w, p, want) }
}

/// One use a person has for a good: what a unit put to it is worth to them, and how many units a day the house would
/// put to it; or, for a one-off (kit, or what goes into making kit they lack), how many units it takes, as a
/// negative number.
pub type Use = (f32, f32);
/// The uses kept for each good: the best few.
pub const USES: usize = 3;
pub type Uses = [Use; USES];

fn keep_use(uses: &mut Uses, u: Use) {
    if !(u.0 > 0.0 && u.0.is_finite() && u.1 != 0.0 && u.1.is_finite()) { return; }
    if let Some(i) = (0..USES).min_by(|a, b| uses[*a].0.total_cmp(&uses[*b].0)) { if u.0 > uses[i].0 { uses[i] = u; } }
}

/// The unit at the margin, with `held` before it: the best of its uses, each reached once what is held ahead of it
/// has gone to that use (`f` a day's discount and keeping).
fn unit_at(uses: &Uses, held: f32, f: f32) -> f32 {
    uses.iter().map(|(v, r)| if *r > 0.0 { v * f.powf(held.max(0.0) / r) } else if held < -r { *v } else { 0.0 }).fold(0.0f32, f32::max)
}

/// `q` more units after `held`, as worth: each use's own (exact) worth of them, the best.
fn units_worth(uses: &Uses, held: f32, q: f32, f: f32) -> f32 {
    let held = held.max(0.0);
    uses.iter().map(|(v, r)| if *r > 0.0 {
        let l = -f.max(1e-9).ln() / r;
        let at = v * f.powf(held / r);
        if l < 1e-9 { at * q } else { at * (1.0 - (-l * q).exp()) / l }
    } else { v * (-r - held).clamp(0.0, q) }).fold(0.0f32, f32::max)
}

/// A day's discount and keeping of a good, for this person.
fn keeps(w: &World, p: PersonId, g: GoodId) -> f32 { (delta(w, p) * (1.0 - w.codex.good(g).perish).clamp(0.0, 1.0)).max(1e-9) }

/// This person's uses for each good, as things stand (see the module comment), by the practices and recipes they
/// know, reckoned over the goods until they settle. What a use takes besides the good is charged at its worth at
/// the margin or what it would take to win another from the land, whichever is less; what a recipe makes counts
/// at its worth as the house holds it (a second pot is worth nothing to a house with one). How fast the house
/// would put a good to each use is what its members' ways need, scaled to what its futures showed it going through.
pub fn use_values(w: &World, p: PersonId) -> Vec<Uses> { valuations(w, p).0 }

/// `use_values`, and the ladder of each good the house could win by its own hands (`Ladder`).
fn valuations(w: &World, p: PersonId) -> (Vec<Uses>, Vec<(GoodId, Ladder)>) {
    let c = &w.codex;
    let n = c.goods.len();
    let mut u = vec![[(0.0f32, 0.0f32); USES]; n];
    let Some(per) = w.get_person(p).filter(|x| x.present) else { return (u, Vec::new()) };
    let hh = per.household;
    let house = &w.households[hh.ix()];
    let heads = heads(w, hh);
    // What is kept is used later, when they stand where their futures showed them standing (as they stand now,
    // until a future has shown it).
    let points: Vec<f32> = ALL_WANTS.iter().map(|k| point_at(w, p, *k, expected_level(w, p, *k))).collect();
    let hour = slot_worth(w, p) * SLOTS_PER_HOUR as f32;
    // What a session gives, less the time it takes (at what a slot of theirs is worth): a good is worth what using it
    // adds over the hours using it takes, as a good made is worth what it adds over the hours making it takes.
    let session = |pr: &crate::codex::Practice| -> f32 { pr.yields.iter().map(|(k, y)| y * points[*k as usize]).sum::<f32>() - pr.slots as f32 * hour / SLOTS_PER_HOUR as f32 };
    let d = delta(w, p);
    let doy = (w.day().max(0) as u32) % DAYS_PER_YEAR;
    let practices: Vec<&crate::codex::Practice> = c.practices.iter().filter(|x| c.practice_known(x.id) && !matches!(x.venue, Venue::At(_))).collect();
    let recipes: Vec<&crate::codex::Recipe> = c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.outputs.first().is_some_and(|(g, _)| c.good(*g).class != GoodClass::Service)).collect();
    let f: Vec<f32> = (0..n).map(|g| keeps(w, p, GoodId(g as u16))).collect();
    let held: Vec<f32> = (0..n).map(|g| house.has(GoodId(g as u16))).collect();
    let pace = crate::economy::produce::HOME_PACE;
    let season = |r: &crate::codex::Recipe| house.belief.season_mult(c, r, doy) * c.yield_now(r.id);
    // Hours a batch takes them at home, slowed for want of the house's tools (`economy::produce::home_rate`).
    let bare = crate::economy::produce::HOME_BARE;
    let hours_of = |r: &crate::codex::Recipe| {
        let cover = r.tools.iter().map(|(g, q)| held[g.ix()] / q.max(1e-3)).fold(1.0f32, f32::min).clamp(0.0, 1.0);
        r.labour.iter().map(|(_, h)| h).sum::<f32>() / (pace * (bare + (1.0 - bare) * cover))
    };
    // What another unit would take to come by, made or won from the land by their own hands (settled with the uses).
    let mut win = vec![f32::INFINITY; n];
    for _ in 0..n.max(1) {
        let mut next = vec![[(0.0f32, 0.0f32); USES]; n];
        let at = |g: GoodId| unit_at(&u[g.ix()], held[g.ix()], f[g.ix()]).min(win[g.ix()]);
        let mut next_win = vec![f32::INFINITY; n];
        for r in &recipes {
            let Some((o, qo)) = r.outputs.first() else { continue };
            let made = qo * season(r);
            if made <= 0.0 { continue; }
            let cost = (r.inputs.iter().map(|(g, q)| q * c.thrift(r.id, *g) * at(*g)).sum::<f32>() + hours_of(r) * hour) / made;
            if cost < next_win[o.ix()] { next_win[o.ix()] = cost; }
        }
        for pr in &practices {
            let s = session(pr);
            let inputs: f32 = pr.inputs.iter().map(|(g, q)| q * at(*g)).sum();
            let per_day = sessions_a_day(w, pr) * heads;
            if pr.kit.iter().all(|k| held[k.ix()] >= crate::life::KIT_HELD) {
                for (g, q) in &pr.inputs { keep_use(&mut next[g.ix()], ((s - (inputs - q * at(*g))) / q.max(1e-6), q * per_day)); }
            }
            // Kit: what doing it adds over the best that answers the same want without it, every day of the kit's life.
            if !pr.kit.is_empty() {
                let chief = pr.yields.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
                let alt = practices.iter().filter(|o| o.kit.is_empty() && chief.is_some_and(|k| o.yields.iter().any(|(x, y)| *x == k && *y > 0.0)))
                    .map(|o| (session(o) - o.inputs.iter().map(|(g, q)| q * at(*g)).sum::<f32>()) * sessions_a_day(w, o)).fold(0.0f32, f32::max);
                let gain = ((s - inputs) * sessions_a_day(w, pr) - alt).max(0.0);
                for k in &pr.kit {
                    let life = c.good(*k).life_days.max(1.0);
                    keep_use(&mut next[k.ix()], (gain * (1.0 - d.powf(life)) / (1.0 - d).max(1e-6), -crate::life::KIT_HELD));
                }
            }
        }
        for r in &recipes {
            let m = season(r);
            let out: f32 = r.outputs.iter().map(|(g, q)| units_worth(&u[g.ix()], held[g.ix()], q * m, f[g.ix()])).sum();
            let inputs: f32 = r.inputs.iter().map(|(g, q)| q * c.thrift(r.id, *g) * at(*g)).sum();
            let hours = hours_of(r);
            // How fast (or how much, once) the principal output is called for, carried back to each input.
            let Some((o, qo)) = r.outputs.first() else { continue };
            let lead = u[o.ix()].iter().copied().max_by(|a, b| unit_at(&[*a, (0.0, 0.0), (0.0, 0.0)], held[o.ix()], f[o.ix()]).total_cmp(&unit_at(&[*b, (0.0, 0.0), (0.0, 0.0)], held[o.ix()], f[o.ix()]))).unwrap_or((0.0, 0.0));
            for (g, q) in &r.inputs {
                let q = q * c.thrift(r.id, *g);
                let per = q / (qo * m).max(1e-6);
                let pace_of = if lead.1 > 0.0 { lead.1 * per } else { -((-lead.1 - held[o.ix()]).max(0.0) * per) };
                keep_use(&mut next[g.ix()], ((out - (inputs - q * at(*g)) - hours * hour) / q.max(1e-6), pace_of));
            }
        }
        let settled = next.iter().zip(&u).all(|(a, b)| a.iter().zip(b).all(|(x, y)| (x.0 - y.0).abs() <= 1e-6 * (x.0.abs() + y.0.abs()) + 1e-12 && x.1 == y.1))
            && next_win.iter().zip(&win).all(|(a, b)| a == b || (a - b).abs() <= 1e-6 * (a.abs() + b.abs()));
        u = next;
        win = next_win;
        if settled { break; }
    }
    // Scale each good's daily uses to what the house's futures showed it going through, where they showed it going
    // through any (a good held and left unused there says only that it was not worth using as it was valued then:
    // its uses keep the pace its ways would take, or a house that once let a good lie would never value it again).
    for (g, uses) in u.iter_mut().enumerate() {
        let Some(m) = house.belief.rate.get(g).filter(|x| x.1 > 0 && x.0 > 0.0).map(|x| x.0) else { continue };
        let sum: f32 = uses.iter().filter(|x| x.1 > 0.0).map(|x| x.1).sum();
        if sum <= 0.0 { continue; }
        for x in uses.iter_mut().filter(|x| x.1 > 0.0) { x.1 *= m / sum; if x.1 <= 0.0 { *x = (0.0, 0.0); } }
    }
    // When what is held will be used, and what it saves then (`Ladder`). A unit held is used on some day of the year
    // ahead, and on that day it saves winning one by their own hands (at what the house believes the work yields
    // on that day of the year, `Belief::season_mult`, or by working it sooner and keeping it), or, where that would
    // cost more than the use is worth, the use itself; on the day itself, the use (nothing else is to hand for
    // today). Each unit goes to the day it saves most on, discounted by their patience and kept till then, a day's
    // use of it to a day: so a store is worth most against the house's leanest stretch, as far ahead as that is,
    // and no fixed stretch of days is laid by - only what the beliefs and the discount make worth the keeping.
    // A later day's hours are charged at what they give the person in themselves, their leisure (`free_slot`), not
    // at what the futures showed an hour of work to be worth: that worth is what the work wins, which is what is
    // being valued here, and charging it would let a store be worth whatever it costs to win, and winning worth
    // whatever a store is worth, with nothing to settle it. A day whose hours cannot all be spared for winning food
    // is the lean stretch, valued below on its own.
    // What goes into making it is charged the same way: each input at the least of what it is worth held now and
    // what winning it again on a later day would take (its own inputs so charged in turn).
    let later_hour = free_slot(w, p) * SLOTS_PER_HOUR as f32;
    let year = DAYS_PER_YEAR as usize;
    let unit_cost = |r: &crate::codex::Recipe, lc: &[f32]| -> Option<(GoodId, f32)> {
        let (o, qo) = *r.outputs.first()?;
        let y = qo * c.yield_now(r.id);
        let inputs: f32 = r.inputs.iter().map(|(g, q)| q * c.thrift(r.id, *g) * lc[g.ix()]).sum();
        (y > 0.0).then(|| (o, (inputs + hours_of(r) * later_hour) / y))
    };
    let mut later: Vec<f32> = (0..n).map(|g| unit_at(&u[g], held[g], f[g]).min(win[g])).collect();
    for _ in 0..n.max(1) {
        let mut changed = false;
        for r in &recipes {
            if let Some((o, x)) = unit_cost(r, &later) { if x < later[o.ix()] { later[o.ix()] = x; changed = true; } }
        }
        if !changed { break; }
    }
    let base: Vec<(GoodId, f32, RecipeId)> = recipes.iter().filter_map(|r| unit_cost(r, &later).map(|(o, x)| (o, x, r.id))).collect();
    let mut ladders = Vec::new();
    for g in 0..n {
        // Each daily use at its own worth and pace: a unit goes to the use and the day it saves most on, so a use
        // worth much but taking little (a few units a day) lifts only those few.
        let uses: Vec<(f32, f32)> = u[g].iter().filter(|x| x.1 > 0.0 && x.0 > 0.0).copied().collect();
        let rate: f32 = uses.iter().map(|x| x.1).sum();
        let makes: Vec<&(GoodId, f32, RecipeId)> = base.iter().filter(|b| b.0.ix() == g).collect();
        if rate <= 0.0 || makes.is_empty() { continue; }
        let keep = (1.0 - c.goods[g].perish).clamp(1e-6, 1.0);
        // (worth, units)
        let mut e: Vec<(f32, f32)> = Vec::with_capacity(year * uses.len() + 1);
        e.extend(uses.iter().copied());
        let (mut cheapest, mut disc, mut fk) = (f32::INFINITY, 1.0f32, 1.0f32);
        for t in 1..year {
            disc *= d;
            fk *= f[g];
            let day = (doy + t as u32) % DAYS_PER_YEAR;
            let cost = makes.iter().map(|b| { let m = house.belief.season_mult(c, c.recipe(b.2), day); if m > 0.0 { b.1 / m } else { f32::INFINITY } }).fold(f32::INFINITY, f32::min);
            cheapest = (cheapest / keep).min(cost * disc);
            // A unit held now comes to `keep^t` of one by then; one won later need only be kept from then.
            for (v, r) in &uses { e.push(((v * fk).min(cheapest * keep.powi(t as i32)), *r)); }
        }
        // What the house must hold now to come through its lean stretch (`Lean`): those units cannot wait to be won
        // later, its hours being too few then; each is worth its chief use when the stretch comes.
        if let Some(l) = w.expect.lean.get(hh.ix()).filter(|l| l.good == Some(GoodId(g as u16)) && l.store > 0.0 && l.points > 0.0) {
            let chief = uses.iter().copied().fold((0.0f32, 0.0f32), |a, x| if x.1 > a.1 { x } else { a });
            e.push((chief.0 * f[g].powf(l.ahead), l.store / l.points));
        }
        e.sort_by(|a, b| b.0.total_cmp(&a.0));
        // A day's use to a step, each step the mean worth of the units in it.
        let span = rate;
        let mut steps = Vec::with_capacity(year + 2);
        let (mut sum, mut fill) = (0.0f32, 0.0f32);
        for (v, mut q) in e {
            while q > 0.0 {
                let take = q.min(span - fill);
                sum += v * take;
                fill += take;
                q -= take;
                if fill >= span * (1.0 - 1e-6) { steps.push(sum / span); sum = 0.0; fill = 0.0; }
            }
        }
        if fill > 0.0 { steps.push(sum / fill); }
        ladders.push((GoodId(g as u16), Ladder { rate, steps }));
    }
    (u, ladders)
}

/// A person's ladder for a good this morning, if the house could win it by its own hands (`Ladder`).
fn ladder_of(w: &World, p: PersonId, g: GoodId) -> Option<Ladder> {
    match w.expect.ladders.get(p.ix()).filter(|_| w.expect.valued_day == w.day() && w.expect.values.get(p.ix()).is_some_and(|v| !v.is_empty())) {
        Some(v) => v.iter().find(|x| x.0 == g).map(|x| x.1.clone()),
        None => valuations(w, p).1.into_iter().find(|x| x.0 == g).map(|x| x.1),
    }
}

/// The uses of a good other than its daily ones (kit, and one-off needs).
fn once(uses: &Uses) -> Uses { let mut o = *uses; for x in o.iter_mut() { if x.1 > 0.0 { *x = (0.0, 0.0); } } o }

/// Everyone's uses, reckoned for the day.
pub fn morning(w: &mut World) {
    w.expect.valued_day = w.day();
    w.expect.lean = leans(w);
    w.expect.cont = (0..w.persons.len()).map(|i| if w.persons[i].present { continuation(w, PersonId(i as u32)) } else { [0.0; N_WANT] }).collect();
    let (v, l): (Vec<Vec<Uses>>, Vec<Vec<(GoodId, Ladder)>>) = (0..w.persons.len()).map(|i| valuations(w, PersonId(i as u32))).unzip();
    w.expect.values = v;
    w.expect.ladders = l;
}

/// The rate a household goes through a good, a day: what its futures showed, or, before they have shown anything,
/// what its own ways would need of it.
pub fn rate(w: &World, hh: HouseholdId, g: GoodId) -> f32 {
    if let Some(r) = w.households[hh.ix()].belief.rate.get(g.ix()).filter(|x| x.1 > 0 && x.0 > 0.0) { return r.0; }
    need_rate(w, g, 0) * heads(w, hh)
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

/// A person's uses of a good this morning (reckoned now for someone not yet reckoned today).
fn uses_of(w: &World, p: PersonId, g: GoodId) -> Uses {
    match w.expect.values.get(p.ix()).filter(|v| w.expect.valued_day == w.day() && !v.is_empty()) {
        Some(v) => v.get(g.ix()).copied().unwrap_or_default(),
        None => use_values(w, p).get(g.ix()).copied().unwrap_or_default(),
    }
}

/// A good's best use-value to this person: a unit's worth put to its best use now.
pub fn use_value(w: &World, p: PersonId, g: GoodId) -> f32 { uses_of(w, p, g).iter().map(|x| x.0).fold(0.0, f32::max) }

/// A kind's marginal value to this person (utility per unit, discounted), with `extra` more of it. For a good: the
/// analytic reckoning (`prior_mv`) corrected by what the paired probes showed (`probed`).
pub fn mv(w: &World, p: PersonId, k: Kind, extra: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let hh = per.household;
    let v = match k {
        Kind::Want(want) => point_at(w, p, want, (crate::life::want_now(w, p, want) + extra).clamp(0.0, 100.0)),
        Kind::Good(g) => prior_mv(w, p, g, extra) + probed(w, hh, g, w.households[hh.ix()].has(g) + extra),
        Kind::Coin => {
            let b = &w.households[hh.ix()].belief;
            b.price.iter().filter(|(_, pr, _)| *pr > 0.0).map(|(g, pr, _)| mv(w, p, Kind::Good(*g), 0.0) / pr).fold(0.0f32, f32::max)
        }
    };
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// The analytic reckoning of a unit of a good at the margin, with `extra` more held (see `valuations`).
fn prior_mv(w: &World, p: PersonId, g: GoodId, extra: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let (uses, held, f) = (uses_of(w, p, g), w.households[per.household.ix()].has(g) + extra, keeps(w, p, g));
    let v = match ladder_of(w, p, g) { Some(l) => l.at(held, f).max(unit_at(&once(&uses), held, f)), None => unit_at(&uses, held, f) };
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// The analytic reckoning of `qty` more of a good (`qty` < 0: what giving it up costs), as the house holds it now.
fn prior_worth(w: &World, p: PersonId, g: GoodId, qty: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let (uses, held, f) = (uses_of(w, p, g), w.households[per.household.ix()].has(g), keeps(w, p, g));
    let lad = ladder_of(w, p, g);
    let of = |from: f32, q: f32| match &lad { Some(l) => l.worth(from, q, f).max(units_worth(&once(&uses), from, q, f)), None => units_worth(&uses, from, q, f) };
    // Giving up: the units from (held - qty) to held.
    let v = if qty > 0.0 { of(held, qty) } else { -of(held + qty, -qty) };
    if v.is_finite() { v } else { 0.0 }
}

/// What `qty` more of a holding is worth to this person (`qty` < 0: what giving it up costs them), as their
/// household holds it now: the marginal value integrated over the amount (Simpson's rule). A good: its analytic
/// reckoning, corrected over the amount by what the probes showed, and never below nothing for more of it.
pub fn worth(w: &World, p: PersonId, h: Holding, qty: f32) -> f32 {
    if !qty.is_finite() || qty == 0.0 { return 0.0; }
    if let (Holding::Good(g), Some(per)) = (h, w.get_person(p)) {
        let hh = per.household;
        let held = w.households[hh.ix()].has(g);
        let (a, m, b) = (probed(w, hh, g, held), probed(w, hh, g, held + 0.5 * qty), probed(w, hh, g, held + qty));
        let v = prior_worth(w, p, g, qty) + qty * (a + 4.0 * m + b) / 6.0;
        let v = if qty > 0.0 { v.max(0.0) } else { v.min(0.0) };
        return if v.is_finite() { v } else { 0.0 };
    }
    let k = h.kind();
    let (a, m, b) = (mv(w, p, k, 0.0), mv(w, p, k, 0.5 * qty), mv(w, p, k, qty));
    qty * (a + 4.0 * m + b) / 6.0
}

/// What giving up `qty` of a holding costs this person (positive).
pub fn cost(w: &World, p: PersonId, h: Holding, qty: f32) -> f32 { -worth(w, p, h, -qty.max(0.0)) }

/// The worth of `points` more of a want to this person, from where it stands now (capped at the top), and of what
/// a body making up a loss takes up past it (`life::room`), at what a point of the body's reserve is worth.
pub fn want_worth(w: &World, p: PersonId, want: Want, points: f32) -> f32 {
    let level = crate::life::want_now(w, p, want);
    let pts = points.min(100.0 - level).max(-level);
    let beyond = (points - pts).max(0.0).min(crate::life::room(w, p, want));
    let past = if beyond > 0.0 { beyond * reserve_worth(w, p) } else { 0.0 };
    if pts == 0.0 { return past; }
    let k = Kind::Want(want);
    let (a, m, b) = (mv(w, p, k, 0.0), mv(w, p, k, 0.5 * pts), mv(w, p, k, pts));
    pts * (a + 4.0 * m + b) / 6.0 + past
}

// ------------------------------------------------------------ looking ahead

/// Called by the engine as each step begins: everyone's use-values at each day's start (in futures too); then, in
/// the world itself, the warm-up looks before the first day and a look every `cadence_days` at a day's start.
pub fn on_step(w: &mut World) {
    let cfg = w.settings.foresight;
    if !w.is_fork() && cfg.futures > 0 {
        if w.expect.looks == 0 {
            for _ in 0..cfg.warmup.max(1) { look(w); }
        } else if w.slot_of_day() == 0 && w.day() - w.expect.last_day >= cfg.cadence_days.max(1) as i32 {
            look(w);
        }
    }
    if w.slot_of_day() == 0 || w.expect.valued_day != w.day() || w.expect.values.len() != w.persons.len() { morning(w); }
}

#[inline]
fn h01(a: u64, b: u64, c: u64) -> f32 {
    let mut r = Rng::new(a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ c.wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    r.f32()
}

/// One look ahead: a control and a probed future with the same luck. Each house learns how fast it went through
/// each good in the control (where it held or used any); each want learns how much of a point given lasts.
pub fn look(w: &mut World) {
    let cfg = w.settings.foresight;
    let horizon = cfg.horizon_days.max(1);
    let goods = w.codex.goods.len();
    w.expect.uses = (0..goods).map(|g| use_qty_of(w, GoodId(g as u16))).collect();
    w.expect.carry.resize(N_WANT, [(0.0, 0.0, 0); N_WANT]);
    w.expect.reserve.resize(STATES, (0.0, 0.0, 0));
    w.expect.from_reserve.resize(N_WANT, (0.0, 0.0, 0));
    w.expect.survive.resize(STATES * crate::demography::body::BANDS, (0.0, 0.0, 0));
    w.expect.goods.resize(goods * HELD_BANDS, (0.0, 0.0, 0));
    // What things are worth today, for the probes' reckoning of what they give (once, before the copies are made).
    if w.expect.valued_day != w.day() || w.expect.values.len() != w.persons.len() { morning(w); }
    // A house given a few units of a good in a third copy: who, what, how many, when in the first day, what it was
    // reckoned worth then (per unit), and, for each present member, their utility as the copies went (control,
    // given; summed hourly, discounted), their hazard over the horizon, and their states over the last day.
    struct GoodProbe { hh: HouseholdId, head: PersonId, g: GoodId, qty: f32, prior: f32, cell: usize, at: u32, members: Vec<PersonId>, u: Vec<(f32, f32)>, haz: Vec<(f32, f32)>, end: Vec<([f32; STATES], [f32; STATES])> }
    let mut price_sum = vec![0.0f64; goods];
    let mut price_n = 0u32;
    let chronicle = std::mem::take(&mut w.chronicle);
    let history = std::mem::take(&mut w.history);
    let diaries: Vec<_> = w.persons.iter_mut().map(|p| std::mem::take(&mut p.diary)).collect();
    let nh = w.households.len();
    let mut seen_rate: Vec<Vec<(f32, u32)>> = vec![Vec::new(); nh];
    for s in 0..cfg.futures {
        let luck = w.seed ^ (w.slot as u64).wrapping_mul(0x2545_F491_4F6C_DD1D) ^ ((w.expect.looks as u64) << 32) ^ (s as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407);
        let mut ctrl = crate::forecast::fork_of(w, luck);
        let mut prb = crate::forecast::fork_of(w, luck);
        let mut gpr = crate::forecast::fork_of(w, luck);
        let mut gp: Vec<GoodProbe> = Vec::new();
        for h in w.households.iter() {
            let key = h.id.0 as u64;
            if h01(luck, key, 5) >= cfg.probe_share { continue; }
            let members: Vec<PersonId> = h.members.iter().copied().filter(|m| w.persons[m.ix()].present).collect();
            let Some(head) = w.head_of(h.id).or(members.first().copied()) else { continue };
            let cands: Vec<GoodId> = (0..goods).map(|g| GoodId(g as u16)).filter(|g| w.codex.good(*g).class != GoodClass::Service && (h.has(*g) > 0.0 || prior_mv(w, head, *g, 0.0) > 0.0)).collect();
            if cands.is_empty() { continue; }
            let g = cands[((h01(luck, key, 6) * cands.len() as f32) as usize).min(cands.len() - 1)];
            let Some(day) = day_use(w, h.id, g) else { continue };
            let qty = cfg.probe_size * day;
            if !(qty > 0.0 && qty.is_finite()) { continue; }
            let prior = prior_worth(w, head, g, qty) / qty;
            let cell = g.ix() * HELD_BANDS + held_band(w, h.id, g, h.has(g) + 0.5 * qty);
            let at = gpr.slot + ((h01(luck, key, 7) * SLOTS_PER_DAY as f32) as u32).min(SLOTS_PER_DAY - 1);
            let n = members.len();
            gp.push(GoodProbe { hh: h.id, head, g, qty, prior, cell, at, members, u: vec![(0.0, 0.0); n], haz: vec![(0.0, 0.0); n], end: vec![([0.0; STATES], [0.0; STATES]); n] });
        }
        let start_slot = ctrl.slot;
        // A member's utility this hour as a copy goes, discounted to the look by their patience (a day's worth, an hour's share).
        let hourly = |x: &World, m: PersonId| -> f32 {
            if !x.persons.get(m.ix()).is_some_and(|q| q.present) { return 0.0; }
            let t = (x.slot - start_slot) as f32 / SLOTS_PER_DAY as f32;
            let v = delta(x, m).powf(t) * weigh(x, m, &crate::life::parts_now(x, m)) * SLOTS_PER_HOUR as f32 / SLOTS_PER_DAY as f32;
            if v.is_finite() { v } else { 0.0 }
        };
        // Who is given points of which state (a want, or the body's reserve), and when in the first day.
        let mut probes: Vec<(PersonId, usize, u32, f32)> = Vec::new();
        for h in prb.households.iter() {
            // (The most wasted of the house, so that what a point does to a wasting body is seen while there are
            // any: each band's measure is of that band alone.)
            let top = h.members.iter().filter(|m| prb.persons[m.ix()].present).map(|m| crate::demography::body::band(&prb, *m)).max().unwrap_or(0);
            let members: Vec<PersonId> = h.members.iter().copied().filter(|m| prb.persons[m.ix()].present && crate::demography::body::band(&prb, *m) == top).collect();
            let key = h.id.0 as u64;
            if members.is_empty() || h01(luck, key, 1) >= cfg.probe_share { continue; }
            let state = ((h01(luck, key, 2) * STATES as f32) as usize).min(STATES - 1);
            let who = members[((h01(luck, key, 3) * members.len() as f32) as usize).min(members.len() - 1)];
            let at = prb.slot + ((h01(luck, key, 4) * SLOTS_PER_DAY as f32) as u32).min(SLOTS_PER_DAY - 1);
            probes.push((who, state * crate::demography::body::BANDS + crate::demography::body::band(&prb, who), at, 0.0));
        }
        // Each probed person's states over the last day of the horizon, hourly, in each future (a day's mean, so
        // that where in the day's round each happens to be at the horizon does not count), and their chance of
        // dying, day by day, in each.
        let np_ = probes.len();
        let (mut last_c, mut last_p) = (vec![[0.0f32; STATES]; np_], vec![[0.0f32; STATES]; np_]);
        let (mut haz_c, mut haz_p) = (vec![0.0f32; np_], vec![0.0f32; np_]);
        let state_of = |w: &World, p: PersonId| -> [f32; STATES] {
            let mut x = [0.0f32; STATES];
            for k in ALL_WANTS { x[k as usize] = crate::life::want_now(w, p, k); }
            x[RESERVE] = crate::demography::body::reserve(w, p);
            x
        };
        let mut fare = vec![(0.0f32, 0u32); w.persons.len()];
        let start: Vec<Vec<f32>> = ctrl.households.iter().map(|h| h.used.clone()).collect();
        let mut held_days: Vec<Vec<u32>> = ctrl.households.iter().map(|h| vec![0; h.stock.len()]).collect();
        let np = w.persons.len();
        let mut lv = vec![[0.0f32; N_WANT]; np];
        let mut lv_n = vec![0u32; np];
        for day in 0..horizon {
            let last = day + 1 == horizon;
            for _ in 0..SLOTS_PER_DAY {
                crate::engine::step(&mut ctrl);
                if ctrl.slot % SLOTS_PER_HOUR == 0 {
                    for i in 0..np.min(ctrl.persons.len()) {
                        if !ctrl.persons[i].present { continue; }
                        for k in ALL_WANTS { lv[i][k as usize] += crate::life::want_now(&ctrl, PersonId(i as u32), k); }
                        lv_n[i] += 1;
                    }
                    if last { for (j, pr) in probes.iter().enumerate() { let x = state_of(&ctrl, pr.0); for k in 0..STATES { last_c[j][k] += x[k]; } } }
                    for x in gp.iter_mut() {
                        for (k, m) in x.members.iter().enumerate() {
                            x.u[k].0 += hourly(&ctrl, *m);
                            if last && ctrl.persons[m.ix()].present { let st = state_of(&ctrl, *m); for j in 0..STATES { x.end[k].0[j] += st[j]; } }
                        }
                    }
                }
            }
            for x in gp.iter_mut() { for (k, m) in x.members.iter().enumerate() { if ctrl.persons[m.ix()].present { x.haz[k].0 += crate::demography::death_hazard(&ctrl, *m); } } }
            for _ in 0..SLOTS_PER_DAY {
                for x in gp.iter() {
                    if x.at != gpr.slot { continue; }
                    let st = &mut gpr.households[x.hh.ix()].stock;
                    if st.len() <= x.g.ix() { st.resize(x.g.ix() + 1, 0.0); }
                    st[x.g.ix()] += x.qty;
                }
                crate::engine::step(&mut gpr);
                if gpr.slot % SLOTS_PER_HOUR == 0 {
                    for x in gp.iter_mut() {
                        for (k, m) in x.members.iter().enumerate() {
                            x.u[k].1 += hourly(&gpr, *m);
                            if last && gpr.persons[m.ix()].present { let st = state_of(&gpr, *m); for j in 0..STATES { x.end[k].1[j] += st[j]; } }
                        }
                    }
                }
            }
            for x in gp.iter_mut() { for (k, m) in x.members.iter().enumerate() { if gpr.persons[m.ix()].present { x.haz[k].1 += crate::demography::death_hazard(&gpr, *m); } } }
            for (j, pr) in probes.iter().enumerate() { haz_c[j] += crate::demography::death_hazard(&ctrl, pr.0); }
            for (i, f) in fare.iter_mut().enumerate().take(ctrl.persons.len()) { if ctrl.persons[i].present { f.0 += ctrl.persons[i].wellbeing.total; f.1 += 1; } }
            for (h, v) in ctrl.households.iter().zip(held_days.iter_mut()) { for (g, x) in h.stock.iter().enumerate() { if *x > 0.0 { if let Some(b) = v.get_mut(g) { *b += 1; } } } }
            for g in 0..goods.min(ctrl.stats.price.len()) { price_sum[g] += ctrl.stats.price[g] as f64; }
            price_n += 1;
            for _ in 0..SLOTS_PER_DAY {
                for pr in probes.iter_mut() {
                    if pr.2 != prb.slot || pr.3 != 0.0 { continue; }
                    if !prb.persons[pr.0.ix()].present { pr.3 = f32::NAN; continue; }
                    let st = pr.1 / crate::demography::body::BANDS;
                    if st == RESERVE {
                        // The reserve: given back what was lost where it can be, else taken.
                        let x = prb.codex.want_fall[Want::Sustenance as usize] * cfg.probe_size;
                        let pts = if crate::demography::body::reserve(&prb, pr.0) + x <= 0.0 { x } else { -x };
                        crate::demography::body::add_reserve(&mut prb, pr.0, pts);
                        pr.3 = pts;
                        continue;
                    }
                    let want = ALL_WANTS[st];
                    let x = prb.codex.want_fall[st] * cfg.probe_size;
                    let level = crate::life::want_now(&prb, pr.0, want);
                    let pts = if level + x <= 100.0 { x } else if level - x >= 0.0 { -x } else { 0.0 };
                    crate::life::add_want(&mut prb, pr.0, want, pts);
                    pr.3 = if pts != 0.0 { pts } else { f32::NAN };
                }
                crate::engine::step(&mut prb);
                if last && prb.slot % SLOTS_PER_HOUR == 0 { for (j, pr) in probes.iter().enumerate() { let x = state_of(&prb, pr.0); for k in 0..STATES { last_p[j][k] += x[k]; } } }
            }
            for (j, pr) in probes.iter().enumerate() { haz_p[j] += crate::demography::death_hazard(&prb, pr.0); }
        }
        // What the units given did, per unit, against what they were reckoned worth: each member's utility as the copies
        // went, the deaths averted, and what was left at the horizon of their states, of every good and of coin, at
        // their worth then (the control's own reckoning of its day).
        if !gp.is_empty() {
            morning(&mut ctrl);
            let mut per_cell: Vec<(usize, u32)> = Vec::new();
            for x in &gp { match per_cell.iter_mut().find(|c| c.0 == x.cell) { Some(c) => c.1 += 1, None => per_cell.push((x.cell, 1)) } }
            let hours = (SLOTS_PER_DAY / SLOTS_PER_HOUR) as f32;
            for x in &gp {
                let alike = x.members.iter().all(|m| ctrl.persons.get(m.ix()).map(|q| q.present) == gpr.persons.get(m.ix()).map(|q| q.present));
                if !alike || !ctrl.persons.get(x.head.ix()).is_some_and(|q| q.present) { continue; }
                let mut v = 0.0f32;
                for (k, m) in x.members.iter().enumerate() {
                    if !ctrl.persons[m.ix()].present { continue; }
                    let dh = delta(w, *m).powi(horizon as i32);
                    let wv = worths(w, *m);
                    let left: f32 = (0..STATES).map(|j| (x.end[k].1[j] - x.end[k].0[j]) / hours * wv[j]).sum();
                    v += (x.u[k].1 - x.u[k].0) + dh * left + (x.haz[k].0 - x.haz[k].1) * life_worth(w, *m);
                }
                let dh = delta(w, x.head).powi(horizon as i32);
                let (hc, hg) = (&ctrl.households[x.hh.ix()], &gpr.households[x.hh.ix()]);
                for g in 0..goods {
                    let d = hg.has(GoodId(g as u16)) - hc.has(GoodId(g as u16));
                    if d != 0.0 { v += dh * worth(&ctrl, x.head, Holding::Good(GoodId(g as u16)), d); }
                }
                let dm = hg.money - hc.money;
                if dm != 0.0 { v += dh * worth(&ctrl, x.head, Holding::Coin, dm); }
                let n = per_cell.iter().find(|c| c.0 == x.cell).map_or(1, |c| c.1);
                learn_seen(&mut w.expect.goods[x.cell], v / x.qty - x.prior, cfg.window * n);
            }
        }
        w.expect.fare.resize(np, (0.0, 0));
        for (i, f) in fare.iter().enumerate().take(np) { if f.1 > 0 { learn(&mut w.expect.fare[i], f.0 / f.1 as f32, cfg.window); } }
        // What a slot of their time was worth as the control went.
        w.expect.slot.resize(np, (0.0, 0));
        for (i, e) in ctrl.expect.chosen.iter().enumerate().take(np) {
            if e.3 > 0 { learn(&mut w.expect.slot[i], (e.2 / e.3 as f64) as f32, cfg.window); }
        }
        // Where each stood as the control went.
        w.expect.level.resize(np, ([0.0; N_WANT], 0));
        for i in 0..np {
            if lv_n[i] == 0 { continue; }
            let e = &mut w.expect.level[i];
            e.1 = (e.1 + 1).min(cfg.window.max(1));
            for k in 0..N_WANT { e.0[k] += (lv[i][k] / lv_n[i] as f32 - e.0[k]) / e.1 as f32; }
        }
        // What the points given left of every state over the horizon's last day, and the deaths they averted over
        // it (over as many probes of a state as `window` looks would give).
        let bands = crate::demography::body::BANDS;
        let mut per_state = vec![0u32; STATES * bands];
        let mut per_st = [0u32; STATES];
        for x in &probes { per_state[x.1] += 1; per_st[x.1 / bands] += 1; }
        for (j, (p, ib, _, pts)) in probes.iter().enumerate() {
            let i = &(ib / bands);
            let window = cfg.window * per_st[*i].max(1);
            if !pts.is_finite() || *pts == 0.0 { continue; }
            if !(ctrl.persons.get(p.ix()).is_some_and(|x| x.present) && prb.persons.get(p.ix()).is_some_and(|x| x.present)) { continue; }
            for k in 0..STATES {
                let left = (last_p[j][k] - last_c[j][k]) / SLOTS_PER_DAY as f32 * SLOTS_PER_HOUR as f32 / pts;
                let m = if k == RESERVE { &mut w.expect.reserve[*i] } else if *i == RESERVE { &mut w.expect.from_reserve[k] } else { &mut w.expect.carry[*i][k] };
                learn_seen(m, left, window);
            }
            learn_seen(&mut w.expect.survive[*ib], (haz_c[j] - haz_p[j]) / pts, cfg.window * per_state[*ib].max(1));
        }
        // How fast each house went through each good while it had any to go through (a day it held none says
        // nothing of how fast it would use one), where it held or used any.
        for h in 0..nh.min(ctrl.households.len()) {
            let u0 = &start[h];
            let u1 = &ctrl.households[h].used;
            let v = &mut seen_rate[h];
            v.resize(goods, (0.0, 0));
            for g in 0..goods {
                let used = u1.get(g).copied().unwrap_or(0.0) - u0.get(g).copied().unwrap_or(0.0);
                let days = held_days[h].get(g).copied().unwrap_or(0);
                if used > 0.0 || days > 0 {
                    v[g].0 += used / days.max(1) as f32;
                    v[g].1 += 1;
                }
            }
        }
    }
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
}

#[cfg(test)]
mod tests;
