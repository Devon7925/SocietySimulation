//! The town's health, year by year: the acceptance test of the economy (`tests/health.rs`, `run health`).
//!
//! A worldgen town, every module real and the Sovereign left in charge as founded, is lived day by day and read
//! once a day. A year is `DAYS_PER_YEAR` days. Per year:
//!
//! * **fed**: the mean over the year's days of the share of people present who were fed that day by what they ate
//!   (`FedBook`): over the last seven days (fewer at the start of the run or of their life in town), the sustenance
//!   they took in at least 90% of what their bodies drew. Read in the day's last slot. (By the level of sustenance
//!   at the day's end, or its mean over the day - `level`, kept beside it - a fifth of those read unfed had eaten a
//!   full day's need having begun the day depleted, small children asleep with their level falling among them, and a
//!   fifth of those read fed had eaten under 90% of theirs.)
//! * **hunger** and **exposure**: deaths of hunger, and of a failing body left cold (`demography::death`), in the
//!   year (as the chronicle tells them, counted the day they happen), over the people present on the year's first
//!   morning.
//! * **pop**: the fewest and the most people present at any day's end in the year, against the founding; births
//!   and arrivals in the year.
//! * **carry**: what the land could feed with the ways now known (`carrying`), reckoned at the year's end. Reported,
//!   never judged: nothing in the simulation holds a population to it, and new ways raise it.
//! * **food p/be**: what the food basket sold for against what it costs to make. The basket is every good some
//!   way of eating uses up (not services); each day its goods' prices (`Stats::price`) are weighed by what sold
//!   (`Stats::sold`) at break-even, break-even being the budget's (`budget::reckon`) at the founding: each good
//!   made at the founding's reference wage and input prices. The year's figure is the mean of its days.
//!
//! The verdict (`verdict`), for every year after the first: (a) the population never below three quarters of the
//! founding; (b) hunger and exposure deaths at most 1% of the people; (c) fed at least 0.90, and the population
//! growing no faster than its births and arrivals allow (fast growth while fed is no failure); food p/be at most
//! twice year one's, and over the last three years not rising (the least-squares slope of the three yearly
//! figures under 5% of their mean a year), where anything is sold at all.
use crate::codex::GoodClass;
use crate::types::*;
use crate::{budget, engine, life, worldgen};

/// The slot of the day fed is read at: the last, before the night's tally closes the day.
const READ_SLOT: u32 = SLOTS_PER_DAY - 1;

#[derive(Clone, Debug, Default)]
pub struct Year {
    /// Coin moved over the year by channel, payer class and payee class (`World::ledger`, when a tool turns it on).
    pub money: Vec<((String, u8, u8), f64)>,
    /// Food-making capacity (`show capacity`): stations of lines whose principal output is food at the year's
    /// start and end; stations gained by entry and by growth of firms already open; stations lost as firms shut
    /// for want of paying their way, shut otherwise, and lost from firms that stay open (premises gone); then
    /// station-days a day: working, with no hand, manned but idle out of season, for want of land, for want of
    /// inputs, otherwise idle (a day of rest); and food batches made a day.
    pub cap: [f32; 16],
    /// Who went unfed and how (`show unfed`), in person-days, for households under four days of living [0] and
    /// with four or more [1], and the same circumstances counted over everyone, fed or not [2]: see `UNFED_COLS`.
    pub unfed: [[u32; UNFED_COLS.len()]; 3],
    /// Who was without a lasting roof (sleeping rough or by the night) and how they came to be (`show roof`), in
    /// person-days, and the housing stock a day: see `ROOF_COLS`.
    pub roof: [f32; ROOF_COLS.len()],
    pub year: u32,
    pub fed: f32,
    /// Fed by the level of sustenance (`level_now`): not judged, kept to set beside `fed`. And person-days by the
    /// two readings: [unfed by both, fed by the level only, fed by what was eaten only, fed by both].
    pub level: f32,
    pub cross: [u32; 4],
    pub hunger: u32,
    /// Deaths of exposure in the year (cold and want of shelter), counted as `hunger` is.
    pub exposure: u32,
    /// Carrying capacity (a diagnostic, never judged): the people the land's renewal could feed a year round by the
    /// ways of getting food the town knew at the year's end (`carrying`).
    pub carry: f32,
    /// People present on the year's first morning; fewest and most at a day's end.
    pub pop0: u32,
    pub pop_min: u32,
    pub pop_max: u32,
    pub pbe: f32,
    /// Further readings, not judged: firms open at the year's end, median wage, idle share, mean wellbeing,
    /// deaths of any cause, births, people who came and who left.
    pub firms: u32,
    /// Firms founded, firms shut and stations added to firms' own lines over the year.
    pub entered: u32,
    pub exited: u32,
    pub grew: u32,
    /// Loans made over the year, and banks open at its end.
    pub loans: u32,
    pub banks: u32,
    pub wage: f32,
    pub idle: f32,
    pub wellbeing: f32,
    pub deaths: u32,
    pub births: u32,
    pub came: u32,
    pub left: u32,
    /// Coin at the year's end: in household purses, in firms' tills, in treasuries; and coin in from the outside
    /// over the year (traders, gates, mint, less what left).
    pub coin_hh: f32,
    pub coin_firms: f32,
    pub coin_state: f32,
    pub coin_in: f32,
    /// At the year's end: households (with anyone present) holding less coin than a day's living for their
    /// members; the share of household coin held by the richest tenth of households. Over the year: food made
    /// a day by firms' lines and food held by firms at the day's end, in days of the town's sustenance drain.
    pub poor: f32,
    pub top10: f32,
    pub made: f32,
    pub held: f32,
    /// At the year's end, coin a day reaching people (smoothed over about a week): earned by work, and not
    /// (profit, rent, interest, transfers). The table shows the earned share of the two as earn%.
    pub earned: f32,
    pub unearned: f32,
    /// Grown bodies (read weekly, people of `ADULT_AGE` or more; not judged): BMI by season of the year (by
    /// `SeasonId`: mean, 10th percentile, readings); each grown person's change in weight from the year's first
    /// week to its last, in percent, for those present at both (mean, 10th and 90th percentiles, people); and the
    /// share of person-weeks in which a grown body's weight fell.
    pub bmi: Vec<(f32, f32, u32)>,
    pub gain: (f32, f32, f32, u32),
    pub fell: f32,
    /// The same pooled over the year (mean, 10th percentile); and the median grown person's greatest fall in weight
    /// within the year from the most they weighed before it (in percent), among those present all year.
    pub bmi_all: (f32, f32),
    pub lean: f32,
    /// Each death of hunger: the day, the dead's age, the people of their house left and how many of them grown,
    /// the days its larder would feed them, and the least and mean of their bodies' share of well-fed weight.
    pub starved: Vec<(i32, f32, u32, u32, f32, f32, f32)>,
    /// Food handed between houses (`life::errands::give_while_worth`): helpings handed, of them asked for, days of
    /// one person's need moved; for each helping, the share of their need the giving house's people and the
    /// receiving house's ate that day (summed), and the days their larders held after; then person-days.
    pub share: [f32; 8],
    /// Goods handed between houses by why (`life::MOVED`): helpings, days of one person's need moved, and for each
    /// helping the share of their need the giving and the receiving house's people ate that day and the days their
    /// larders held (summed).
    pub moved: [[f32; 6]; 6],
    /// Agreements by kind (`agree::KINDS`) over the year: made, fallen due, kept and broken (by the share), lapsed.
    pub deals: [[f32; 5]; 3],
    /// By the class of good (`CLASSES`): the agreements made by kind, of the good promised; the stints of work for
    /// goods, of what the stint made; and the helpings handed between houses by why (`life::MOVED`).
    pub deal_goods: [[f32; 6]; 3],
    pub stint_goods: [f32; 6],
    /// At the year's end: the value function's features, and of them the kits (`npu::value_size`).
    pub features: (usize, usize),
    pub moved_goods: [[f32; 6]; 6],
    /// Promises broken over the year (wholly or in part): how many; the wronged one's trust in the breaker before
    /// and after, and the breaker's standing in their circle before and after (summed); then for those thirty days
    /// past, how many, their standing then and how many people had come to know of a broken promise of theirs
    /// (summed).
    pub breaks: [f32; 8],
    /// At the year's end: how the people present are regarded in their circles (mean, least) and trusted (mean);
    /// what anyone expects of a promise (`agree::prior`) and of a deed (`agree::prior_good`); and what a unit of
    /// regard and of trust is worth to them (mean, `npu::standing_coefs`); and what a deed is worth as deeds go
    /// (`agree::typical`).
    pub standing: [f32; 8],
    /// Closeness (`Person::affinity`) read weekly, summed with the count of pairs read: parent to child and child to
    /// parent in one house, partners, housemates neither kin nor partners, and parents and children in different
    /// houses (each direction).
    pub close: [f32; 10],
    /// Whether the town was founded as bands (no firm and no coin at the founding): judged by health, not by fed.
    pub band: bool,
}

