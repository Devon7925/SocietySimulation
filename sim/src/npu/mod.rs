//! Net present utility: what anything is worth to a person, learned from futures rather than set by a rule.
//!
//! A person's utility at any moment is their wellbeing (`life::wellbeing`): ten parts, each weighed by their own
//! preferences. Nothing else carries worth of its own. What more of something - a unit of a good, a coin, a point
//! of a want - is worth to someone is the difference it makes to the utility they go on to live, discounted by
//! their patience. That is measured, not assumed:
//!
//!  * Now and then (`Foresight::cadence_days`) the town is copied and run ahead (`Foresight::horizon_days`), twice
//!    with the same luck: a control, and a probed copy in which some households (`Foresight::probe_share`) are each
//!    given a little more of one thing - a holding (a good, coin) or a point of one of a member's wants - at some
//!    hour of the first day. The probed copy lives on under the same decisions as the real town.
//!  * Each probed person's realised utility, part by part, is set against the control's day by day, discounted by
//!    their own patience; what is left at the horizon (holdings, want levels, life itself) is valued at the latest
//!    estimates (a bootstrapped terminal value, as in temporal-difference learning). What the probes did to everyone
//!    else, on average, is taken off as the town-wide spill of the probes.
//!  * The differences per unit of what was given are fitted, kind by kind and part by part, to a small description
//!    of the person's state in real terms (how much of the holding they have against what the town's people hold,
//!    how much coin, the want's level), over the last few looks (`Foresight::window`).
//!
//! Anyone deciding anything then reads the marginal worth of each thing to them, in their own state, weighed by
//! their own preferences (`mv`): a cheap look-up. Coin is a holding like any good: worth what it comes to buy in the
//! futures, so it is worth less when there is more of it about, when what it buys is scarce, or when it buys little.
//! Expected prices are the futures' prices.
//!
//! Inside a future nothing looks ahead again: decisions there use the estimates as they stood. Everything is drawn
//! from the world's own luck, keyed by moment and person (`Rng::keyed`), and kept in the world, so a run and a save
//! carry on alike.
use crate::rng::Rng;
use crate::types::*;
use serde::{Deserialize, Serialize};

/// The compute settings of looking ahead: the only numbers valuation rests on besides the world's facts and each
/// person's preferences. They trade cost against how sharp and how current the estimates are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Foresight {
    /// Pairs of futures (control and probed) run at each look. 0: nobody looks ahead; the estimates stay as they are.
    pub futures: u32,
    /// Days each future is run.
    pub horizon_days: u32,
    /// Days between looks.
    pub cadence_days: u32,
    /// Share of households probed in a probed future.
    pub probe_share: f32,
    /// Of the probes, the share given as want points (the rest as holdings), and of holdings the share given as coin.
    pub want_share: f32,
    pub coin_share: f32,
    /// The size of a probe, in uses per member: of a want, a day's fall; of coin, a day of the household's own
    /// spending; of a good, the least of it one use takes.
    pub probe_size: f32,
    /// Looks whose probes the estimates are fitted over (older ones are forgotten).
    pub window: u32,
    /// Looks run one after another before the town's first day, so that people know their world from the start.
    pub warmup: u32,
    /// The longest a divisible task (a stint of making or raising a roof) runs before the person chooses again:
    /// how often people reconsider, not what anything is worth.
    pub stint_slots: u32,
    /// How often a household looks again into what to buy or make (sooner once someone has shopped or made).
    pub reweigh_slots: u32,
}
impl Default for Foresight {
    fn default() -> Self { Foresight { futures: 1, horizon_days: 3, cadence_days: 2, probe_share: 0.8, want_share: 0.5, coin_share: 0.35, probe_size: 0.5, window: 12, warmup: 4, stint_slots: 16, reweigh_slots: 8 } }
}

/// Features of a state a marginal value is fitted on.
pub const F: usize = 3;

/// What is probed: a point of a want, or a unit of a holding (coin is a holding like any good).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Want(Want), Coin, Good(GoodId) }
impl Kind {
    pub fn ix(self) -> usize { match self { Kind::Want(k) => k as usize, Kind::Coin => N_WANT, Kind::Good(g) => N_WANT + 1 + g.ix() } }
    pub fn of(i: usize) -> Kind { if i < N_WANT { Kind::Want(ALL_WANTS[i]) } else if i == N_WANT { Kind::Coin } else { Kind::Good(GoodId((i - N_WANT - 1) as u16)) } }
    pub fn count(w: &World) -> usize { N_WANT + 1 + w.codex.goods.len() }
}

/// A holding, for valuing what someone has or would give up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holding { Coin, Good(GoodId) }
impl Holding { pub fn kind(self) -> Kind { match self { Holding::Coin => Kind::Coin, Holding::Good(g) => Kind::Good(g) } } }

