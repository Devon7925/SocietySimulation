//! Foresight. People judge things they have not lived through by a forecast:
//! the world is forked, the change applied, both branches run forward, and
//! each person's wellbeing compared. How (and whether) this is done is a
//! world setting, so different notions of foresight can be tried.
use crate::polity::{Actor, ForecastSummary};
use crate::rng::Rng;
use crate::statute::Statute;
use crate::types::*;
use crate::{decide, engine, gov, law, life};
use serde::{Deserialize, Serialize};

/// Something whose consequences can be forecast.
#[derive(Clone, Debug)]
pub enum Change {
    Enact(Statute),
    Repeal(StatuteId),
    /// A different person holding an office.
    Seat(OfficeId, Option<Actor>),
    /// Several changes together (the programme of an uprising, a candidate's platform).
    Many(Vec<Change>),
}

/// Predicted effect of a change on each person.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Forecast {
    /// Change in total wellbeing for each person, indexed by `PersonId` (0 for the absent).
    pub delta: Vec<f32>,
    pub summary: ForecastSummary,
}
impl Forecast {
    pub fn of(&self, p: PersonId) -> f32 { self.delta.get(p.ix()).copied().unwrap_or(0.0) }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ForecastState {
    /// Number of forks run so far (for profiling and the UI).
    pub forks_run: u32,
    /// Forks run today, against the daily budget.
    pub forks_today: u32,
    /// Forecasts kept for bills and statutes people still have to form a view on.
    pub stored: Vec<(StatuteId, Forecast)>,
    /// The slot in which the town last ran a forecast on its people's behalf: at most one is run in
    /// any slot, so that no single step of the clock carries the cost of several (see `try_forecast`).
    #[serde(default)]
    pub last_slot: Option<u32>,
    /// Forecasts made today, by what was forecast (`key_of`): the same change is not forecast twice in a day.
    #[serde(default)]
    pub recent: Vec<(u64, i32, Forecast)>,
    /// The town run ahead as it stands, with no change made: kept through the small hours so that
    /// every forecast taken before the town wakes is set against the same future (see `baseline`).
    #[serde(default)]
    pub base: Vec<BaseRun>,
}

/// One run of the town ahead with nothing changed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BaseRun {
    /// The slot it was taken at, how far it ran, and which sample it is.
    pub slot: u32,
    pub horizon: u32,
    pub sample: u32,
    pub outcome: Outcome,
}

/// What a run ahead came to.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Outcome {
    /// Mean total wellbeing of each person over the later part of the run.
    pub well: Vec<f32>,
    pub price: [f32; N_GOODS],
    pub treasury: f32,
    pub unemployment: f32,
    pub population: u32,
    pub wage: f32,
    pub offences: f32,
    /// Coins a day the treasuries owed (benefits, wages) and could not pay.
    pub unpaid: f32,
    /// Share of adults out in protest on an average day.
    pub protest: f32,
}

/// Forks the town may run in one day on behalf of its people. The player's
/// own proposals are always forecast (see `forecast_now`).
pub const DAILY_FORK_BUDGET: u32 = 8;

/// Before this hour of the morning the town is asleep: a future run ahead from midnight is as
/// good a comparison at two o'clock as it was at midnight, and is not run again.
const ASLEEP_UNTIL: f32 = 5.0;

fn apply(w: &mut World, change: &Change) {
    match change {
        Change::Enact(s) => { law::enact(w, s.clone(), "forecast"); }
        Change::Repeal(id) => { law::repeal(w, *id, "forecast"); }
        Change::Seat(office, who) => gov::seat(w, *office, *who, "forecast"),
        Change::Many(list) => for c in list { apply(w, c) },
    }
}