/// The bar for bands (docs/FORAGER-HEALTH.md, adopted by the user): the median grown person's lean-season loss
/// at most `LEAN_MOST` percent of body weight; mean adult BMI within `BMI_MEAN`, its 10th percentile at least
/// `BMI_P10`; no fall in adult weight from one year to the next at the same season beyond `DRIFT_MOST` percent;
/// hunger deaths at most `HUNGER_SHARE` of all deaths.
const LEAN_MOST: f32 = 6.0;
const BMI_MEAN: (f32, f32) = (19.0, 24.0);
const BMI_P10: f32 = 17.0;
const DRIFT_MOST: f32 = 2.0;
const HUNGER_SHARE: f32 = 0.02;

/// BMI a grown body is taken to have well fed, as `demography::body` takes it.
const BMI_FED: f32 = 21.0;

/// What is read of grown bodies week by week over a year (see `Year::bmi`).
#[derive(Default)]
struct Bodies { first: Vec<Option<f32>>, last: Vec<Option<f32>>, bmi: Vec<Vec<f32>>, weeks: u32, fell: u32, peak: Vec<f32>, drop: Vec<f32> }
impl Bodies {
    fn read(&mut self, w: &World) {
        let day = w.day();
        let s = w.codex.season_on(day.max(0) as u32 % DAYS_PER_YEAR).ix();
        if self.bmi.len() <= s { self.bmi.resize(s + 1, Vec::new()); }
        let now: Vec<Option<f32>> = w.persons.iter().map(|p| (p.present && p.age_on(day) >= ADULT_AGE).then_some(1.0 - p.body.wasted)).collect();
        for (i, m) in now.iter().enumerate() {
            let Some(m) = m else { continue };
            self.bmi[s].push(BMI_FED * m);
            if self.peak.len() <= i { self.peak.resize(i + 1, 0.0); self.drop.resize(i + 1, 0.0); }
            self.peak[i] = self.peak[i].max(*m);
            self.drop[i] = self.drop[i].max(1.0 - m / self.peak[i]);
            if let Some(Some(b)) = self.last.get(i) { self.weeks += 1; self.fell += (*m < *b) as u32; }
        }
        if self.first.is_empty() { self.first = now.clone(); }
        self.last = now;
    }
    fn close(&mut self, y: &mut Year) {
        let pct = |v: &mut Vec<f32>, q: f32| { v.sort_by(f32::total_cmp); v.get(((v.len() as f32 - 1.0) * q).round().max(0.0) as usize).copied().unwrap_or(0.0) };
        y.bmi = self.bmi.iter_mut().map(|v| (v.iter().sum::<f32>() / v.len().max(1) as f32, pct(v, 0.1), v.len() as u32)).collect();
        let mut g: Vec<f32> = self.first.iter().zip(&self.last).filter_map(|(a, b)| Some(100.0 * (b.as_ref()? / a.as_ref()? - 1.0))).collect();
        let mean = g.iter().sum::<f32>() / g.len().max(1) as f32;
        y.gain = (mean, pct(&mut g, 0.1), pct(&mut g, 0.9), g.len() as u32);
        y.fell = self.fell as f32 / self.weeks.max(1) as f32;
        let mut all: Vec<f32> = self.bmi.iter().flatten().copied().collect();
        y.bmi_all = (all.iter().sum::<f32>() / all.len().max(1) as f32, pct(&mut all, 0.1));
        let mut lean: Vec<f32> = (0..self.drop.len()).filter(|i| matches!((self.first.get(*i), self.last.get(*i)), (Some(Some(_)), Some(Some(_))))).map(|i| 100.0 * self.drop[i]).collect();
        y.lean = pct(&mut lean, 0.5);
        *self = Bodies::default();
    }
}

/// Points of sustenance a unit of each good gives eaten the most filling known way (0 for what is not eaten).
pub fn food_points(w: &World) -> Vec<f32> {
    let mut pts = vec![0.0f32; w.codex.goods.len()];
    for pr in w.codex.practices.iter().filter(|p| w.codex.practice_known(p.id)) {
        let y: f32 = pr.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum();
        if let Some((g, q)) = pr.inputs.first() { if y > 0.0 { pts[g.ix()] = pts[g.ix()].max(y / q.max(1e-3)); } }
    }
    pts
}

/// Days of eating a person is judged fed over, and the share of their need they must have eaten in them.
pub const FED_DAYS: usize = 7;
pub const FED_SHARE: f32 = 0.9;

/// What each person ate against what their body drew, a day at a time, over the last `FED_DAYS` days (fewer at the
/// start of a run or of their life in town). Read once a day, at the same slot (`read`).
#[derive(Clone, Debug, Default)]
pub struct FedBook {
    /// By person: what they had eaten and drawn (`Mind::ate`, `life::drawn`) at the last read; the last days'
    /// (eaten, drawn), by read modulo `FED_DAYS`.
    last: Vec<(f32, f32)>,
    days: Vec<[(f32, f32); FED_DAYS]>,
    reads: usize,
}

impl FedBook {
    pub fn new(w: &World) -> FedBook {
        FedBook { last: w.persons.iter().map(|p| (p.mind.ate, life::drawn(w, p.id))).collect(), days: vec![[(0.0, 0.0); FED_DAYS]; w.persons.len()], reads: 0 }
    }
    /// A day's read: what each person present ate since the last read, and what they needed - the sustenance their
    /// body drew (`Codex::want_fall` a day, the same at every age, at the rate it falls for them: quickened by
    /// sickness, slowed by what curbs hunger). Returns each person's eaten over needed across the days kept (by id; 1
    /// for those not present).
    pub fn read(&mut self, w: &World) -> Vec<f32> {
        let n = w.persons.len();
        self.last.resize(n, (0.0, 0.0));
        self.days.resize(n, [(0.0, 0.0); FED_DAYS]);
        let k = self.reads % FED_DAYS;
        let mut out = vec![1.0f32; n];
        for p in w.persons.iter().filter(|p| p.present) {
            let (i, now) = (p.id.ix(), (p.mind.ate, life::drawn(w, p.id)));
            self.days[i][k] = (now.0 - self.last[i].0, now.1 - self.last[i].1);
            self.last[i] = now;
            let (ate, need) = self.days[i].iter().fold((0.0, 0.0), |a, d| (a.0 + d.0, a.1 + d.1));
            out[i] = if need > 0.0 { ate / need } else { 1.0 };
        }
        self.reads += 1;
        out
    }
}