/// One kind's probes in one look: per probe, the features of the state it was given in, the row's weight
/// (`1 - keep`, see `add`) and the measured worth per unit, part by part.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Acc {
    pub rows: Vec<Row>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub x: [f32; F],
    pub r: f32,
    pub y: [f32; N_PARTS],
}
impl Acc {
    /// One probe, given in a state with features `x`: per unit given, `y` is the worth it came to over the horizon
    /// (and whatever it turned into, valued at the estimates), and `keep` the share of it still held at the horizon,
    /// discounted there. The marginal value `m` then satisfies `m(x) = y + keep m(x')`, `x'` the state at the
    /// horizon; with `m(x') - m(x)` already taken into `y` at the estimates, `(1 - keep) m(x) = y`: the row's
    /// features are weighed by `1 - keep`, so a probe that was mostly still held says little.
    fn add(&mut self, x: &[f32; F], keep: f32, y: &[f32; N_PARTS]) {
        self.rows.push(Row { x: *x, r: (1.0 - keep).max(0.0), y: *y });
    }
}

/// One kind's fitted marginal value: coefficients by feature and part, and the range of states it was fitted on
/// (a state outside it is read at the nearest edge: the estimates are not stretched past what was seen).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Fit {
    pub beta: Vec<f32>,
    pub lo: Vec<f32>,
    pub hi: Vec<f32>,
    /// Probes it rests on.
    pub n: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ExpectState {
    /// Looks taken so far, and the day of the last.
    pub looks: u32,
    pub last_day: i32,
    /// The fitted marginal values, by `Kind::ix` (empty where nothing has been fitted yet).
    pub fits: Vec<Fit>,
    /// A day's spending per head across the town at the last look: what a household with no going rate of its own
    /// reads its coin against.
    pub spend: f32,
    /// Mean price of each good over the futures' days: what the town would see (people's own beliefs are their own).
    pub price: Vec<f32>,
    /// Sums of the last `window` looks' probes, by look (ring) and kind.
    pub acc: Vec<Vec<Acc>>,
    /// The seed each kind is read at until it has a fit (`prior`), by `Kind::ix` and part; refreshed at each look.
    pub prior: Vec<f32>,
    /// `use_qty` per good, as of the last look.
    pub uses: Vec<f32>,
}

/// What a household believes of the world beyond its door: for now, the last price it saw or paid for each good
/// (and the day), from its own dealings. Each house knows only what it has seen; nobody reads the town's books.
/// (Hearing from neighbours, and believing more of things than prices, grow from here.)
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Belief {
    pub price: Vec<(GoodId, f32, i32)>,
}
impl Belief {
    /// The price they believe a good goes for, if they have seen it.
    pub fn price(&self, g: GoodId) -> Option<f32> { self.price.iter().find(|x| x.0 == g).map(|x| x.1) }
    /// They saw (or paid) a price.
    pub fn saw(&mut self, g: GoodId, price: f32, day: i32) {
        if !(price.is_finite() && price > 0.0) { return; }
        match self.price.iter_mut().find(|x| x.0 == g) { Some(x) => { x.1 = price; x.2 = day; } None => self.price.push((g, price, day)) }
    }
}