/// The direct, first-order reading of a change: what it would take from or
/// give to each person on their present record, with no knock-on effects.
fn first_order(w: &World, change: &Change, out: &mut [f32]) {
    match change {
        Change::Enact(s) => for p in w.persons.iter().filter(|p| p.present) {
            out[p.id.ix()] += (law::direct_impact(w, p.id, s) / decide::daily_scale(w, p.id) * 0.5).tanh() * 0.3;
        },
        Change::Repeal(id) => if let Some(s) = w.statute(*id) {
            for p in w.persons.iter().filter(|p| p.present) {
                out[p.id.ix()] -= (law::direct_impact(w, p.id, s) / decide::daily_scale(w, p.id) * 0.5).tanh() * 0.3;
            }
        },
        Change::Seat(..) => {}
        Change::Many(list) => for c in list { first_order(w, c, out) },
    }
}

/// A copy of the world fit to run ahead in: no diaries, no chronicle, no history.
fn fork_of(w: &World, seed: u64) -> World {
    let mut f = w.clone();
    f.depth = w.depth + 1;
    f.rng = Rng::new(seed);
    f.chronicle.clear();
    f.history.clear();
    f.forecast.stored.clear();
    f.forecast.recent.clear();
    f.forecast.base.clear();
    for p in f.persons.iter_mut() { p.diary.clear(); }
    f
}

/// The seed of the `s`th pair of futures forecast today. It does not turn on the slot, so that a
/// change weighed at two in the morning meets the same luck as the baseline run at midnight.
fn seed_of(w: &World, s: u32) -> u64 {
    w.seed ^ (w.day() as u64).wrapping_mul(0x9E37_79B9) ^ (s as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407)
}