/// The share of people present fed by what they ate (`FedBook::read`'s figures at `FED_SHARE`).
pub fn fed_share(w: &World, eaten: &[f32]) -> f32 {
    let (mut n, mut fed) = (0u32, 0u32);
    for p in w.persons.iter().filter(|p| p.present) { n += 1; fed += (eaten[p.id.ix()] >= FED_SHARE) as u32; }
    fed as f32 / n.max(1) as f32
}

/// Food made yesterday by firms' lines (their principal outputs) and food in firms' stock, in days of the drain.
fn food_at_firms(w: &World, pts: &[f32]) -> (f32, f32) {
    let drain = (w.present().len() as f32 * w.codex.want_fall[Want::Sustenance as usize]).max(1.0);
    let (mut made, mut held) = (0.0f32, 0.0f32);
    for f in w.firms.iter().filter(|f| f.open) {
        if let Some((g, _)) = f.lines.first().and_then(|l| w.codex.recipe(l.recipe).outputs.first()) { made += f.yesterday.produced * pts[g.ix()]; }
        for (g, q) in f.stock.iter().enumerate() { held += q * pts[g]; }
    }
    (made / drain, held / drain)
}

/// (Households short of a day's living in coin, the richest tenth's share of household coin.)
fn purses(w: &World) -> (f32, f32) {
    let col = w.stats.cost_of_living.max(0.01);
    let mut v: Vec<f32> = Vec::new();
    let mut poor = 0u32;
    for h in w.households.iter().filter(|h| h.members.iter().any(|m| w.persons[m.ix()].present)) {
        if h.money < col * h.members.len() as f32 { poor += 1; }
        v.push(h.money.max(0.0));
    }
    v.sort_by(|a, b| b.total_cmp(a));
    let all: f32 = v.iter().sum();
    let top: f32 = v.iter().take(v.len().div_ceil(10)).sum();
    (poor as f32 / v.len().max(1) as f32, top / all.max(1e-6))
}

/// Goods some way of eating uses up (services excepted).
pub fn food_goods(w: &World) -> Vec<bool> {
    let mut v = vec![false; w.codex.goods.len()];
    for p in &w.codex.practices {
        if !p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0) { continue; }
        for (g, _) in &p.inputs { if w.codex.good(*g).class != GoodClass::Service { v[g.ix()] = true; } }
    }
    v
}

/// The columns of `Year::unfed`: people; unfed; of the unfed, near the line (ate 80% of their need or more), ate
/// under half of it, with hunger quickened (sick), children, small children (under 6), elders, roofless, toiled
/// eight hours or more today, adults of working age with no engagement, a helping in the larder now, a day's food
/// in the larder now, the larder bare at 13:00 (under a tenth of a day's food), fed by the level of sustenance
/// (`level_now`), and the feeding practices done today (0, 1, 2, 3 or more); then the same count of practices for
/// the fed.
pub const UNFED_COLS: [&str; 23] = ["people", "unfed", "near", "half", "sick", "child", "small", "elder", "roofless", "toil8h", "idle", "larder", "lday", "bare13", "level", "ate0", "ate1", "ate2", "ate3+", "fed:ate0", "fed:ate1", "fed:ate2", "fed:ate3+"];

/// One day's reading into `Year::unfed`, at the slot fed is read at; `eaten` is `FedBook::read`'s, `bare` whether
/// each person's larder was bare at 13:00.
fn unfed_day(w: &World, eaten: &[f32], bare: &[bool], t: &mut [[u32; UNFED_COLS.len()]; 3]) {
    let (day, col, f0) = (w.day(), w.stats.cost_of_living.max(0.1), UNFED_COLS.len() - 8);
    for p in w.persons.iter().filter(|p| p.present) {
        let hh = &w.households[p.household.ix()];
        let band = (hh.money >= 4.0 * col * hh.members.len() as f32) as usize;
        let e = eaten[p.id.ix()];
        let (ate, larder, toil) = life::meals_today(w, p.id);
        let ate = ate.min(3) as usize;
        let age = p.age_on(day);
        let idle = (ADULT_AGE..ELDER_AGE).contains(&age) && p.jobs.is_empty();
        let flags = [e >= 0.8, e < 0.5, p.want_rate(Want::Sustenance, w.slot) > 1.05, age < ADULT_AGE, age < 6.0, age >= ELDER_AGE, hh.housing == Housing::Rough, toil >= 8 * SLOTS_PER_HOUR as u16, idle, larder, life::larder_days(w, p.household) >= 1.0, bare.get(p.id.ix()).copied().unwrap_or(false), life::fed(w, p.id) >= 1.0];
        let fed = e >= FED_SHARE;
        for (b, on) in [(band, !fed), (2, true)] {
            if !on { continue; }
            let r = &mut t[b];
            r[0] += 1;
            r[1] += !fed as u32;
            for (k, f) in flags.iter().enumerate() { r[2 + k] += *f as u32; }
            r[f0 + ate] += 1;
        }
        if fed { t[band][0] += 1; t[band][f0 + 4 + ate] += 1; }
    }
}

/// The columns of `Year::roof`: people; without a lasting roof; of those, by how their spell began - at the
/// founding, a new household (formed or come), evicted (a lease in arrears), a lease left, the building fell, their
/// own home sold (or otherwise passed to others), put out by hosts, hosts lost their roof, their own home left; then holding bare land of their own, able to rent
/// (by a landlord's test) the cheapest dwelling on offer, unfed, small children (under 4), in a hut-less codex; then
/// a day: dwellings standing empty, dwellings standing, households, households without a lasting roof; buildings
/// finished so far; dwellings going up by their households' own hands, a day.
pub const ROOF_COLS: [&str; 22] = ["people", "rough", "found", "new", "evict", "left", "fell", "sold", "putout", "hostgone", "leftown", "land", "canrent", "unfed", "kids", "nohut", "vacant", "dwell", "hh", "roughhh", "built", "hsites"];