/// What a free slot (one not spent at work or asleep) is worth to this person today: the leisure their own hours
/// give, at the margin, weighed by their preferences.
pub fn free_slot(w: &World, p: PersonId) -> f32 {
    let v = weigh(w, p, &crate::life::free_slope(w, p));
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

// ------------------------------------------------------------ reading the estimates

/// Saturating map of a non-negative ratio into 0..1.
#[inline]
fn sat(x: f32) -> f32 { let x = if x.is_finite() { x.max(0.0) } else { 0.0 }; x / (1.0 + x) }

/// A person's daily discount factor: their patience is the weight a year ahead carries against today.
pub fn delta(w: &World, p: PersonId) -> f32 {
    let pat = w.get_person(p).map_or(0.5, |x| x.prefs[Pref::Patience]);
    pat.clamp(1e-4, 1.0 - 1e-6).powf(1.0 / DAYS_PER_YEAR as f32)
}

/// How a person weighs the ten parts: their preferences, as `life::reweigh` weighs them into the total.
pub fn weights(prefs: &Prefs) -> [f32; N_PARTS] {
    let mut wt = [0.0; N_PARTS];
    let s: f32 = (0..N_PARTS).map(|k| prefs.0[k].max(0.0)).sum();
    for k in 0..N_PARTS { wt[k] = if s > 1e-6 { prefs.0[k].max(0.0) / s } else { 0.0 }; }
    wt
}

/// Present members of a household.
fn heads(w: &World, h: HouseholdId) -> f32 { w.households[h.ix()].members.iter().filter(|m| w.persons[m.ix()].present).count().max(1) as f32 }

/// A day of a household's spending per head: its own going rate, or the town's while it has none. Coin is read
/// against it, so that what a purse is worth turns on how long it lasts at what things cost, not on its figure.
pub fn spend_per_head(w: &World, hh: HouseholdId) -> f32 {
    let own = w.households[hh.ix()].econ.spend_avg / heads(w, hh);
    if own > 0.0 && own.is_finite() { own } else { w.expect.spend }
}

/// The least of a good one use of it takes (by the known practices that use it): the unit holdings of a good are
/// read in.
pub fn use_qty(w: &World, g: GoodId) -> f32 {
    match w.expect.uses.get(g.ix()) { Some(q) => *q, None => use_qty_of(w, g) }
}

/// `use_qty` from the codex (kept per good at each look, as the ways of the town stand then).
fn use_qty_of(w: &World, g: GoodId) -> f32 {
    let c = &w.codex;
    c.practices.iter().filter_map(|p| p.inputs.iter().find(|(x, _)| *x == g).map(|(_, q)| *q).or(if p.kit.contains(&g) { Some(1.0) } else { None }))
        .fold(f32::MAX, f32::min).min(1e6).max(1e-3)
}

/// A household's holding of something.
fn holding(w: &World, hh: HouseholdId, h: Holding) -> f32 {
    let x = &w.households[hh.ix()];
    match h { Holding::Coin => x.money, Holding::Good(g) => x.has(g) }
}

/// How many days of its own spending a household's coin (with `extra` more) would last, saturated into 0..1.
fn coin_days(w: &World, hh: HouseholdId, extra: f32) -> f32 {
    let per = spend_per_head(w, hh);
    if !(per > 0.0) { return 0.0; }
    sat((holding(w, hh, Holding::Coin) + extra) / (heads(w, hh) * per))
}

/// The features a kind's value is read on for this person, with `extra` more of it (a holding, or want points): all
/// in real terms (want levels, uses per member, days of spending), so that nothing turns on what coin is called.
pub fn features(w: &World, p: PersonId, k: Kind, extra: f32) -> [f32; F] {
    let hh = w.persons[p.ix()].household;
    match k {
        Kind::Want(want) => { let l = ((crate::life::want_now(w, p, want) + extra) / 100.0).clamp(0.0, 1.0); [1.0, l, l * l] }
        Kind::Coin => [1.0, coin_days(w, hh, extra), crate::life::want_now(w, p, Want::Sustenance) / 100.0],
        Kind::Good(g) => [1.0, sat((holding(w, hh, Holding::Good(g)) + extra) / (heads(w, hh) * use_qty(w, g))), coin_days(w, hh, 0.0)],
    }
}

/// A kind's marginal value, part by part, at the features `x` (utility per unit, discounted): the fit, read within
/// the range it was fitted on; the prior until there is one.
fn mv_at(w: &World, p: PersonId, k: Kind, x: &[f32; F]) -> [f32; N_PARTS] {
    match w.expect.fits.get(k.ix()).filter(|f| f.beta.len() == F * N_PARTS && f.lo.len() == F) {
        Some(f) => {
            let mut xs = *x;
            for a in 1..F { xs[a] = xs[a].clamp(f.lo[a], f.hi[a]); }
            let mut out = [0.0; N_PARTS];
            for j in 0..N_PARTS { out[j] = (0..F).map(|a| f.beta[a * N_PARTS + j] * xs[a]).sum::<f32>() / unit(w, p, k); }
            out
        }
        None => { let _ = p; let i = k.ix() * N_PARTS; let mut out = [0.0; N_PARTS]; if let Some(v) = w.expect.prior.get(i..i + N_PARTS) { out.copy_from_slice(v); } out }
    }
}

/// The real unit a kind's worth is fitted per: for coin, a day of the household's own spending per head (so that what
/// a coin is worth falls as what things cost rises, whatever coin is called); for goods and wants, their own unit.
fn unit(w: &World, p: PersonId, k: Kind) -> f32 {
    match k { Kind::Coin => { let s = spend_per_head(w, w.persons[p.ix()].household); if s > 0.0 && s.is_finite() { s } else { 1.0 } } _ => 1.0 }
}

/// A kind's marginal value to this person in each part (utility per unit, discounted), with `extra` more of it.
pub fn mv_parts(w: &World, p: PersonId, k: Kind, extra: f32) -> [f32; N_PARTS] { mv_at(w, p, k, &features(w, p, k, extra)) }

/// Weigh parts by a person's preferences.
fn weigh(w: &World, p: PersonId, parts: &[f32; N_PARTS]) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let wt = weights(&per.prefs);
    (0..N_PARTS).map(|j| wt[j] * parts[j]).sum()
}

