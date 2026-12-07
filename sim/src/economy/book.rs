//! What a firm's manager keeps in their head about the business, and small reckonings everyone in this module
//! shares: what a hand makes on a line today, what a unit costs, the hours of a working day.
//!
//! Nothing here looks at other firms. A manager knows their own books, the recipe (the codex is common
//! knowledge), the going wage and what things lately sold for in town (`stats.price`, which anyone at market
//! can see), and what the traders ask and bid when they are in.
use crate::codex::{GoodClass, Recipe};
use crate::types::*;
use serde::{Deserialize, Serialize};

/// What a firm knows about one good it sells.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GoodBook {
    pub good: GoodId,
    /// The price it means to ask.
    pub base: f32,
    /// Units a day it usually sells (a slow average), and what buyers asked for that it could not supply.
    pub sales: f32,
    pub lost: f32,
    /// Units turned away today (`market::lay_unmet`).
    pub lost_today: f32,
    /// What a unit costs it to make, as it last reckoned (over the year's seasons), and units made a day (slow).
    pub cost: f32,
    pub made: f32,
    /// What it asked today, units made today, units sent out with the traders since yesterday.
    pub posted: f32,
    pub made_today: f32,
    pub exported: f32,
}

/// What a firm knows about one craft it engages.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillBook {
    pub skill: SkillId,
    /// The wage it means to offer, before the day's trial step, and what it offered today.
    pub base: f32,
    pub posted: f32,
    /// Seekers who came asking today, and yesterday.
    pub applied_today: u16,
    pub applied_yesterday: u16,
    pub a_up: f32,
    pub a_dn: f32,
    pub w_up: f32,
    pub w_dn: f32,
    pub n_up: u8,
    pub n_dn: u8,
    /// How sharply the hands who come asking answer its wage (the elasticity of the labour it can get).
    pub supply: f32,
    /// Days running a place in this craft stood open with nobody taking it; days running the last hand did not pay.
    pub unfilled: u16,
    pub slack: u16,
    /// This morning's reckoning: what one more hand would add a day, what they would cost, hands and stations.
    pub mrp: f32,
    pub cost: f32,
    pub hands: u16,
    pub stations: u16,
    /// What one more hand would add a day over the year, kept as such hands are kept - taken on for the seasons in
    /// which they pay their cost and not for the rest (their cost, and what they clear above it in those seasons
    /// spread over the year): what a seasonal line weighs growing by, since ground taken now is worked through the
    /// next harvest, not only today.
    pub mrp_year: f32,
    /// Whether a learner's work would pay what they cost this morning (one more hand worked at a learner's pace):
    /// such a firm takes learners at once, without waiting for its place to stand empty.
    pub learners: bool,
}

impl SkillBook {
    /// What one more hand would add a day, reckoned over the year (this morning's reckoning where none is kept).
    pub fn year_worth(&self) -> f32 { if self.mrp_year != 0.0 { self.mrp_year } else { self.mrp } }
}

/// The state of one line's work today.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LineBook {
    pub recipe: RecipeId,
    pub site: BuildingId,
    /// The day the figures below belong to, the overhead still to be worked off today, and hours put in toward
    /// batches not yet finished (all crafts, and the principal craft alone).
    pub day: i32,
    pub overhead_due: f32,
    pub hours: f32,
    pub craft_hours: f32,
    /// Hours put in today, as worked (before crowding: `crowded`).
    pub worked: f32,
    /// Batches finished on each of the last seven days (by day of the week), and the day each belongs to.
    pub batches: [f32; 7],
    pub batch_day: [i32; 7],
}

/// A bank's own reckoning.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BankBook {
    /// The share of what it owes depositors that it means to keep in the till.
    pub reserve: f32,
    /// Coin it would have lent this week had it had it, and coin it turned away as bad risk.
    pub short: f32,
    pub refused: f32,
    /// Withdrawals it could not meet (its failure) and loans it wrote off, lately (slow, in coins).
    pub failed: f32,
    pub written_off: f32,
}

/// A cheap deterministic hash in 0..1 for choices that must not draw on the world's dice (made from `&World`).
pub fn hash01(a: u64, b: u64, c: u64) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ c.wrapping_mul(0x1656_67B1_9E37_79F9);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// The day's trial: +1 on days the price (or wage) is set a step above its base, -1 below. Day by day in turn,
/// so that over a fortnight each weekday is tried once each way (custom has its weekly round).
pub fn trial(day: i32, salt: u32) -> f32 { if (day + salt as i32).rem_euclid(2) == 0 { 1.0 } else { -1.0 } }
/// The size of a trial step.
pub const TRIAL: f32 = 0.03;