/// One day's reading into `Year::roof`; `memo` holds each household's housing as last seen (kind, cause, in arrears).
fn roof_day(w: &World, eaten: &[f32], memo: &mut Vec<(u8, u8, bool, u32)>, t: &mut [f32; ROOF_COLS.len()], first: bool) {
    memo.resize(w.households.len(), (0, 0, false, 0));
    let day = w.day();
    let dwelling = |u: &Unit| u.kind == UnitKind::Dwelling && w.buildings[u.building.ix()].standing;
    let vacant: Vec<f32> = w.units.iter().filter(|u| dwelling(u) && u.tenure == Tenure::Vacant).map(|u| u.ask).collect();
    let cheapest = vacant.iter().copied().filter(|a| *a > 0.0).fold(f32::MAX, f32::min);
    t[16] += vacant.len() as f32;
    t[17] += w.units.iter().filter(|u| dwelling(u)).count() as f32;
    let hut = w.codex.buildings.iter().any(|b| b.class == crate::codex::BuildingClass::Dwelling && b.quality < 0.4 && b.units_per_10 <= 1.0);
    for (i, hh) in w.households.iter().enumerate() {
        let here: Vec<&Person> = hh.members.iter().map(|m| &w.persons[m.ix()]).filter(|p| p.present).collect();
        if here.is_empty() { continue; }
        t[18] += 1.0;
        let (kind, arrears, b) = match hh.housing {
            Housing::Unit { unit } => { let b = w.units[unit.ix()].building.0; match w.units[unit.ix()].tenure { Tenure::Lease { arrears, .. } => (1, arrears > 0.0, b), _ => (2, false, b) } }
            Housing::Guest { .. } => (3, false, 0),
            Housing::Nightly { .. } | Housing::Rough => (4, false, 0),
        };
        let (pk, pc, parr, pb) = memo[i];
        let cause = if kind != 4 { 0 } else if pk == 4 { pc } else { match pk {
            0 => if first { 2 } else { 3 },
            1 | 2 => if !w.buildings[pb as usize].standing { 6 } else if parr { 4 } else if pk == 1 { 5 } else if w.buildings[pb as usize].owner == Owner::Household(HouseholdId(i as u32)) { 10 } else { 7 },
            3 => 8,
            _ => 10,
        } };
        memo[i] = (kind, cause, arrears, b);
        t[0] += here.len() as f32;
        if kind != 4 { continue; }
        let n = here.len() as f32;
        t[19] += 1.0;
        t[1] += n;
        t[cause as usize] += n;
        if hh.holdings.parcels.iter().any(|p| w.parcels[p.ix()].building.is_none()) { t[11] += n; }
        let income: f32 = here.iter().filter(|p| p.age_on(day) >= ADULT_AGE).map(|p| p.income.avg).sum();
        if cheapest < f32::MAX && (income * 0.6 >= cheapest || hh.money >= cheapest * 21.0) { t[12] += n; }
        t[13] += here.iter().filter(|p| eaten[p.id.ix()] < FED_SHARE).count() as f32;
        t[14] += here.iter().filter(|p| p.age_on(day) < 4.0).count() as f32;
        if !hut { t[15] += n; }
    }
    t[20] = w.housing.tally.built as f32;
    t[21] += w.housing.sites.iter().filter(|s| s.hands).count() as f32;
}

/// Share of people present fed by the level of their sustenance (`life::fed` at 1, the rule a night's sleep mends
/// by: sustenance now, or on average over the day so far, at 40 or above): `Year::level`, beside `fed`.
pub fn level_now(w: &World) -> f32 {
    let (mut n, mut fed) = (0u32, 0u32);
    for p in w.persons.iter().filter(|p| p.present) {
        n += 1;
        if life::fed(w, p.id) >= 1.0 { fed += 1; }
    }
    fed as f32 / n.max(1) as f32
}

/// Yesterday's sales of the given goods at their prices, against the same at break-even (0 if none sold).
pub fn price_over_breakeven(w: &World, be: &[f32], which: &[bool]) -> f32 {
    let (mut pv, mut bv) = (0.0f32, 0.0f32);
    for g in 0..w.codex.goods.len() {
        let q = w.stats.sold.get(g).copied().unwrap_or(0.0);
        let b = be.get(g).copied().unwrap_or(0.0);
        if !which.get(g).copied().unwrap_or(false) || q <= 0.0 || b <= 0.0 { continue; }
        pv += q * w.stats.price.get(g).copied().unwrap_or(0.0);
        bv += q * b;
    }
    if bv > 0.0 { pv / bv } else { 0.0 }
}

/// Each good's break-even at the founding (the budget's, on the mean day; the base price where it has none).
pub fn breakeven(w: &World) -> Vec<f32> {
    let b = budget::reckon(w);
    w.codex.goods.iter().map(|g| b.prices.iter().find(|x| x.name == g.name).map(|x| x.mean).unwrap_or(g.base_price)).collect()
}

/// Found a town of `population` on `seed` and live it `days` days, a row a year (a last part-year included).
/// `each` is called with each finished year as it comes (for printing as it goes).
pub fn run(seed: u64, population: u32, days: u32, each: impl FnMut(&Year)) -> Vec<Year> {
    let luck = std::env::var("HEALTH_LUCK").ok().and_then(|s| s.parse::<u64>().ok());
    run_town(found(seed, population, false), luck, days, each)
}

/// A town to judge: generated on the seed, or (`reference`) the reference codex's town founded on the seed's land
/// and people (`codex::reference`), through the same founding either way.
pub fn found(seed: u64, population: u32, reference: bool) -> World {
    let settings = Settings { population, ..Settings::default() };
    if reference { worldgen::found(crate::codex::reference::land(), seed, &settings) } else { worldgen::generate(seed, &settings) }
}

/// Everything the codex holds known from the founding (`--known all`): the bands with every recipe, practice and
/// building of their codex open to them, for seeing what they make of more than foraging (`research::discover`).
pub fn know_all(w: &mut World) {
    for t in 0..w.codex.techs.len() { crate::research::discover(w, TechId(t as u16), None); }
}

/// A town with no capital to start from, for the rule that survival must not need it: every private firm shut at
/// the founding (`shut`: their stock and premises pass to their owners, as any closing does), or (`broke`) every
/// purse and every private till emptied, the coin lost to the world.
pub fn strip(w: &mut World, how: &str) {
    let firms: Vec<FirmId> = w.firms.iter().filter(|f| f.open && !f.is_agency()).map(|f| f.id).collect();
    match how {
        "shut" => for f in firms { crate::economy::close_firm(w, f, "shut at the founding"); },
        "broke" => {
            for f in firms { let c = w.firms[f.ix()].cash; w.sink(Owner::Firm(f), c, Door::Loss); }
            for h in 0..w.households.len() { let c = w.households[h].money; w.sink(Owner::Household(HouseholdId(h as u32)), c, Door::Loss); }
        }
        _ => {}
    }
}