/// A kind's marginal value to this person: utility per unit, weighed by their preferences. Never below nothing:
/// more of anything can be left unused.
pub fn mv(w: &World, p: PersonId, k: Kind, extra: f32) -> f32 {
    let v = weigh(w, p, &mv_parts(w, p, k, extra));
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// What `qty` more of a holding is worth to this person (`qty` < 0: what giving it up costs them), as their
/// household holds it now: the marginal value integrated over the amount (Simpson's rule on the fitted curve).
pub fn worth(w: &World, p: PersonId, h: Holding, qty: f32) -> f32 {
    if !qty.is_finite() || qty == 0.0 { return 0.0; }
    let k = h.kind();
    let (a, m, b) = (mv(w, p, k, 0.0), mv(w, p, k, 0.5 * qty), mv(w, p, k, qty));
    qty * (a + 4.0 * m + b) / 6.0
}

/// What giving up `qty` of a holding costs this person (positive), never more than the household holds.
pub fn cost(w: &World, p: PersonId, h: Holding, qty: f32) -> f32 { -worth(w, p, h, -qty.max(0.0)) }

/// The worth of `points` more of a want to this person, from where it stands now (capped at the top).
pub fn want_worth(w: &World, p: PersonId, want: Want, points: f32) -> f32 {
    let level = crate::life::want_now(w, p, want);
    let pts = points.min(100.0 - level).max(-level);
    if pts == 0.0 { return 0.0; }
    let k = Kind::Want(want);
    let (a, m, b) = (mv(w, p, k, 0.0), mv(w, p, k, 0.5 * pts), mv(w, p, k, pts));
    pts * (a + 4.0 * m + b) / 6.0
}

/// The price a good is expected to sell for: the futures' mean (its going price until anyone has looked).
pub fn expected_price(w: &World, g: GoodId) -> f32 {
    w.expect.price.get(g.ix()).copied().filter(|x| *x > 0.0).unwrap_or_else(|| crate::economy::market_price(w, g))
}

/// Before anything has been measured (the first look of a town's warm-up), a kind is worth only what it does today:
/// a point of a want what it adds to the parts for the day (the parts are linear in it, so this is the same for
/// everyone, read off one person); a holding nothing at all - nothing is seeded. Whatever a good or a coin comes to be
/// worth is what the futures show it doing, look after look (`Foresight::warmup` looks before the first day).
fn priors(w: &World) -> Vec<f32> {
    let kinds = Kind::count(w);
    let mut out = vec![0.0f32; kinds * N_PARTS];
    let Some(p) = w.persons.iter().find(|p| p.present).map(|p| p.id) else { return out };
    for want in ALL_WANTS {
        let g = crate::life::part_slope(w, p, want);
        for j in 0..N_PARTS { out[want as usize * N_PARTS + j] = g[j]; }
    }
    out
}

// ------------------------------------------------------------ looking ahead

/// Called by the engine as each step begins: the first step of a town warms up (`Foresight::warmup` looks), and
/// then a look every `cadence_days`, at the day's first slot. Not in forks.
pub fn on_step(w: &mut World) {
    if w.is_fork() || w.settings.foresight.futures == 0 { return; }
    let cfg = w.settings.foresight;
    if w.expect.looks == 0 {
        for _ in 0..cfg.warmup.max(1) { look(w); }
        return;
    }
    let day = w.day();
    if w.slot_of_day() == 0 && day - w.expect.last_day >= cfg.cadence_days.max(1) as i32 { look(w); }
}

/// A probe to be given in a probed future.
#[derive(Clone, Copy, Debug)]
struct Probe {
    hh: HouseholdId,
    /// Who is measured: the person whose want it is, or (a holding) everyone in the house.
    who: Option<PersonId>,
    kind: Kind,
    at: u32,
    /// Given: what was added, and the features of each person measured when it was given.
    size: f32,
}

/// Things a household might be probed with: every want, coin, and the goods the town's ways of living use.
fn used_goods(w: &World) -> Vec<GoodId> {
    let c = &w.codex;
    let mut used = vec![false; c.goods.len()];
    for pr in c.practices.iter().filter(|p| c.practice_known(p.id)) {
        for (g, _) in &pr.inputs { used[g.ix()] = true; }
        for g in &pr.kit { used[g.ix()] = true; }
    }
    (0..c.goods.len()).filter(|i| used[*i] && c.goods[*i].class != crate::codex::GoodClass::Service).map(|i| GoodId(i as u16)).collect()
}

#[inline]
fn h01(a: u64, b: u64, c: u64) -> f32 {
    let mut r = Rng::new(a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ c.wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    r.f32()
}

/// Run a fork a day, calling `before` with each slot before it is stepped; returns everyone's day, part by part
/// (absent people: every part at its worst).
fn run_day(f: &mut World, mut before: impl FnMut(&mut World)) -> Vec<[f32; N_PARTS]> {
    for _ in 0..SLOTS_PER_DAY {
        before(f);
        crate::engine::step(f);
    }
    let n = f.persons.len();
    let mut out = vec![[-1.0f32; N_PARTS]; n];
    for i in 0..n { if f.persons[i].present { if let Some(d) = f.life.day_parts.get(i) { out[i] = *d; } } }
    out
}

/// One look ahead: the futures run, the probes measured, the estimates refitted.
pub fn look(w: &mut World) {
    let cfg = w.settings.foresight;
    let kinds = Kind::count(w);
    let window = cfg.window.max(1) as usize;
    let mut acc = std::mem::take(&mut w.expect.acc);
    acc.resize(window, Vec::new());
    let ring = w.expect.looks as usize % window;
    acc[ring] = vec![Acc::default(); kinds];
    for a in acc.iter_mut() { a.resize(kinds, Acc::default()); }
    // A day of the town's spending per head, now; until anyone has spent, coin is read against what the town holds.
    let live: Vec<&Household> = w.households.iter().filter(|h| h.members.iter().any(|m| w.persons[m.ix()].present)).collect();
    let present: f32 = w.persons.iter().filter(|p| p.present).count().max(1) as f32;
    let spent: f32 = live.iter().map(|h| h.econ.spend_avg.max(0.0)).sum::<f32>() / present;
    let held: f32 = live.iter().map(|h| h.money.max(0.0)).sum::<f32>() / present;
    w.expect.spend = if spent > 0.0 { spent } else { held };
    if w.expect.looks == 0 || w.expect.prior.len() != kinds * N_PARTS { w.expect.prior = priors(w); }
    w.expect.uses = (0..w.codex.goods.len()).map(|g| use_qty_of(w, GoodId(g as u16))).collect();
    let used = used_goods(w);
    let horizon = cfg.horizon_days.max(1);
    let goods = w.codex.goods.len();
    let mut price_sum = vec![0.0f64; goods];
    let mut price_n = 0u32;
    // The records a future does without are set aside while it is copied.
    let chronicle = std::mem::take(&mut w.chronicle);
    let history = std::mem::take(&mut w.history);
    let diaries: Vec<_> = w.persons.iter_mut().map(|p| std::mem::take(&mut p.diary)).collect();
    for s in 0..cfg.futures {
        let luck = w.seed ^ (w.slot as u64).wrapping_mul(0x2545_F491_4F6C_DD1D) ^ ((w.expect.looks as u64) << 32) ^ (s as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407);
        let mut ctrl = crate::forecast::fork_of(w, luck);
        let mut prb = crate::forecast::fork_of(w, luck);
        ctrl.life.record_days = true;
        prb.life.record_days = true;
        // Which households are probed, with what, and when in the first day.
        let mut probes: Vec<Probe> = Vec::new();
        for h in prb.households.iter() {
            let members: Vec<PersonId> = h.members.iter().copied().filter(|m| prb.persons[m.ix()].present).collect();
            let key = h.id.0 as u64;
            if members.is_empty() || h01(luck, key, 1) >= cfg.probe_share { continue; }
            let (u, v) = (h01(luck, key, 2), h01(luck, key, 5));
            let pick = |n: usize| ((v * n as f32) as usize).min(n.max(1) - 1);
            let kind = if u < cfg.want_share { Kind::Want(ALL_WANTS[pick(N_WANT)]) }
                else if used.is_empty() || u < cfg.want_share + (1.0 - cfg.want_share) * cfg.coin_share { Kind::Coin }
                else { Kind::Good(used[pick(used.len())]) };
            let who = if let Kind::Want(_) = kind { Some(members[((h01(luck, key, 3) * members.len() as f32) as usize).min(members.len() - 1)]) } else { None };
            let at = prb.slot + ((h01(luck, key, 4) * SLOTS_PER_DAY as f32) as u32).min(SLOTS_PER_DAY - 1);
            probes.push(Probe { hh: h.id, who, kind, at, size: 0.0 });
        }
        // Who each probe measures, and their state when it was given.
        let mut subjects: Vec<(usize, PersonId, [f32; F], f32)> = Vec::new();
        let n = w.persons.len();
        let mut days_c: Vec<Vec<[f32; N_PARTS]>> = Vec::new();
        let mut days_p: Vec<Vec<[f32; N_PARTS]>> = Vec::new();
        for _ in 0..horizon {
            days_c.push(run_day(&mut ctrl, |_| {}));
            for g in 0..goods.min(ctrl.stats.price.len()) { price_sum[g] += ctrl.stats.price[g] as f64; }
            price_n += 1;
            let ps = &mut probes;
            let subj = &mut subjects;
            days_p.push(run_day(&mut prb, |f| {
                for (i, pr) in ps.iter_mut().enumerate() {
                    if pr.at != f.slot || pr.size != 0.0 { continue; }
                    let members: Vec<PersonId> = f.households[pr.hh.ix()].members.iter().copied().filter(|m| f.persons[m.ix()].present).collect();
                    if members.is_empty() { pr.size = f32::NAN; continue; }
                    let who: Vec<PersonId> = match pr.who { Some(p) if f.persons[p.ix()].present => vec![p], Some(_) => { pr.size = f32::NAN; continue; } None => members.clone() };
                    let feats: Vec<[f32; F]> = who.iter().map(|p| features(f, *p, pr.kind, 0.0)).collect();
                    let size = give(f, pr, members.len() as f32, cfg.probe_size);
                    pr.size = if size.abs() > 1e-6 { size } else { f32::NAN };
                    if pr.size.is_finite() { for (p, x) in who.iter().zip(feats) { subj.push((i, *p, x, unit(f, *p, pr.kind))); } }
                }
            }));
        }
        // Each person's discounted difference, part by part, with what is left at the horizon valued at the
        // estimates as they stand: everything but `own` (the kind probed), whose difference there is returned.
        let probed: Vec<bool> = { let mut v = vec![false; prb.households.len()]; for pr in &probes { if pr.size.is_finite() && pr.size != 0.0 { v[pr.hh.ix()] = true; } } v };
        let diff = |i: usize, own: Option<Kind>| -> ([f32; N_PARTS], f32, Option<f32>) {
            let p = PersonId(i as u32);
            let d = delta(w, p);
            let mut out = [0.0f32; N_PARTS];
            let mut k = 1.0f32;
            for day in 0..horizon as usize {
                for j in 0..N_PARTS { out[j] += k * (days_p[day].get(i).map_or(-1.0, |x| x[j]) - days_c[day].get(i).map_or(-1.0, |x| x[j])); }
                k *= d;
            }
            let (ac, ap) = (ctrl.persons.get(i).is_some_and(|x| x.present), prb.persons.get(i).is_some_and(|x| x.present));
            let mut left = None;
            if ac && ap {
                let (t, l) = terminal(&ctrl, &prb, p, &used, own);
                left = l;
                for j in 0..N_PARTS { out[j] += k * t[j]; }
            } else if ac != ap {
                // One copy of them died: the rest of their days at the worst, against the mean they were living.
                let alive = if ac { &days_c } else { &days_p };
                let sign = if ac { 1.0 } else { -1.0 };
                for j in 0..N_PARTS {
                    let mean = alive.iter().map(|d| d.get(i).map_or(-1.0, |x| x[j])).sum::<f32>() / horizon as f32;
                    out[j] += sign * k * (-1.0 - mean) / (1.0 - d).max(1e-6);
                }
            }
            (out, k, left)
        };
        // The probes' spill on everyone they were not given to.
        let mut spill = [0.0f32; N_PARTS];
        let mut ns = 0.0f32;
        for i in 0..n.min(prb.persons.len()).min(ctrl.persons.len()) {
            let (pc, pp) = (&ctrl.persons[i], &prb.persons[i]);
            if !pc.present || !pp.present || probed.get(pp.household.ix()).copied().unwrap_or(true) || probed.get(pc.household.ix()).copied().unwrap_or(true) { continue; }
            let (d, _, _) = diff(i, None);
            for j in 0..N_PARTS { spill[j] += d[j]; }
            ns += 1.0;
        }
        if ns > 0.0 { for j in 0..N_PARTS { spill[j] /= ns; } }
        for (pi, p, x, u) in &subjects {
            let pr = &probes[*pi];
            // Someone born in the future has no present to carry a value back to.
            if !pr.size.is_finite() || p.ix() >= n { continue; }
            let (d, k, left) = diff(p.ix(), Some(pr.kind));
            let mut y = [0.0f32; N_PARTS];
            for j in 0..N_PARTS { y[j] = (d[j] - spill[j]) / pr.size; }
            // What is still held of it at the horizon: the share kept up to all of it is left to the fit (weighing
            // the row); any more than was given, or less than none, is valued at the estimates there. The drift of
            // the marginal value from the state given in to the state at the horizon is taken at the estimates.
            let mut keep = 0.0;
            if let Some(l) = left {
                let share = (l / pr.size).clamp(0.0, 1.0);
                keep = k * share;
                let xe = features(&ctrl, *p, pr.kind, 0.0);
                let (me, m0) = (mv_at(w, *p, pr.kind, &xe), mv_at(w, *p, pr.kind, x));
                for j in 0..N_PARTS { y[j] += k * (l / pr.size - share) * me[j] + keep * (me[j] - m0[j]); }
            }
            // Per real unit (`unit`): a coin's worth fitted per day of spending.
            for j in 0..N_PARTS { y[j] *= *u; }
            if y.iter().all(|v| v.is_finite()) && keep.is_finite() { acc[ring][pr.kind.ix()].add(x, keep, &y); }
        }
    }
    w.chronicle = chronicle;
    w.history = history;
    for (p, d) in w.persons.iter_mut().zip(diaries) { p.diary = d; }
    if price_n > 0 { w.expect.price = price_sum.iter().map(|s| (*s / price_n as f64) as f32).collect(); }
    // Refit every kind over the window.
    let mut fits = std::mem::take(&mut w.expect.fits);
    fits.resize(kinds, Fit::default());
    for k in 0..kinds {
        let rows: Vec<&Row> = acc.iter().filter_map(|a| a.get(k)).flat_map(|a| a.rows.iter()).collect();
        if let Some(f) = solve(&rows) { fits[k] = f; }
    }
    w.expect.fits = fits;
    w.expect.acc = acc;
    w.expect.looks += 1;
    w.expect.last_day = w.day();
}

/// For the record: per kind, over the window, the probes, the mean weight (1 - kept share) and the median and
/// interquartile spread of the pref-weighted worth per unit (as `solve` fits it, before the weights).
pub fn diagnostics(w: &World, k: Kind) -> (f32, f32, f32, f32) {
    let rows: Vec<&Row> = w.expect.acc.iter().filter_map(|a| a.get(k.ix())).flat_map(|a| a.rows.iter()).collect();
    let Some(p) = w.persons.iter().find(|p| p.present).map(|p| p.id) else { return (0.0, 0.0, 0.0, 0.0) };
    let n = rows.len();
    if n == 0 { return (0.0, 0.0, 0.0, 0.0); }
    let mut v: Vec<f32> = rows.iter().filter(|r| r.r > 0.0).map(|r| weigh(w, p, &r.y) / r.r).collect();
    v.sort_by(|a, b| a.total_cmp(b));
    let q = |f: f32| v.get(((v.len() as f32 - 1.0) * f).round() as usize).copied().unwrap_or(0.0);
    (n as f32, rows.iter().map(|r| r.r).sum::<f32>() / n as f32, q(0.5), q(0.75) - q(0.25))
}

/// Give a probe in a future: what was added (in the kind's units; negative where a want near its top is lowered).
fn give(f: &mut World, pr: &Probe, members: f32, size: f32) -> f32 {
    match pr.kind {
        Kind::Want(want) => {
            let Some(p) = pr.who else { return 0.0 };
            let x = f.codex.want_fall[want as usize] * size;
            let level = crate::life::want_now(f, p, want);
            let pts = if level + x <= 100.0 { x } else if level - x >= 0.0 { -x } else { 0.0 };
            crate::life::add_want(f, p, want, pts);
            pts
        }
        Kind::Coin => {
            let c = members * spend_per_head(f, pr.hh) * size;
            if c > 0.0 { f.mint(Owner::Household(pr.hh), c, Door::Mint) } else { 0.0 }
        }
        Kind::Good(g) => {
            let q = members * use_qty(f, g) * size;
            crate::economy::give_stock(f, pr.hh, g, q);
            q
        }
    }
}

/// What a person's state at the horizon differs by between the probed future and the control, valued part by part
/// at the estimates as they stand (in the control's state): their want levels at what a point of each is worth;
/// their household's holdings as what they would fetch at the control's prices that day, at what coin is worth to
/// them (a swap at the going price - food bought for coin - is neither gain nor loss; a good nobody sells is
/// valued as itself). The difference in `own` (the kind probed) is not valued but returned (None if they are no
/// longer of the house that held it): for coin, the household's whole difference in holdings at those prices.
fn terminal(ctrl: &World, prb: &World, p: PersonId, used: &[GoodId], own: Option<Kind>) -> ([f32; N_PARTS], Option<f32>) {
    let mut out = [0.0f32; N_PARTS];
    let mut left = None;
    let (hc, hp) = (ctrl.persons[p.ix()].household, prb.persons[p.ix()].household);
    let mut add = |k: Kind, d: f32| {
        if !d.is_finite() || d.abs() < 1e-6 { return; }
        let m = mv_parts(ctrl, p, k, 0.0);
        for j in 0..N_PARTS { out[j] += m[j] * d; }
    };
    for want in ALL_WANTS {
        let d = crate::life::want_now(prb, p, want) - crate::life::want_now(ctrl, p, want);
        if own == Some(Kind::Want(want)) { left = Some(d); } else { add(Kind::Want(want), d); }
    }
    if hc == hp {
        let (a, b) = (&ctrl.households[hc.ix()], &prb.households[hp.ix()]);
        let mut worth = b.money - a.money;
        for g in used {
            let d = b.has(*g) - a.has(*g);
            if own == Some(Kind::Good(*g)) { left = Some(d); continue; }
            match ctrl.stats.price.get(g.ix()).copied().filter(|x| *x > 0.0) { Some(price) => worth += price * d, None => add(Kind::Good(*g), d) }
        }
        if own == Some(Kind::Coin) { left = Some(worth); } else { add(Kind::Coin, worth); }
    }
    (out, left)
}

/// Fit a kind's probes, part by part: the least absolute deviations line through the rows (each row's features
/// weighed by its weight), by iteratively reweighted least squares. A median rather than a mean: one probe's
/// future can go wholly another way (a plot bought, a job lost), and the futures are too few for such tails to
/// average out. None until there are more probes than features to fit on.
fn solve(rows: &[&Row]) -> Option<Fit> {
    let rows: Vec<&&Row> = rows.iter().filter(|r| r.r > 0.0).collect();
    if rows.len() < 2 * F { return None; }
    let mut lo = [f32::MAX; F];
    let mut hi = [f32::MIN; F];
    for r in &rows { for a in 0..F { lo[a] = lo[a].min(r.x[a]); hi[a] = hi[a].max(r.x[a]); } }
    let mut beta = vec![0.0f32; F * N_PARTS];
    for j in 0..N_PARTS {
        let mut b = [0.0f64; F];
        // Start from least squares, then reweigh by the inverse of each residual (the IRLS route to the median).
        let mut wts = vec![1.0f64; rows.len()];
        for it in 0..32 {
            let mut m = [0.0f64; F * F];
            let mut v = [0.0f64; F];
            for (r, wt) in rows.iter().zip(&wts) {
                let z: [f64; F] = std::array::from_fn(|a| r.r as f64 * r.x[a] as f64);
                for a in 0..F { v[a] += wt * z[a] * r.y[j] as f64; for c in 0..F { m[a * F + c] += wt * z[a] * z[c]; } }
            }
            let Some(nb) = gauss(m, v) else { break };
            let moved = (0..F).map(|a| (nb[a] - b[a]).abs()).sum::<f64>();
            b = nb;
            // The scale below which a residual counts as nought: a millionth of the typical size of what is fitted
            // (a guard against dividing by nothing, never a tuning).
            let typical = rows.iter().map(|r| (r.y[j] as f64).abs()).sum::<f64>() / rows.len() as f64;
            let eps = 1e-6 * typical.max(1e-30);
            for (r, wt) in rows.iter().zip(wts.iter_mut()) {
                let fit: f64 = (0..F).map(|a| r.r as f64 * r.x[a] as f64 * b[a]).sum();
                *wt = 1.0 / (r.y[j] as f64 - fit).abs().max(eps);
            }
            if it > 0 && moved <= 1e-9 * (b.iter().map(|x| x.abs()).sum::<f64>() + 1e-30) { break; }
        }
        for a in 0..F { beta[a * N_PARTS + j] = b[a] as f32; }
    }
    if beta.iter().any(|x| !x.is_finite()) { return None; }
    Some(Fit { beta, lo: lo.to_vec(), hi: hi.to_vec(), n: rows.len() as f32 })
}

/// Solve `m b = v` (Gaussian elimination with partial pivoting); None if singular. A ridge far below the data's own
/// scale keeps a feature that never varied from leaving it singular.
fn gauss(mut m: [f64; F * F], mut v: [f64; F]) -> Option<[f64; F]> {
    let tr: f64 = (0..F).map(|i| m[i * F + i].abs()).sum::<f64>() / F as f64;
    for i in 0..F { m[i * F + i] += 1e-9 * tr.max(1e-300); }
    for c in 0..F {
        let piv = (c..F).max_by(|x, y| m[x * F + c].abs().total_cmp(&m[y * F + c].abs()))?;
        if m[piv * F + c].abs() < 1e-300 { return None; }
        if piv != c { for k in 0..F { m.swap(c * F + k, piv * F + k); } v.swap(c, piv); }
        for row in 0..F {
            if row == c { continue; }
            let e = m[row * F + c] / m[c * F + c];
            for k in 0..F { m[row * F + k] -= e * m[c * F + k]; }
            v[row] -= e * v[c];
        }
    }
    let out: [f64; F] = std::array::from_fn(|i| v[i] / m[i * F + i]);
    out.iter().all(|x| x.is_finite()).then_some(out)
}

#[cfg(test)]
mod tests;