impl crate::economy::FirmExt {
    pub fn good(&mut self, g: GoodId) -> &mut GoodBook {
        let i = match self.goods.iter().position(|b| b.good == g) { Some(i) => i, None => { self.goods.push(GoodBook { good: g, ..Default::default() }); self.goods.len() - 1 } };
        &mut self.goods[i]
    }
    pub fn good_ref(&self, g: GoodId) -> Option<&GoodBook> { self.goods.iter().find(|b| b.good == g) }
    pub fn skill(&mut self, s: SkillId) -> &mut SkillBook {
        let i = match self.skills.iter().position(|b| b.skill == s) { Some(i) => i, None => { self.skills.push(SkillBook { skill: s, supply: 10.0, ..Default::default() }); self.skills.len() - 1 } };
        &mut self.skills[i]
    }
    pub fn line(&mut self, r: RecipeId, site: BuildingId) -> &mut LineBook {
        let i = match self.lines.iter().position(|b| b.recipe == r && b.site == site) { Some(i) => i, None => { self.lines.push(LineBook { recipe: r, site, day: -1, ..Default::default() }); self.lines.len() - 1 } };
        &mut self.lines[i]
    }
}

/// Is this a service recipe (its one output is never stocked: customers per batch)?
pub fn is_service(w: &World, r: &Recipe) -> bool { r.outputs.first().is_some_and(|(g, _)| w.codex.good(*g).class == GoodClass::Service) }

/// The recipe's season multiplier today, and over the year.
pub fn season_now(w: &World, r: &Recipe) -> f32 {
    let s = w.season().ix();
    if r.season.len() == w.codex.seasons.len() { r.season.get(s).copied().unwrap_or(1.0).max(0.0) } else { 1.0 }
}
pub fn season_mean(w: &World, r: &Recipe) -> f32 {
    if r.season.len() == w.codex.seasons.len() && !r.season.is_empty() {
        r.season.iter().zip(&w.codex.seasons).map(|(m, s)| m * s.days as f32).sum::<f32>() / DAYS_PER_YEAR as f32
    } else { 1.0 }
}
/// The multiplier on some future day of the year.
pub fn season_on(w: &World, r: &Recipe, day_of_year: u32) -> f32 {
    let s = w.codex.season_on(day_of_year % DAYS_PER_YEAR).ix();
    if r.season.len() == w.codex.seasons.len() { r.season.get(s).copied().unwrap_or(1.0) } else { 1.0 }
}

/// The hours a line's stations take in a day at full pace: ten to a station.
pub fn station_room(stations: u16) -> f32 { 10.0 * stations.max(1) as f32 }

/// What `x` hours worked in a day on premises with `room` hours of stations come to: hour for hour while the
/// stations hold them; beyond, hands crowd in and share what there is, each more adding less (the room times the
/// logarithm). The same for every line, land or floor: more hands always add something, ever less.
pub fn crowded(x: f32, room: f32) -> f32 { if x <= room { x } else { room * (1.0 + (x / room.max(1e-3)).ln()) } }

/// Hours of all crafts in a batch, and of its principal craft.
pub fn batch_hours(r: &Recipe) -> (f32, f32) {
    let all: f32 = r.labour.iter().map(|l| l.1).sum();
    (all.max(1e-3), r.labour.first().map(|l| l.1).unwrap_or(all).max(1e-3))
}

/// The customary working day as slots: (first slot, slots long).
pub fn work_slots(w: &World) -> (u8, u8) {
    let (a, b) = w.work_hours();
    let from = (a * SLOTS_PER_HOUR as f32).round().clamp(0.0, 95.0) as u8;
    let slots = ((b - a) * SLOTS_PER_HOUR as f32).round().clamp(4.0, 48.0) as u8;
    (from, slots)
}
/// The hours a venue selling a service keeps: those in which the practices that use it may begin, and long
/// enough for the last of them to finish, at most twelve hours. Found from the practices (by property), never
/// named. None if no practice uses it.
pub fn opening_slots(w: &World, service: GoodId) -> Option<(u8, u8)> {
    let mut from: Option<f32> = None;
    let mut to = 0.0f32;
    for p in w.codex.practices.iter().filter(|p| p.inputs.iter().any(|(g, _)| *g == service)) {
        let (a, mut b) = (p.from_hour, p.to_hour);
        if b < a { b += 24.0; }
        from = Some(from.map_or(a, |f| f.min(a)));
        to = to.max(b + p.slots as f32 / SLOTS_PER_HOUR as f32);
    }
    let from = from?;
    let len = (to - from).clamp(2.0, 12.0);
    Some(((from * SLOTS_PER_HOUR as f32).round().clamp(0.0, 95.0) as u8, (len * SLOTS_PER_HOUR as f32).round() as u8))
}
/// The terms on which a firm engages a hand for a line: a service venue's opening hours, or the customary day;
/// every day but the custom's rest days (a venue opens on those too).
pub fn standard_terms(w: &World, r: &Recipe, seasonal_until: Option<i32>) -> Terms {
    let service = is_service(w, r);
    let (from, slots) = if service { opening_slots(w, r.outputs[0].0).unwrap_or_else(|| work_slots(w)) } else { work_slots(w) };
    let mut days = Terms::ALL_DAYS;
    if !service { for d in &w.codex.culture.rest_days { days &= !(1u8 << (*d as u32 % DAYS_PER_WEEK)); } }
    if days == 0 { days = Terms::ALL_DAYS; }
    match seasonal_until { Some(until_day) => Terms::Seasonal { until_day, days, from, slots }, None => Terms::Standing { days, from, slots } }
}
/// What a night takes of a good made to be eaten fresh: a line making such a good works through the custom's days
/// of rest on a rota (`rota_days`), for a shut day would leave its custom with nothing but what was bought the day
/// before and kept a night - a tenth or more of it lost, and the larder bare by evening.
pub const FRESH: f32 = 0.1;