/// Live a founded town `days` days, a line a year. `luck` turns the town's dice to another stream after the
/// founding: the same town with other luck, for telling a change's effect from noise.
pub fn run_town(mut w: World, luck: Option<u64>, days: u32, mut each: impl FnMut(&Year)) -> Vec<Year> {
    if let Some(k) = luck { w.luck ^= k.wrapping_mul(0x9E37_79B9_7F4A_7C15); }
    let food = food_goods(&w);
    let be = breakeven(&w);
    let mut out: Vec<Year> = Vec::new();
    let mut y = Year::default();
    let (mut fed_sum, mut pbe_sum, mut pbe_n, mut n) = (0.0f32, 0.0f32, 0u32, 0u32);
    let mut net0 = 0.0f64;
    let (mut made_sum, mut held_sum) = (0.0f32, 0.0f32);
    let pts = food_points(&w);
    let mut prev: Vec<f32> = Vec::new();
    capacity_day(&w, &food, w.day(), &mut prev, &mut [0.0; 16]);
    let mut memo: Vec<(u8, u8, bool, u32)> = Vec::new();
    roof_day(&w, &vec![1.0; w.persons.len()], &mut memo, &mut [0.0; ROOF_COLS.len()], true);
    let mut book = FedBook::new(&w);
    let mut level_sum = 0.0f32;
    let mut bare: Vec<bool> = Vec::new();
    let mut bodies = Bodies::default();
    let mut deal_next = w.agree.next;
    let band = w.households.iter().all(|h| h.money <= 0.0) && !w.firms.iter().any(|f| f.open && !f.is_agency());
    w.life.gifts = Some(Vec::new());
    let need = w.codex.want_fall[Want::Sustenance as usize].max(1e-3);
    let mut tally0 = w.agree.tally;
    let mut breaks_seen = w.agree.breaks.len();
    for day in 0..days {
        if day % DAYS_PER_YEAR as u32 == 0 {
            let pop = w.present().len() as u32;
            y = Year { year: day / DAYS_PER_YEAR as u32 + 1, pop0: pop, pop_min: pop, pop_max: pop, ..Default::default() };
            (y.entered, y.exited, y.grew, y.loans) = (w.econ.founded, w.econ.closed, w.econ.expanded, w.loans.len() as u32);
            tally0 = w.agree.tally;
            (fed_sum, level_sum, pbe_sum, pbe_n, n) = (0.0, 0.0, 0.0, 0, 0);
            net0 = w.flows.net();
            (made_sum, held_sum) = (0.0, 0.0);
        }
        let start = w.slot;
        let d0 = w.day();
        if day % DAYS_PER_YEAR as u32 == 0 { y.cap[0] = prev.iter().sum(); }
        for _ in 0..SLOTS_PER_DAY {
            if w.slot % SLOTS_PER_DAY == 52 { bare = w.persons.iter().map(|p| p.present && life::larder_days(&w, p.household) < 0.1).collect(); }
            if w.slot % SLOTS_PER_DAY == READ_SLOT {
                let eaten = book.read(&w);
                fed_sum += fed_share(&w, &eaten);
                level_sum += level_now(&w);
                for p in w.persons.iter().filter(|p| p.present) { y.cross[2 * (eaten[p.id.ix()] >= FED_SHARE) as usize + (life::fed(&w, p.id) >= 1.0) as usize] += 1; }
                unfed_day(&w, &eaten, &bare, &mut y.unfed);
                for (g, why) in w.life.gifts.iter().flatten().map(|x| (x.2, x.4)) { y.moved_goods[why as usize][class_ix(&w, g)] += 1.0; }
                for a in w.agree.open.iter().filter(|a| a.id >= deal_next) {
                    y.deal_goods[a.kind as usize][class_ix(&w, a.good)] += 1.0;
                    if a.kind != crate::agree::Kind::Work { continue; }
                    let made = w.persons.iter().find_map(|p| match p.mind.intent { life::Intent::Help { recipe, deal, .. } if deal == a.id => w.codex.recipe(recipe).outputs.first().map(|o| o.0), _ => None });
                    if let Some(g) = made { y.stint_goods[class_ix(&w, g)] += 1.0; }
                }
                deal_next = w.agree.next;
                share_day(&mut w, &eaten, &pts, need, &mut y.share, &mut y.moved);
                roof_day(&w, &eaten, &mut memo, &mut y.roof, false);
            }
            engine::step(&mut w);
        }
        n += 1;
        break_day(&w, breaks_seen, &mut y.breaks);
        breaks_seen = w.agree.breaks.len();
        if day % 7 == 0 || (day + 1) % DAYS_PER_YEAR as u32 == 0 { bodies.read(&w); }
        if day % 7 == 0 { close_week(&w, &mut y.close); }
        for c in w.chronicle.iter().rev().take_while(|c| c.slot >= start).filter(|c| c.kind == "people" && c.text.ends_with("died of hunger.")) {
            y.hunger += 1;
            let Some(p) = c.persons.first().and_then(|p| w.persons.get(p.ix())) else { continue };
            let left: Vec<&Person> = w.households[p.household.ix()].members.iter().map(|m| &w.persons[m.ix()]).filter(|m| m.present).collect();
            let mass: Vec<f32> = left.iter().map(|m| 1.0 - m.body.wasted).collect();
            y.starved.push((w.day(), p.age_on(w.day()), left.len() as u32, left.iter().filter(|m| m.age_on(w.day()) >= ADULT_AGE).count() as u32, life::larder_days(&w, p.household),
                mass.iter().copied().fold(1.0, f32::min), mass.iter().sum::<f32>() / mass.len().max(1) as f32));
        }
        y.exposure += w.chronicle.iter().rev().take_while(|c| c.slot >= start).filter(|c| c.kind == "people" && c.text.ends_with("died of exposure.")).count() as u32;
        capacity_day(&w, &food, d0, &mut prev, &mut y.cap);
        let (m, h) = food_at_firms(&w, &pts);
        made_sum += m;
        held_sum += h;
        let pbe = price_over_breakeven(&w, &be, &food);
        if pbe > 0.0 { pbe_sum += pbe; pbe_n += 1; }
        let pop = w.present().len() as u32;
        y.pop_min = y.pop_min.min(pop);
        y.pop_max = y.pop_max.max(pop);
        if let Some(h) = w.history.last() { y.deaths += h.deaths; y.births += h.births; y.came += h.arrivals; y.left += h.departures; }
        if (day + 1) % DAYS_PER_YEAR as u32 == 0 || day + 1 == days {
            y.fed = fed_sum / n.max(1) as f32;
            y.level = level_sum / n.max(1) as f32;
            for (k, (a, b)) in w.agree.tally.iter().zip(tally0.iter()).enumerate() { y.deals[k] = [a.made - b.made, a.due - b.due, a.kept - b.kept, a.broken - b.broken, a.lapsed - b.lapsed]; }
            let here: Vec<&Person> = w.persons.iter().filter(|p| p.present).collect();
            let m = here.len().max(1) as f32;
            let c: Vec<(f32, f32)> = here.iter().map(|p| crate::npu::standing_coefs(&w, p.id)).collect();
            y.standing = [here.iter().map(|p| p.memory.regard).sum::<f32>() / m, here.iter().map(|p| p.memory.regard).fold(f32::INFINITY, f32::min),
                here.iter().map(|p| p.memory.trusted).sum::<f32>() / m, crate::agree::prior(&w), crate::agree::prior_good(&w),
                c.iter().map(|x| x.0).sum::<f32>() / m, c.iter().map(|x| x.1).sum::<f32>() / m, crate::agree::typical(&w)];
            y.features = crate::npu::value_size(&w);
            y.pbe = pbe_sum / pbe_n.max(1) as f32;
            y.firms = w.firms.iter().filter(|f| f.open).count() as u32;
            y.cap[1] = prev.iter().sum();
            for k in 7..16 { y.cap[k] /= n.max(1) as f32; }
            (y.entered, y.exited, y.grew, y.loans) = (w.econ.founded - y.entered, w.econ.closed - y.exited, w.econ.expanded - y.grew, w.loans.len() as u32 - y.loans);
            y.banks = w.econ.banks.len() as u32;
            y.wage = w.stats.median_wage;
            y.idle = w.stats.unemployment;
            y.wellbeing = w.stats.mean_wellbeing;
            y.coin_hh = w.households.iter().map(|h| h.money).sum();
            y.coin_firms = w.firms.iter().map(|f| f.cash).sum();
            y.coin_state = w.polity.jurisdictions.iter().map(|j| j.treasury).sum();
            y.coin_in = (w.flows.net() - net0) as f32;
            (y.poor, y.top10) = purses(&w);
            y.unearned = w.persons.iter().filter(|p| p.present).map(|p| p.income.unearned_avg).sum();
            y.earned = w.persons.iter().filter(|p| p.present).map(|p| p.income.avg).sum::<f32>() - y.unearned;
            y.made = made_sum / n.max(1) as f32;
            y.held = held_sum / n.max(1) as f32;
            y.money = std::mem::take(&mut w.ledger.rows).into_iter().collect();
            y.carry = carrying(&w);
            bodies.close(&mut y);
            y.band = band;
            each(&y);
            out.push(y.clone());
        }
    }
    out
}