/// Run a fork ahead to the slot `until`.
///
/// The two futures being compared must differ because of the change and not
/// because the dice fell differently. All randomness comes from one stream,
/// so a single extra draw in one branch would put every later draw out of
/// step with the other; the stream is therefore begun afresh each slot from
/// the seed and the slot's number. The branches then share their luck
/// wherever people are doing the same things, and part only where the change
/// makes them act differently.
fn run(mut f: World, seed: u64, until: u32) -> Outcome {
    let n = f.persons.len();
    let mut well = vec![0.0f32; n];
    let (mut samples, mut nights) = (0u32, 0u32);
    let (mut offences, mut unpaid, mut protest) = (0.0f32, 0.0f32, 0.0f32);
    let days = (until.saturating_sub(f.slot) / SLOTS_PER_DAY).max(1);
    let warmup = days / 3;
    while f.slot < until {
        f.rng = Rng::new(seed ^ (f.slot as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let morning = f.slot_of_day() == 0;
        let night = f.slot_of_day() == SLOTS_PER_DAY - 1;
        // (What was owed and not paid is read before the night's books are closed; wages that fail at nightfall are not in it.)
        if night { unpaid += f.polity.jurisdictions.iter().map(|j| j.shortfall_today).sum::<f32>(); }
        engine::step(&mut f);
        // Inside a fork there is no politics, but office is still paid and people still take to the plaza.
        if morning { gov::fork_morning(&mut f); }
        gov::fork_slot(&mut f);
        if !night { continue; }
        gov::fork_night(&mut f);
        protest += f.gov.unrest.share_yesterday;
        offences += f.statutes.iter().map(|s| s.stats.today_offences as f32).sum::<f32>();
        nights += 1;
        if nights > warmup {
            samples += 1;
            for i in 0..n.min(f.persons.len()) {
                if f.persons[i].present { well[i] += life::wellbeing_now(&f, PersonId(i as u32)).total; }
                else { well[i] += -1.0; } // dead or gone: as bad as it gets
            }
        }
    }
    for x in well.iter_mut() { *x /= samples.max(1) as f32; }
    let k = nights.max(1) as f32;
    Outcome {
        well, price: f.stats.price, treasury: f.polity.jurisdictions.iter().map(|j| j.treasury).sum(), unemployment: f.stats.unemployment, population: f.stats.population,
        wage: f.stats.median_wage, offences: offences / k, unpaid: unpaid / k, protest: protest / k,
    }
}

fn pct(a: f32, b: f32) -> f32 { if a.abs() < 1e-6 { 0.0 } else { (b - a) / a * 100.0 } }

/// Is today's run of the unchanged town still to hand, and still a fair comparison?
fn kept(w: &World, horizon: u32, s: u32) -> Option<&BaseRun> {
    if w.hour() >= ASLEEP_UNTIL { return None; }
    let today = w.slot / SLOTS_PER_DAY;
    w.forecast.base.iter().find(|b| b.sample == s && b.horizon == horizon && b.slot / SLOTS_PER_DAY == today)
}

/// The town's future with nothing changed, for the `s`th sample: run now, or -
/// in the small hours, while nothing in town is stirring - the one already run today.
fn baseline(w: &World, horizon: u32, s: u32) -> BaseRun {
    if let Some(b) = kept(w, horizon, s) { return b.clone(); }
    let seed = seed_of(w, s);
    BaseRun { slot: w.slot, horizon, sample: s, outcome: run(fork_of(w, seed), seed, w.slot + horizon * SLOTS_PER_DAY) }
}

/// The forecast proper. Also returns the baselines it was set against, for the caller to keep if it can.
fn by_fork(w: &World, change: &Change, horizon: u32, samples: u32) -> (Forecast, Vec<BaseRun>) {
    let n = w.persons.len();
    let mut delta = vec![0.0f32; n];
    let mut notes = Vec::new();
    let samples = samples.max(1);
    let mut bases = Vec::new();
    for s in 0..samples {
        let base = baseline(w, horizon, s);
        let seed = seed_of(w, s);
        let mut alt = fork_of(w, seed);
        apply(&mut alt, change);
        // Both futures end on the same slot.
        let b = run(alt, seed, base.slot + horizon * SLOTS_PER_DAY);
        let a = &base.outcome;
        for i in 0..n.min(a.well.len()).min(b.well.len()) { delta[i] += (b.well[i] - a.well[i]) / samples as f32; }
        if s == 0 {
            for g in ALL_GOODS {
                let c = pct(a.price[g as usize], b.price[g as usize]);
                if c.abs() >= 4.0 { notes.push(format!("{} price {}{:.0}%", g.name(), if c > 0.0 { "+" } else { "" }, c)); }
            }
            let dw = pct(a.wage, b.wage);
            if dw.abs() >= 3.0 { notes.push(format!("median wage {}{:.0}%", if dw > 0.0 { "+" } else { "" }, dw)); }
            let du = (b.unemployment - a.unemployment) * 100.0;
            if du.abs() >= 2.0 { notes.push(format!("unemployment {}{:.0} points", if du > 0.0 { "+" } else { "" }, du)); }
            let dt = (b.treasury - a.treasury) / horizon.max(1) as f32;
            if dt.abs() >= 1.0 { notes.push(format!("treasury {}{:.1} coins a day", if dt > 0.0 { "+" } else { "" }, dt)); }
            let dun = b.unpaid - a.unpaid;
            if dun.abs() >= 1.0 { notes.push(format!("the treasury {} {:.1} coins a day of what it owes", if dun > 0.0 { "fails to pay a further" } else { "pays a further" }, dun.abs())); }
            let dp = b.population as i32 - a.population as i32;
            if dp != 0 { notes.push(format!("population {}{}", if dp > 0 { "+" } else { "" }, dp)); }
            let dof = b.offences - a.offences;
            if dof.abs() >= 1.0 { notes.push(format!("offences {}{:.0} a day", if dof > 0.0 { "+" } else { "" }, dof)); }
            let dpr = (b.protest - a.protest) * 100.0;
            if dpr.abs() >= 3.0 { notes.push(format!("adults out in protest {}{:.0} points", if dpr > 0.0 { "+" } else { "" }, dpr)); }
        }
        bases.push(base);
    }
    (finish(w, delta, horizon, notes), bases)
}

fn finish(w: &World, delta: Vec<f32>, horizon: u32, notes: Vec<String>) -> Forecast {
    let adults = w.present_adults();
    let n = adults.len().max(1) as f32;
    let mean = adults.iter().map(|p| delta[p.ix()]).sum::<f32>() / n;
    let better = adults.iter().filter(|p| delta[p.ix()] > 0.01).count() as f32 / n;
    let worse = adults.iter().filter(|p| delta[p.ix()] < -0.01).count() as f32 / n;
    Forecast { delta, summary: ForecastSummary { horizon_days: horizon, mean_delta: mean, share_better: better, share_worse: worse, notes } }
}

/// Forecast a change under the world's `Settings::forecast` mode. Inside a
/// fork this never forks again: it falls back to first-order effects.
pub fn forecast(w: &World, change: &Change) -> Forecast { forecast_with(w, change).0 }

fn forecast_with(w: &World, change: &Change) -> (Forecast, Vec<BaseRun>) {
    let n = w.persons.len();
    let direct = || { let mut d = vec![0.0f32; n]; first_order(w, change, &mut d); d };
    if w.is_fork() { return (finish(w, direct(), 0, Vec::new()), Vec::new()); }
    match w.settings.forecast {
        ForecastMode::Experience => (finish(w, direct(), 0, vec!["judged by direct effects only".into()]), Vec::new()),
        ForecastMode::Fork { horizon_days, samples } => by_fork(w, change, horizon_days.clamp(1, 120), samples.clamp(1, 8)),
        ForecastMode::Blend { horizon_days, samples } => {
            // Each person follows the forecast as far as their schooling lets them and leans on the obvious for the rest.
            let (mut f, bases) = by_fork(w, change, horizon_days.clamp(1, 120), samples.clamp(1, 8));
            let d = direct();
            for p in w.persons.iter().filter(|p| p.present) {
                let follow = (0.35 + 0.65 * p.education).clamp(0.0, 1.0);
                f.delta[p.id.ix()] = follow * f.delta[p.id.ix()] + (1.0 - follow) * d[p.id.ix()];
            }
            let (horizon, notes) = (f.summary.horizon_days, f.summary.notes);
            (finish(w, f.delta, horizon, notes), bases)
        }
    }
}

/// Forks a forecast would cost just now: one future with the change for each
/// sample, and one without unless today's is still to hand.
fn cost(w: &World) -> u32 {
    match w.settings.forecast {
        ForecastMode::Experience => 0,
        ForecastMode::Fork { samples, horizon_days } | ForecastMode::Blend { samples, horizon_days } => {
            let (samples, h) = (samples.clamp(1, 8), horizon_days.clamp(1, 120));
            2 * samples - (0..samples).filter(|s| kept(w, h, *s).is_some()).count() as u32
        }
    }
}

/// What a change is, for the purpose of not forecasting the same one twice in a day: the
/// clauses and where they apply, or the statute struck. (Programmes of several changes are not kept.)
fn key_of(change: &Change) -> Option<u64> {
    let text = match change {
        Change::Enact(s) => format!("enact|{}|{}", s.jurisdiction, serde_json::to_string(&s.clauses).ok()?),
        Change::Repeal(id) => format!("repeal|{}", id.0),
        _ => return None,
    };
    // FNV-1a: stable across runs and platforms, which a save's determinism needs.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() { h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3); }
    Some(h)
}

fn remember(w: &mut World, change: &Change, f: &Forecast) {
    let Some(k) = key_of(change) else { return };
    let day = w.day();
    w.forecast.recent.retain(|(key, d, _)| *d == day && *key != k);
    w.forecast.recent.push((k, day, f.clone()));
    if w.forecast.recent.len() > 12 { w.forecast.recent.remove(0); }
}

/// Forecast regardless of the daily budget (for the player's own proposals).
pub fn forecast_now(w: &mut World, change: &Change) -> Forecast {
    if w.is_fork() { return forecast(w, change); }
    let c = cost(w);
    // The town's records - chronicle, history, diaries - are of no use to a fork: they are set aside while the
    // forecast is made, so that they are not copied with every fork only to be thrown away.
    let chronicle = std::mem::take(&mut w.chronicle);
    let history = std::mem::take(&mut w.history);
    let diaries: Vec<_> = w.persons.iter_mut().map(|p| std::mem::take(&mut p.diary)).collect();
    let (f, bases) = forecast_with(w, change);
    w.chronicle = chronicle;
    w.history = history;
    for (p, d) in w.persons.iter_mut().zip(diaries) { p.diary = d; }
    w.forecast.forks_run += c;
    w.forecast.forks_today += c;
    if c > 0 { remember(w, change, &f); }
    if !bases.is_empty() { w.forecast.base = bases; }
    f
}

/// May the town run a forecast for one of its people in this slot? Not if
/// today's budget is spent, and not if one has already been run in this slot.
pub fn free_now(w: &World) -> bool {
    if w.is_fork() { return true; }
    let c = cost(w);
    c == 0 || (w.forecast.forks_today + c <= DAILY_FORK_BUDGET && w.forecast.last_slot != Some(w.slot))
}

/// Has this change been forecast already today? (Asking about it again then costs nothing.)
pub fn known_today(w: &World, change: &Change) -> bool {
    let day = w.day();
    key_of(change).is_some_and(|k| w.forecast.recent.iter().any(|(key, d, _)| *key == k && *d == day))
}

/// Like `forecast`, but returns None when today's budget of forks is spent or
/// a forecast has already been run in this slot (callers should then fall
/// back to `law::direct_impact`, or wait a slot or a day). A forecast is the
/// costliest thing the simulation does - copies of the town run forward for
/// weeks - so townspeople's forecasts are taken one to a slot: whoever needs
/// several (a legislator weighing drafts, candidates' platforms before a
/// poll) asks over several slots. A change already forecast today costs
/// nothing to ask about again.
pub fn try_forecast(w: &mut World, change: &Change) -> Option<Forecast> {
    if w.is_fork() { return Some(forecast(w, change)); }
    if cost(w) == 0 { return Some(forecast_now(w, change)); }
    if let Some(k) = key_of(change) {
        let day = w.day();
        if let Some((_, _, f)) = w.forecast.recent.iter().find(|(key, d, _)| *key == k && *d == day) { return Some(f.clone()); }
    }
    if !free_now(w) { return None; }
    w.forecast.last_slot = Some(w.slot);
    Some(forecast_now(w, change))
}

/// As `try_forecast`, but not held to one a slot: for the rare moment when
/// several courses must be weighed against each other at once and on the same
/// footing (the leader of a successful rising settling what comes next).
pub fn try_forecast_together(w: &mut World, change: &Change) -> Option<Forecast> {
    if w.is_fork() { return Some(forecast(w, change)); }
    let c = cost(w);
    if c > 0 && w.forecast.forks_today + c > DAILY_FORK_BUDGET { return None; }
    Some(forecast_now(w, change))
}

/// The player's own proposals are always forecast: lift today's budget and the one-a-slot rule for the next call.
pub fn unbudgeted(w: &mut World) {
    w.forecast.forks_today = 0;
    w.forecast.last_slot = None;
}

/// Keep a forecast so that opinions about `sid` can be formed from it.
pub fn store(w: &mut World, sid: StatuteId, f: Forecast) {
    w.forecast.stored.retain(|(id, _)| *id != sid);
    w.forecast.stored.push((sid, f));
    if w.forecast.stored.len() > 40 { w.forecast.stored.remove(0); }
}
pub fn stored(w: &World, sid: StatuteId) -> Option<&Forecast> { w.forecast.stored.iter().find(|(id, _)| *id == sid).map(|(_, f)| f) }