/// Whether a line making goods (not a venue's service) makes them to be eaten fresh (`FRESH`).
pub fn fresh_daily(w: &World, r: &Recipe) -> bool {
    !is_service(w, r) && r.outputs.first().is_some_and(|(g, _)| w.codex.good(*g).perish >= FRESH)
}

/// A rota: the days of the week a hand works where every day is covered - each hand off on as many days as custom
/// rests, the days off turning with `k` (the hand's place in the rota).
pub fn rota_days(c: &crate::codex::Codex, k: usize) -> u8 {
    let off = c.culture.rest_days.iter().filter(|d| **d < 7).count().min(6);
    let mut m = Terms::ALL_DAYS;
    for j in 0..off { m &= !(1 << ((k + j * 3) % 7)); }
    m
}

/// The same terms on other days of the week.
pub fn on_days(t: Terms, days: u8) -> Terms {
    match t {
        Terms::Seasonal { until_day, from, slots, .. } => Terms::Seasonal { until_day, days, from, slots },
        Terms::Standing { from, slots, .. } => Terms::Standing { days, from, slots },
        Terms::Casual { .. } => t,
    }
}

/// Hours a hand on such terms works in an average day of the week.
pub fn hours_a_day(t: &Terms) -> f32 { t.hours_per_week() / DAYS_PER_WEEK as f32 }

/// How much a worker gets done in an hour against a fair hand (mastery two thirds, what the recipes' hours are
/// reckoned for): a novice a quarter, a master a third more.
pub fn efficiency(w: &World, skill: SkillId, mastery: f32) -> f32 { if skill == w.codex.common { 1.0 } else { (0.25 + 0.75 * mastery.clamp(0.0, 1.0) / 0.67).clamp(0.25, 1.35) } }

/// What a unit of a good costs a firm to buy: what it last paid, else what it lately sold for in town.
pub fn input_price(w: &World, f: &Firm, g: GoodId) -> f32 {
    f.ext.paid.iter().find(|(k, _)| *k == g).map(|(_, p)| *p).unwrap_or_else(|| crate::economy::market_price(w, g).max(w.codex.good(g).base_price * 0.2))
}

/// The wage a firm reckons with for a craft: its own offer, else the going wage in the craft, else the base wage.
pub fn wage_for(w: &World, f: &Firm, s: SkillId) -> f32 {
    f.wage_of(s).or_else(|| w.stats.wage.get(s.ix()).copied().filter(|x| *x > 0.0)).unwrap_or(w.stats.median_wage.max(w.codex.base_wage * 0.5))
}

/// What one batch of a recipe costs this firm, apart from labour: inputs at what it pays, and the wear of tools.
pub fn materials_per_batch(w: &World, f: &Firm, r: &Recipe) -> f32 {
    let mut c = 0.0;
    for (g, q) in &r.inputs { c += q * w.codex.thrift(r.id, *g) * input_price(w, f, *g); }
    let (all, _) = batch_hours(r);
    for (g, q) in &r.tools { c += q * (all / 8.0) / w.codex.good(*g).life_days.max(1.0) * input_price(w, f, *g); }
    c
}

/// Units of the principal output a batch yields at a season multiplier, with what is known.
pub fn yield_per_batch(w: &World, r: &Recipe, season: f32) -> f32 { r.outputs.first().map(|o| o.1).unwrap_or(0.0) * season * w.codex.yield_now(r.id) }

/// What a unit of the principal output costs to make: hands at the firm's wage, materials, and the by-products
/// credited at what they fetch; `season` the multiplier to reckon at.
pub fn unit_cost(w: &World, f: &Firm, r: &Recipe, season: f32) -> f32 {
    let (all, craft) = batch_hours(r);
    let common_h = all - craft;
    let wage = wage_for(w, f, r.labour[0].0) * craft + wage_for(w, f, w.codex.common) * common_h;
    let wage = wage / efficiency(w, r.labour[0].0, 0.67).max(0.3);
    let mut c = wage + materials_per_batch(w, f, r);
    for (g, q) in r.outputs.iter().skip(1) { c -= 0.5 * q * season * crate::economy::market_price(w, *g); }
    let y = yield_per_batch(w, r, season);
    if y <= 1e-6 { return f32::INFINITY; }
    (c / y).max(0.0)
}