/// What fails, year by year (empty: the town passes). The founding is the people present on the first morning
/// (`_start`, what was asked for, may differ from what the land was founded with). For every year after the first:
///
/// * (a) no collapse: never fewer than three quarters of the founding at a day's end;
/// * (b) deaths of hunger and of exposure at most 1% of the people a year;
/// * (c) fed at least 0.90, and no more people at any day's end than the year began with and its births since
///   (people come into the world only by being born: growth as fast as births allow is never a failure);
/// * food p/be at most twice year one's and not rising over the last three years (where food is sold at all).
///
/// The land's carrying capacity (`Year::carry`) is reported, never judged: there is no limit on how many people
/// there may be, and what the land can feed changes with what people know.
pub fn verdict(years: &[Year], start: u32) -> Vec<String> { verdict_as(years, start, years.first().is_some_and(|y| y.band)) }

/// `verdict`, by the bands' health bar (`by_health`) or by fed (the bar for towns not founded as bands, and the
/// bands' own before the user's change; kept to set beside it). By health, in place of (c)'s fed share:
///
/// * the median grown person's greatest fall in weight within the year at most `LEAN_MOST` percent;
/// * mean adult BMI within `BMI_MEAN`, its 10th percentile at least `BMI_P10`;
/// * adult BMI, season by season, not below the year before's by more than `DRIFT_MOST` percent on the mean;
/// * hunger deaths, over the years after the first, at most `HUNGER_SHARE` of deaths of any cause.
pub fn verdict_as(years: &[Year], _start: u32, by_health: bool) -> Vec<String> {
    let mut fails = Vec::new();
    let Some(first) = years.first() else { return vec!["no years lived".into()] };
    let lo = first.pop0 as f32 * 0.75;
    for (i, y) in years.iter().enumerate().skip(1) {
        if !by_health && y.fed < 0.90 { fails.push(format!("year {}: fed {:.3} < 0.90", y.year, y.fed)); }
        if by_health {
            if y.lean > LEAN_MOST { fails.push(format!("year {}: median adult lost {:.1}% of body weight in the lean season > {LEAN_MOST}%", y.year, y.lean)); }
            if y.bmi_all.0 < BMI_MEAN.0 || y.bmi_all.0 > BMI_MEAN.1 || y.bmi_all.1 < BMI_P10 { fails.push(format!("year {}: adult BMI mean {:.1}, p10 {:.1} (bar {}-{}, p10 {BMI_P10})", y.year, y.bmi_all.0, y.bmi_all.1, BMI_MEAN.0, BMI_MEAN.1)); }
            let before = &years[i - 1];
            let d: Vec<f32> = y.bmi.iter().zip(&before.bmi).filter(|(a, b)| a.2 > 0 && b.2 > 0 && b.0 > 0.0).map(|(a, b)| 100.0 * (a.0 / b.0 - 1.0)).collect();
            let drift = d.iter().sum::<f32>() / d.len().max(1) as f32;
            if drift < -DRIFT_MOST { fails.push(format!("year {}: adult BMI {:.1}% below the year before's, season by season", y.year, -drift)); }
        }
        if (y.hunger + y.exposure) as f32 > 0.01 * y.pop0 as f32 { fails.push(format!("year {}: {} hunger and {} exposure deaths > 1% of {}", y.year, y.hunger, y.exposure, y.pop0)); }
        if (y.pop_min as f32) < lo { fails.push(format!("year {}: population fell to {} < {:.0}", y.year, y.pop_min, lo)); }
        if y.pop_max > y.pop0 + y.births + y.came { fails.push(format!("year {}: {} people, more than {} and {} born", y.year, y.pop_max, y.pop0, y.births)); }
        if y.pbe > 2.0 * first.pbe { fails.push(format!("year {}: food p/be {:.2} > twice year one's {:.2}", y.year, y.pbe, first.pbe)); }
    }
    if by_health {
        let (hunger, deaths) = years.iter().skip(1).fold((0u32, 0u32), |a, y| (a.0 + y.hunger, a.1 + y.deaths));
        if hunger as f32 > HUNGER_SHARE * deaths as f32 { fails.push(format!("{hunger} hunger deaths of {deaths} deaths after year 1 > {:.0}%", 100.0 * HUNGER_SHARE)); }
    }
    if years.len() >= 4 {
        let last = &years[years.len() - 3..];
        let mean = last.iter().map(|y| y.pbe).sum::<f32>() / 3.0;
        // Least-squares slope over x = -1, 0, 1.
        let slope = (last[2].pbe - last[0].pbe) / 2.0;
        if slope > 0.05 * mean { fails.push(format!("food p/be rising over the last three years: {:.2} {:.2} {:.2} ({:+.1}% a year)", last[0].pbe, last[1].pbe, last[2].pbe, 100.0 * slope / mean.max(1e-6))); }
    }
    fails
}

/// The people the land could feed a year round, by what it renews and the ways of getting food known now: for each
/// resource, what all the land holding it regains a day (`ResourceDef::renewal` a tile), turned into sustenance by the
/// best known way from it to a meal - a recipe drawing on it whose output (or output of a known recipe one step on,
/// as from grain to bread) some known way of eating uses, the recipe's mean over the seasons - over what a person
/// draws a day. A diagnostic: it changes with what is known, and nothing in the town reads it.
pub fn carrying(w: &World) -> f32 {
    let c = &w.codex;
    let pts = food_points(w);
    let mean_season = |r: &crate::codex::Recipe| if r.season.is_empty() { 1.0 } else { r.season.iter().sum::<f32>() / r.season.len() as f32 };
    // Sustenance per unit of each good, eaten as it is or by one known recipe more.
    let mut per = pts.clone();
    for r in c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.site.is_none() && r.inputs.len() == 1) {
        let (g, q) = r.inputs[0];
        let v: f32 = r.outputs.iter().map(|(o, n)| pts[o.ix()] * n).sum::<f32>() * mean_season(r) / q.max(1e-6);
        if v > per[g.ix()] { per[g.ix()] = v; }
    }
    let mut total = 0.0f32;
    for res in &c.resources {
        if res.renewal <= 0.0 { continue; }
        let tiles: f32 = w.parcels.iter().filter_map(|p| p.deposit_cap(res.id)).map(|cap| crate::codex::gen::planner::deposit_tiles(c, res.id, cap)).sum();
        let best = c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.site.is_some_and(|(x, _)| x == res.id))
            .map(|r| { let (_, draw) = r.site.unwrap(); r.outputs.iter().map(|(o, n)| per[o.ix()] * n).sum::<f32>() * mean_season(r) / draw.max(1e-6) })
            .fold(0.0f32, f32::max);
        total += tiles * res.renewal * best;
    }
    total / c.want_fall[Want::Sustenance as usize].max(1e-6)
}

/// One day's food-making capacity into `cap` (see `Year::cap`); `prev` holds each firm's food stations as last seen.
fn capacity_day(w: &World, food: &[bool], today: i32, prev: &mut Vec<f32>, cap: &mut [f32; 16]) {
    prev.resize(w.firms.len(), 0.0);
    let doy = (today.max(0) as u32) % DAYS_PER_YEAR;
    for f in &w.firms {
        let lines: Vec<_> = if f.open { f.lines.iter().filter(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|(g, _)| food.get(g.ix()).copied().unwrap_or(false))).collect() } else { Vec::new() };
        let cur: f32 = lines.iter().map(|l| l.stations as f32).sum();
        let p = prev[f.id.ix()];
        if !f.open && p > 0.0 { cap[if f.ext.closed_why.contains("pay its way") { 4 } else { 5 }] += p; }
        else if cur > p && p == 0.0 && today - f.founded_day < 28 { cap[2] += cur; }
        else if cur > p { cap[3] += cur - p; }
        else if cur < p { cap[6] += p - cur; }
        prev[f.id.ix()] = cur;
        for l in lines {
            let r = w.codex.recipe(l.recipe);
            let s = l.stations as f32;
            let hands = f.staff.iter().filter(|q| w.persons[q.ix()].jobs.iter().any(|e| e.firm == f.id && e.skill == r.labour[0].0 && e.terms.works_on(today))).count() as f32;
            let lb = f.ext.lines.iter().find(|b| b.recipe == l.recipe && b.site == l.site);
            let made: f32 = lb.map(|b| b.batches.iter().zip(b.batch_day.iter()).filter(|(_, d)| **d == today).map(|(x, _)| *x).sum()).unwrap_or(0.0);
            cap[13] += made;
            let m = hands.min(s);
            cap[8] += s - m;
            if made > 0.0 {
                cap[7] += m;
                // Working, but slowed for want of tools, or short of a full day's inputs or land.
                let cover = r.tools.iter().map(|(g, q)| f.has(*g) / (q * s.max(1.0)).max(1e-6)).fold(1.0f32, f32::min).clamp(0.0, 1.0);
                cap[14] += m * 0.7 * (1.0 - cover);
                let full = m * crate::economy::book::hours_a_day(&crate::economy::book::standard_terms(w, r, None)) / crate::economy::book::batch_hours(r).0.max(1e-3);
                let parcel = w.buildings[l.site.ix()].parcel;
                if r.inputs.iter().any(|(g, q)| f.has(*g) + made * q * w.codex.thrift(r.id, *g) < full * q * w.codex.thrift(r.id, *g)) || r.site.is_some_and(|(res, per)| w.parcels[parcel.ix()].deposit(res) + made * per < full * per) { cap[15] += m; }
                continue;
            }
            let parcel = w.buildings[l.site.ix()].parcel;
            let k = if crate::economy::book::season_on(w, r, doy) < 0.05 { 9 }
                else if r.site.is_some_and(|(res, per)| per > 0.0 && w.parcels[parcel.ix()].deposit(res) < per) { 10 }
                else if r.inputs.iter().any(|(g, q)| f.has(*g) < q * w.codex.thrift(r.id, *g)) { 11 } else { 12 };
            cap[k] += m;
        }
    }
}

/// The capacity table (`show capacity`), a line a year.
pub fn capacity_header() -> String {
    format!("{:>4} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} | {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>7} {:>6} {:>6}", "year", "st0", "st1", "+entry", "+grow", "-loss", "-shut", "-lines", "work", "nohand", "season", "land", "inputs", "other", "batches", "tools", "short")
}
pub fn capacity_line(y: &Year) -> String {
    let c = &y.cap;
    format!("{:>4} {:>6.0} {:>6.0} {:>6.0} {:>6.0} {:>6.0} {:>6.0} {:>6.0} | {:>6.1} {:>6.1} {:>6.1} {:>6.1} {:>6.1} {:>6.1} {:>7.1} {:>6.1} {:>6.1}", y.year, c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], c[8], c[9], c[10], c[11], c[12], c[13], c[14], c[15])
}

/// The table, a line a year.
pub fn header() -> String {
    format!("{:>4} {:>6} {:>6} {:>6} {:>5} {:>5} {:>5} {:>6} {:>5} {:>4} {:>4} {:>4} {:>5} {:>3} {:>6} {:>5} {:>6} {:>5} {:>5} {:>5} {:>5} {:>7} {:>7} {:>7} {:>7} {:>5} {:>5} {:>5} {:>5} {:>7} {:>7} {:>5}", "year", "fed", "level", "hunger", "pop0", "min", "max", "p/be", "firms", "new", "shut", "grew", "loans", "bk", "wage", "idle", "wellb", "died", "born", "came", "left", "hh$", "firm$", "state$", "in$", "poor", "top10", "made", "held", "earned", "unearnd", "earn%")
}
pub fn line(y: &Year) -> String {
    format!("{:>4} {:>6.3} {:>6.3} {:>6} {:>5} {:>5} {:>5} {:>6.2} {:>5} {:>4} {:>4} {:>4} {:>5} {:>3} {:>6.2} {:>5.2} {:>6.3} {:>5} {:>5} {:>5} {:>5} {:>7.0} {:>7.0} {:>7.0} {:>+7.0} {:>5.2} {:>5.2} {:>5.2} {:>5.1} {:>7.0} {:>7.0} {:>5.2}", y.year, y.fed, y.level, y.hunger, y.pop0, y.pop_min, y.pop_max, y.pbe, y.firms, y.entered, y.exited, y.grew, y.loans, y.banks, y.wage, y.idle, y.wellbeing, y.deaths, y.births, y.came, y.left, y.coin_hh, y.coin_firms, y.coin_state, y.coin_in, y.poor, y.top10, y.made, y.held, y.earned, y.unearned, y.earned / (y.earned + y.unearned).max(1e-6))
}

/// Grown bodies, a line a year (`Year::bmi`, `gain`, `fell`): hunger deaths; BMI by season, mean and 10th
/// percentile; weight change over the year in percent, mean and 10th and 90th percentiles; share of person-weeks
/// in which weight fell.
/// One day's reading into `Year::share`: the gifts since the last, as the houses stand now.
fn share_day(w: &mut World, eaten: &[f32], pts: &[f32], need: f32, t: &mut [f32; 8], by: &mut [[f32; 6]; 6]) {
    let gifts = w.life.gifts.as_mut().map(std::mem::take).unwrap_or_default();
    let house = |h: HouseholdId| {
        let m: Vec<f32> = w.households[h.ix()].members.iter().filter(|m| w.persons[m.ix()].present).map(|m| eaten.get(m.ix()).copied().unwrap_or(0.0)).collect();
        (m.iter().sum::<f32>() / m.len().max(1) as f32, life::larder_days(w, h))
    };
    for (from, into, g, q, why) in gifts {
        let (fa, fl) = house(from);
        let (ia, il) = house(into);
        let days = q * pts.get(g.ix()).copied().unwrap_or(0.0) / need;
        let m = &mut by[why as usize];
        m[0] += 1.0;
        m[1] += days;
        m[2] += fa;
        m[3] += ia;
        m[4] += fl;
        m[5] += il;
        if !matches!(why, life::Moved::Gift | life::Moved::Asked) { continue; }
        t[0] += 1.0;
        t[1] += (why == life::Moved::Asked) as u8 as f32;
        t[2] += days;
        t[3] += fa;
        t[4] += ia;
        t[5] += fl;
        t[6] += il;
    }
    t[7] += w.persons.iter().filter(|p| p.present).count() as f32;
}

/// The day's promises broken into `Year::breaks`: those broken today, and those broken thirty days ago as they now
/// stand.
fn break_day(w: &World, from: usize, t: &mut [f32; 8]) {
    for b in &w.agree.breaks[from.min(w.agree.breaks.len())..] {
        t[0] += 1.0;
        t[1] += b.trust.0;
        t[2] += b.trust.1;
        t[3] += b.regard.0;
        t[4] += b.regard.1;
    }
    let then = w.day() - 30;
    for b in w.agree.breaks.iter().filter(|b| b.day == then) {
        t[5] += 1.0;
        t[6] += w.persons[b.who.ix()].memory.regard;
        t[7] += w.persons.iter().filter(|p| p.present && p.memory.find(b.who).is_some_and(|r| r.own[1] + r.heard[1] > 0.0)).count() as f32;
    }
}

/// The year's goods handed between houses by why, a line each (those that moved any).
pub fn moved_lines(y: &Year) -> Vec<String> {
    life::MOVED.iter().enumerate().filter(|(k, _)| y.moved[*k][0] > 0.0).map(|(k, m)| {
        let s = &y.moved[k];
        let n = s[0].max(1.0);
        format!("{:>4} {:<7} helpings {:>6.0}  moved {:>7.1} days of need ({:.2}% of need)  from houses that ate {:.2} larder {:>5.1} d  to houses that ate {:.2} larder {:>5.1} d",
            y.year, format!("{m:?}").to_lowercase(), s[0], s[1], 100.0 * s[1] / y.share[7].max(1.0), s[2] / n, s[4] / n, s[3] / n, s[5] / n)
    }).collect()
}

/// Classes of good, in the order the reports give them.
pub const CLASSES: [GoodClass; 6] = [GoodClass::Raw, GoodClass::Material, GoodClass::Consumable, GoodClass::Durable, GoodClass::Tool, GoodClass::Service];
fn class_ix(w: &World, g: GoodId) -> usize { CLASSES.iter().position(|c| *c == w.codex.good(g).class).unwrap_or(0) }

/// The year's agreements and goods handed between houses by the class of good, a line.
pub fn goods_line(y: &Year) -> String {
    let row = |r: &[f32; 6]| r.iter().map(|x| format!("{x:.0}")).collect::<Vec<_>>().join("/");
    let deals: Vec<String> = crate::agree::KINDS.iter().enumerate().map(|(i, k)| format!("{} {}", k.name(), row(&y.deal_goods[i]))).collect();
    let moved: Vec<String> = life::MOVED.iter().enumerate().filter(|(k, _)| y.moved_goods[*k].iter().any(|x| *x > 0.0)).map(|(k, m)| format!("{} {}", format!("{m:?}").to_lowercase(), row(&y.moved_goods[k]))).collect();
    format!("{:>4} made: {}; stints making {} | handed: {} | value features {} ({} kits)", y.year, deals.join("; "), row(&y.stint_goods), moved.join("; "), y.features.0, y.features.1)
}

/// The year's agreements and broken promises, a line.
pub fn deals_line(y: &Year) -> String {
    let k: Vec<String> = crate::agree::KINDS.iter().enumerate().map(|(i, x)| { let d = &y.deals[i]; format!("{}: made {:.0} due {:.0} kept {:.1} broken {:.1} lapsed {:.0}", x.name(), d[0], d[1], d[2], d[3], d[4]) }).collect();
    let b = &y.breaks;
    let n = b[0].max(1.0);
    let m = b[5].max(1.0);
    format!("{:>4} {}  | broken {:.0}: wronged's trust {:.2} -> {:.2}, standing {:+.2} -> {:+.2}; 30 days on ({:.0}) standing {:+.2}, known to {:.1}  | regard mean {:+.2} least {:+.2}, trusted {:.2}; a promise kept {:.2}, a deed good {:.2}; worth of regard {:+.4}, of trust {:+.4}; a deed as deeds go {:.4}",
        y.year, k.join("; "), b[0], b[1] / n, b[2] / n, b[3] / n, b[4] / n, b[5], b[6] / m, b[7] / m, y.standing[0], y.standing[1], y.standing[2], y.standing[3], y.standing[4], y.standing[5], y.standing[6], y.standing[7])
}

/// One week's reading into `Year::close`.
fn close_week(w: &World, t: &mut [f32; 10]) {
    for p in w.persons.iter().filter(|p| p.present) {
        let parent_of = |c: &Person, q: PersonId| c.mother == Some(q) || c.father == Some(q);
        for h in w.households.get(p.household.ix()).into_iter().flat_map(|h| h.members.iter()) {
            let Some(o) = w.persons.get(h.ix()).filter(|o| o.present && o.id != p.id) else { continue };
            let k = if parent_of(o, p.id) { 0 } else if parent_of(p, o.id) { 1 } else if p.spouse == Some(o.id) { 2 }
                else if p.mother.is_some_and(|m| o.mother == Some(m)) || p.father.is_some_and(|f| o.father == Some(f)) { continue } else { 3 };
            t[2 * k] += p.affinity(o.id);
            t[2 * k + 1] += 1.0;
        }
        for q in p.children.iter().chain(p.mother.iter()).chain(p.father.iter()) {
            let Some(o) = w.persons.get(q.ix()).filter(|o| o.present && o.household != p.household) else { continue };
            t[8] += p.affinity(o.id);
            t[9] += 1.0;
        }
    }
}

/// The year's closeness (`Year::close`), a line.
pub fn close_line(y: &Year) -> String {
    let c = &y.close;
    let m = |k: usize| if c[2 * k + 1] > 0.0 { format!("{:.2} ({:.0})", c[2 * k] / c[2 * k + 1], c[2 * k + 1] / 52.0) } else { "-".into() };
    format!("{:>4} parent to child {}  child to parent {}  partners {}  other housemates {}  parent/child in other houses {}", y.year, m(0), m(1), m(2), m(3), m(4))
}

/// The year's food sharing (`Year::share`), a line.
pub fn share_line(y: &Year) -> String {
    let (s, n) = (&y.share, y.share[0].max(1.0));
    format!("{:>4} helpings {:>6.0} (asked {:>5.0})  moved {:>7.1} days of need ({:.2}% of need)  givers ate {:.2} larder {:>5.1} d  receivers ate {:.2} larder {:>5.1} d",
        y.year, s[0], s[1], s[2], 100.0 * s[2] / s[7].max(1.0), s[3] / n, s[5] / n, s[4] / n, s[6] / n)
}

pub fn body_line(y: &Year) -> String {
    let s: String = y.bmi.iter().enumerate().map(|(k, b)| format!("  s{k} {:.1}/{:.1}", b.0, b.1)).collect();
    format!("{:>4} hunger {:>3} of {:>3} deaths  bmi {:.1}/{:.1}{s}  lean loss {:.1}%  weight {:+.1}% (p10 {:+.1}, p90 {:+.1}, n {})  weeks fell {:.3}", y.year, y.hunger, y.deaths, y.bmi_all.0, y.bmi_all.1, y.lean, y.gain.0, y.gain.1, y.gain.2, y.gain.3, y.fell)
}

/// One line for a run: fed early (year 1) and late (years 3 on), hunger deaths, people at the end, food p/be early
/// and late, the first year fed under 0.6 (0: never).
pub fn summary(years: &[Year]) -> (f32, f32, u32, u32, f32, f32, u32) {
    let late: Vec<&Year> = years.iter().skip(2).collect();
    let k = late.len().max(1) as f32;
    let fe = years.first().map(|y| y.fed).unwrap_or(0.0);
    let pe = years.first().map(|y| y.pbe).unwrap_or(0.0);
    let fl = late.iter().map(|y| y.fed).sum::<f32>() / k;
    let pl = late.iter().map(|y| y.pbe.min(20.0)).sum::<f32>() / k;
    let hunger = years.iter().map(|y| y.hunger).sum();
    let pop = years.last().map(|y| y.pop_min).unwrap_or(0);
    let fall = years.iter().find(|y| y.fed < 0.6).map(|y| y.year).unwrap_or(0);
    (fe, fl, hunger, pop, pe, pl, fall)
}

/// Fed by the level of sustenance (`Year::level`), year 1 and years 3 on, to set beside `summary`'s.
pub fn level_summary(years: &[Year]) -> (f32, f32) {
    let late: Vec<f32> = years.iter().skip(2).map(|y| y.level).collect();
    (years.first().map(|y| y.level).unwrap_or(0.0), late.iter().sum::<f32>() / late.len().max(1) as f32)
}
