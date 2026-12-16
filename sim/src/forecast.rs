//! Foresight. People judge things they have not lived through by a forecast:
//! the world is forked, the change applied, both branches run forward, and
//! each person's wellbeing compared. How (and whether) this is done is a
//! world setting (`Settings::forecast`), so different notions of foresight
//! can be tried.
//!
//! Forecasts are jobs with deadlines
//! ---------------------------------
//! A forecast is the costliest thing the simulation does - copies of the
//! town run forward for weeks - so nobody waits on one. It is *requested*
//! (`request(w, change, due_slot) -> JobId`) and *read* at its due slot
//! (`result` / `take`): a legislator commissions one in the morning and has
//! it the next morning; the player's is due a few slots on.
//!
//! **A job is always forecast from the town as it stood at the end of the
//! slot it was requested in** (`Job::as_of`), whenever and wherever the
//! computing is done. That is what makes these three paths give the same
//! answer, and a run the same on any machine:
//!
//!  * No host helping (the default): the job is computed inline at the end of that very step.
//!  * A host helping (`set_hosted(w, true)`): at the end of the step a snapshot of the town is kept
//!    (`ForecastState::snaps`, one per slot in which anything was requested, saved with the world); the host
//!    copies the world after the step, computes `compute(&copy, id)` on other threads, and hands the answer in
//!    with `deliver`.
//!  * A hosted job not delivered by its due slot is computed inline then, from the snapshot.
//!
//! Whichever happens, the result is not readable before the due slot, so nothing in the town can come to depend
//! on how fast the host was.
//!
//! Inside a fork (`w.is_fork()`) nothing forks again: a forecast there is the plain first-order reading of the
//! change (`law::direct_impact`), ready at once.
//!
//! The two futures of a forecast share their luck: the engine begins the random stream afresh each slot from
//! `World::luck` and the slot's number, and both forks carry the same `luck` (one of the forecast's own, not the
//! real world's: a forecast does not foresee the real dice). They differ by what the change makes people do and
//! not by how the dice fell.
use crate::polity::{Actor, ForecastSummary};
use crate::rng::Rng;
use crate::statute::Statute;
use crate::types::*;
use crate::{decide, engine, gov, law, life};
use serde::{Deserialize, Serialize};

id_type!(JobId);

/// Something whose consequences can be forecast.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum Change {
    Enact(Statute),
    Repeal(StatuteId),
    /// A different person holding an office.
    Seat(OfficeId, Option<Actor>),
    /// Several changes together (the programme of an uprising, a candidate's platform).
    Many(Vec<Change>),
}

/// Predicted effect of a change on each person.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Forecast {
    /// Change in total wellbeing for each person, indexed by `PersonId` (0 for the absent).
    pub delta: Vec<f32>,
    pub summary: ForecastSummary,
}
impl Forecast {
    pub fn of(&self, p: PersonId) -> f32 { self.delta.get(p.ix()).copied().unwrap_or(0.0) }
}

/// A forecast asked for and not yet read.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: JobId,
    pub change: Change,
    /// The slot boundary it is forecast from: the town as it stood when `World::slot` became this.
    pub as_of: u32,
    /// The slot from which its result may be read.
    pub due: u32,
    pub result: Option<Forecast>,
    /// What was forecast, for not forecasting the same thing twice from the same moment (`key_of`).
    pub key: Option<u64>,
}

/// The town as it stood at one slot boundary, kept for jobs a host is computing.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snap {
    pub as_of: u32,
    pub world: Box<World>,
}

/// One run of the town ahead with nothing changed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BaseRun {
    /// The slot boundary it was run from, how far it ran, and which sample it is.
    pub as_of: u32,
    pub horizon: u32,
    pub sample: u32,
    pub outcome: Outcome,
}

/// What a run ahead came to.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Outcome {
    /// Mean total wellbeing of each person over the later part of the run (NaN for those not compared).
    pub well: Vec<f32>,
    /// What each good sold for at the end, by `GoodId`.
    pub price: Vec<f32>,
    pub treasury: f32,
    pub unemployment: f32,
    pub population: u32,
    pub wage: f32,
    /// Households sleeping rough at the end.
    pub rough: u32,
    pub offences: f32,
    /// Coins a day the treasuries owed (benefits, wages) and could not pay.
    pub unpaid: f32,
    /// Share of adults out in protest on an average day.
    pub protest: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ForecastState {
    pub jobs: Vec<Job>,
    pub next_job: u32,
    /// Kept only while a host is helping and jobs from that moment are unanswered.
    pub snaps: Vec<Snap>,
    /// A host has undertaken to compute jobs and `deliver` them. Affects when the work is done, never its result.
    pub hosted: bool,
    /// Forks run inline so far (for profiling and the UI), and jobs requested today against the daily budget.
    pub forks_run: u32,
    pub requested_today: u32,
    pub budget_day: i32,
    /// Forecasts kept for bills and statutes people still have to form a view on (`store` / `stored`).
    pub stored: Vec<(StatuteId, Forecast)>,
    /// The unchanged town run ahead from recent moments, kept so that every job from the same moment is set
    /// against the same future without running it again.
    pub base: Vec<BaseRun>,
    /// True while `engine::step` is running: a request made now is as of the end of this step.
    #[serde(skip)]
    pub in_step: bool,
    /// Answers lately read (`take`), by what was forecast (`key_of`) and the moment it was forecast from: a bill
    /// brought the morning after its drafter weighed it is read by that same forecast (`request_or_recall`)
    /// rather than forecast again a day on. Kept for `RECALL_SLOTS`.
    pub recent: Vec<(u64, u32, Forecast)>,
}

/// How long an answer read is kept for a bill brought on the strength of it (`request_or_recall`): a day.
pub const RECALL_SLOTS: u32 = SLOTS_PER_DAY;

/// Forecasts the townspeople may commission in one day between them (`try_request`). The player's own are not counted.
/// Each is a fork of the town run a fortnight ahead (with one more for the day's baseline), so this bounds the
/// dearest day: four, as a morning's drafting asks for no more than two and what is left over goes to candidates'
/// platforms, which voters read by first reckoning about as truly as by a forecast with other luck.
pub const DAILY_JOB_BUDGET: u32 = 4;

// ------------------------------------------------------------ the job API

/// What a change is, for the purpose of not forecasting the same one twice from the same moment: the
/// clauses and where they apply, or the statute struck. (Programmes of several changes are not matched.)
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

/// Ask for a forecast of a change, to be read from `due_slot` on. Returns at once. The same change asked for
/// again from the same moment is the same job (its due slot the earlier of the two). The player's requests and
/// anything that must not be refused come here; townspeople go through `try_request`.
pub fn request(w: &mut World, change: Change, due_slot: u32) -> JobId {
    let as_of = if w.forecast.in_step { w.slot + 1 } else { w.slot };
    let due = due_slot.max(as_of);
    let key = key_of(&change);
    if let Some(j) = w.forecast.jobs.iter_mut().find(|j| j.as_of == as_of && key.is_some() && j.key == key) { j.due = j.due.min(due); return j.id; }
    let id = JobId(w.forecast.next_job);
    w.forecast.next_job += 1;
    // Inside a fork there is no forking: the plain first-order reading, at once.
    let result = if w.is_fork() { Some(first_order_forecast(w, &change)) } else { None };
    w.forecast.jobs.push(Job { id, change, as_of, due, result, key });
    if !w.forecast.in_step { settle(w); }
    id
}

/// As `request`, for townspeople: None when today's budget of forecasts is spent (the caller falls back on
/// `law::direct_impact`, or waits a day). Asking again for something already asked from this moment costs nothing.
pub fn try_request(w: &mut World, change: Change, due_slot: u32) -> Option<JobId> {
    let day = w.day();
    if w.forecast.budget_day != day { w.forecast.budget_day = day; w.forecast.requested_today = 0; }
    let as_of = if w.forecast.in_step { w.slot + 1 } else { w.slot };
    let key = key_of(&change);
    let known = key.is_some() && w.forecast.jobs.iter().any(|j| j.as_of == as_of && j.key == key);
    if !known && !w.is_fork() && costs_forks(w) {
        if w.forecast.requested_today >= DAILY_JOB_BUDGET { return None; }
        w.forecast.requested_today += 1;
    }
    Some(request(w, change, due_slot))
}

/// Would `try_request` grant a new job now (the day's budget not yet spent, or forecasts cost no forks)?
pub fn can_request(w: &World) -> bool {
    w.is_fork() || !costs_forks(w) || w.forecast.budget_day != w.day() || w.forecast.requested_today < DAILY_JOB_BUDGET
}

/// As `request`, for a bill brought on the strength of a forecast lately read: the same change forecast from a
/// moment at most `RECALL_SLOTS` ago is not forecast again; its answer stands, ready from `due_slot` as any other.
/// (A trade of exactness for speed: the answer is as of the drafter's morning, not the bill's.)
pub fn request_or_recall(w: &mut World, change: Change, due_slot: u32) -> JobId {
    let as_of = if w.forecast.in_step { w.slot + 1 } else { w.slot };
    if let Some(key) = key_of(&change) {
        let known = w.forecast.jobs.iter().any(|j| j.as_of == as_of && j.key == Some(key));
        let recalled = if known { None } else { w.forecast.recent.iter().find(|(k, at, _)| *k == key && at + RECALL_SLOTS >= as_of).map(|(_, _, f)| f.clone()) };
        if let Some(f) = recalled {
            let id = JobId(w.forecast.next_job);
            w.forecast.next_job += 1;
            w.forecast.jobs.push(Job { id, change, as_of, due: due_slot.max(as_of), result: Some(f), key: Some(key) });
            return id;
        }
    }
    request(w, change, due_slot)
}

/// Does a forecast under the present settings fork the world at all?
fn costs_forks(w: &World) -> bool { !matches!(w.settings.forecast, ForecastMode::Experience) }

/// A host undertakes (or gives up) computing jobs. See the module comment.
pub fn set_hosted(w: &mut World, hosted: bool) {
    w.forecast.hosted = hosted;
    if !hosted { settle(w); }
}

/// Jobs still without a result: what a host should be computing. Each with the moment it is forecast from.
pub fn pending(w: &World) -> Vec<(JobId, u32)> { w.forecast.jobs.iter().filter(|j| j.result.is_none()).map(|j| (j.id, j.as_of)).collect() }

/// Jobs whose results became readable in this slot.
pub fn due(w: &World) -> Vec<JobId> { w.forecast.jobs.iter().filter(|j| j.due == w.slot).map(|j| j.id).collect() }

/// Compute a job's forecast from a copy of the world, without changing anything: what a host's worker calls.
/// `w` must hold the job and either stand at the moment the job is as of (a copy taken right after the step
/// that requested it) or hold the snapshot for that moment. None if it can do neither.
pub fn compute(w: &World, id: JobId) -> Option<Forecast> {
    let job = w.forecast.jobs.iter().find(|j| j.id == id)?;
    if let Some(r) = &job.result { return Some(r.clone()); }
    let base: &World = if w.slot == job.as_of { w } else { &w.forecast.snaps.iter().find(|s| s.as_of == job.as_of)?.world };
    Some(forecast_from(base, &job.change, &w.forecast.base).0)
}

/// As `compute`, keeping in this copy of the world the baselines it had to run, so that the next job of the same
/// moment computed in it does not run them again (a host's worker handed several jobs at once). The answer is the
/// same either way.
pub fn compute_keeping(w: &mut World, id: JobId) -> Option<Forecast> {
    let job = w.forecast.jobs.iter().find(|j| j.id == id)?;
    if let Some(r) = &job.result { return Some(r.clone()); }
    let (f, bases) = {
        let base: &World = if w.slot == job.as_of { w } else { &w.forecast.snaps.iter().find(|s| s.as_of == job.as_of)?.world };
        forecast_from(base, &job.change, &w.forecast.base)
    };
    for b in bases { if !w.forecast.base.iter().any(|x| x.as_of == b.as_of && x.horizon == b.horizon && x.sample == b.sample) { w.forecast.base.push(b); } }
    Some(f)
}

/// A host hands in a job's result. False if there is no such job or it already has one.
pub fn deliver(w: &mut World, id: JobId, f: Forecast) -> bool {
    let Some(j) = w.forecast.jobs.iter_mut().find(|j| j.id == id) else { return false };
    if j.result.is_some() { return false; }
    j.result = Some(f);
    prune(w);
    true
}

/// Is a job's result readable now?
pub fn ready(w: &World, id: JobId) -> bool { w.forecast.jobs.iter().any(|j| j.id == id && j.due <= w.slot && j.result.is_some()) }

/// A job's result, once its due slot has come (None before, whenever it was computed).
pub fn result(w: &World, id: JobId) -> Option<&Forecast> { w.forecast.jobs.iter().find(|j| j.id == id && j.due <= w.slot).and_then(|j| j.result.as_ref()) }

/// Read a job's result and be done with the job. None if it is not due yet (the job stays).
pub fn take(w: &mut World, id: JobId) -> Option<Forecast> {
    let i = w.forecast.jobs.iter().position(|j| j.id == id && j.due <= w.slot && j.result.is_some())?;
    let j = w.forecast.jobs.remove(i);
    if let (Some(key), Some(f)) = (j.key, &j.result) {
        if !w.is_fork() && !w.forecast.recent.iter().any(|(k, at, _)| *k == key && *at == j.as_of) { w.forecast.recent.push((key, j.as_of, f.clone())); }
    }
    prune(w);
    j.result
}

/// Forecast a change from the world as it stands, here and now, recording nothing: for tests, tools and the
/// headless runner. Game logic uses jobs. Inside a fork: first-order effects only.
pub fn now(w: &World, change: &Change) -> Forecast {
    if w.is_fork() { return first_order_forecast(w, change); }
    forecast_from(w, change, &[]).0
}

/// Called by the engine as a step begins. Any job due by now and still unanswered (a host that did not deliver)
/// is computed here, from its snapshot.
pub fn begin_slot(w: &mut World) {
    w.forecast.in_step = true;
    let slot = w.slot;
    if w.forecast.jobs.iter().any(|j| j.due <= slot && j.result.is_none()) { compute_inline(w, |j| j.due <= slot); }
}

/// Called by the engine when a step has ended (the slot already advanced): jobs requested during it are settled.
pub fn end_slot(w: &mut World) {
    w.forecast.in_step = false;
    if !w.forecast.jobs.is_empty() { settle(w); }
}

/// Deal with the jobs that are as of this very moment: compute them now, or (hosted) keep the snapshot they will
/// be computed from. Then drop what is no longer needed.
fn settle(w: &mut World) {
    let slot = w.slot;
    if w.is_fork() || !w.forecast.jobs.iter().any(|j| j.as_of == slot && j.result.is_none()) { prune(w); return; }
    if w.forecast.hosted {
        if !w.forecast.snaps.iter().any(|s| s.as_of == slot) {
            // The records a snapshot does without are set aside first, not copied only to be cleared.
            let chronicle = std::mem::take(&mut w.chronicle);
            let history = std::mem::take(&mut w.history);
            let diaries: Vec<_> = w.persons.iter_mut().map(|p| std::mem::take(&mut p.diary)).collect();
            let forecast = std::mem::take(&mut w.forecast);
            let snap = snapshot(w);
            w.forecast = forecast;
            w.chronicle = chronicle;
            w.history = history;
            for (p, d) in w.persons.iter_mut().zip(diaries) { p.diary = d; }
            w.forecast.snaps.push(Snap { as_of: slot, world: Box::new(snap) });
        }
    } else {
        compute_inline(w, |j| j.as_of == slot);
    }
    prune(w);
}

/// Compute, here and now, every unanswered job the filter picks. Each from the moment it is as of: the present
/// world if that is now, else its snapshot (a job with neither - a save from which the snapshot was lost - is
/// forecast from the present, the nearest thing left).
fn compute_inline(w: &mut World, pick: impl Fn(&Job) -> bool) {
    // The town's records - chronicle, history, diaries - are of no use to a fork: they are set aside while the
    // forecasts are made, so that they are not copied with every fork only to be thrown away.
    let chronicle = std::mem::take(&mut w.chronicle);
    let history = std::mem::take(&mut w.history);
    let diaries: Vec<_> = w.persons.iter_mut().map(|p| std::mem::take(&mut p.diary)).collect();
    let ids: Vec<JobId> = w.forecast.jobs.iter().filter(|j| j.result.is_none() && pick(j)).map(|j| j.id).collect();
    for id in ids {
        let Some(job) = w.forecast.jobs.iter().find(|j| j.id == id) else { continue };
        let (f, bases) = {
            let base: &World = if job.as_of == w.slot { w } else { w.forecast.snaps.iter().find(|s| s.as_of == job.as_of).map(|s| &*s.world).unwrap_or(w) };
            forecast_from(base, &job.change, &w.forecast.base)
        };
        w.forecast.forks_run += bases.len() as u32 + u32::from(costs_forks(w));
        for b in bases { if !w.forecast.base.iter().any(|x| x.as_of == b.as_of && x.horizon == b.horizon && x.sample == b.sample) { w.forecast.base.push(b); } }
        if let Some(j) = w.forecast.jobs.iter_mut().find(|j| j.id == id) { j.result = Some(f); }
    }
    w.chronicle = chronicle;
    w.history = history;
    for (p, d) in w.persons.iter_mut().zip(diaries) { p.diary = d; }
}

/// Forget what nothing waits on: snapshots and baselines of moments with no unanswered job, and jobs nobody has
/// come for two days after they fell due.
fn prune(w: &mut World) {
    let slot = w.slot;
    let f = &mut w.forecast;
    f.jobs.retain(|j| j.due + 2 * SLOTS_PER_DAY > slot);
    let waiting: Vec<u32> = f.jobs.iter().filter(|j| j.result.is_none()).map(|j| j.as_of).collect();
    f.snaps.retain(|s| waiting.contains(&s.as_of));
    f.base.retain(|b| waiting.contains(&b.as_of) || b.as_of == slot);
    f.recent.retain(|(_, at, _)| at + RECALL_SLOTS + 1 >= slot);
}

/// Keep a forecast so that opinions about `sid` can be formed from it (`life::form_opinions` reads `stored`).
pub fn store(w: &mut World, sid: StatuteId, f: Forecast) {
    w.forecast.stored.retain(|(id, _)| *id != sid);
    w.forecast.stored.push((sid, f));
    if w.forecast.stored.len() > 40 { w.forecast.stored.remove(0); }
}
pub fn stored(w: &World, sid: StatuteId) -> Option<&Forecast> { w.forecast.stored.iter().find(|(id, _)| *id == sid).map(|(_, f)| f) }

// ------------------------------------------------------------ fork and compare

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
fn first_order_forecast(w: &World, change: &Change) -> Forecast {
    let mut d = vec![0.0f32; w.persons.len()];
    first_order(w, change, &mut d);
    finish(w, d, 0, Vec::new())
}

/// A copy of the world as it stands, fit to be forecast from later: no diaries, no chronicle, no history, no
/// forecasts of its own. Not yet a fork (`depth` is unchanged).
fn snapshot(w: &World) -> World {
    let mut f = w.clone();
    f.chronicle.clear();
    f.history.clear();
    f.forecast = ForecastState::default();
    for p in f.persons.iter_mut() { p.diary.clear(); }
    f
}

/// A copy of the world fit to run ahead in.
pub(crate) fn fork_of(w: &World, luck: u64) -> World {
    let mut f = snapshot(w);
    f.depth = w.depth + 1;
    f.luck = luck;
    f.rng = Rng::new(luck);
    f
}

/// The luck of the `s`th pair of futures forecast from a moment.
fn luck_of(w: &World, s: u32) -> u64 {
    w.seed ^ (w.slot as u64).wrapping_mul(0x9E37_79B9) ^ (s as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407)
}

/// Run a fork ahead to the slot `until`, taking each person's wellbeing nightly over the later part of the run
/// (only for those `compared`, if a mask is given).
fn run(mut f: World, until: u32, compared: Option<&[bool]>) -> Outcome {
    let n = f.persons.len();
    let mut well = vec![0.0f32; n];
    let (mut samples, mut nights) = (0u32, 0u32);
    let (mut offences, mut unpaid, mut protest) = (0.0f32, 0.0f32, 0.0f32);
    let days = (until.saturating_sub(f.slot) / SLOTS_PER_DAY).max(1);
    let warmup = days / 3;
    while f.slot < until {
        let morning = f.slot_of_day() == 0;
        let night = f.slot_of_day() == SLOTS_PER_DAY - 1;
        // (What was owed and not paid is read before the night's books are closed.)
        if night { unpaid += f.polity.jurisdictions.iter().map(|j| j.shortfall_today).sum::<f32>(); }
        engine::step(&mut f);
        // Inside a fork there is no politics, but office is still paid and people still gather in protest.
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
                if compared.is_some_and(|m| !m.get(i).copied().unwrap_or(false)) { continue; }
                if f.persons[i].present { well[i] += life::wellbeing_now(&f, PersonId(i as u32)).total; }
                else { well[i] += -1.0; } // dead or gone: as bad as it gets
            }
        }
    }
    for (i, x) in well.iter_mut().enumerate() { if compared.is_some_and(|m| !m.get(i).copied().unwrap_or(false)) { *x = f32::NAN; } else { *x /= samples.max(1) as f32; } }
    let k = nights.max(1) as f32;
    Outcome {
        well, price: f.stats.price.clone(), treasury: f.polity.jurisdictions.iter().map(|j| j.treasury).sum(), unemployment: f.stats.unemployment, population: f.stats.population,
        wage: f.stats.median_wage, rough: f.stats.housing.rough, offences: offences / k, unpaid: unpaid / k, protest: protest / k,
    }
}

fn pct(a: f32, b: f32) -> f32 { if a.abs() < 1e-6 { 0.0 } else { (b - a) / a * 100.0 } }

/// Which people are compared when only a share of households is: the same households whoever asks, by a
/// hash of the household and the world's seed.
fn compared_mask(w: &World, share: f32) -> Vec<bool> {
    let share = share.clamp(0.02, 1.0);
    w.persons.iter().map(|p| {
        let mut h = (p.household.0 as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ w.seed;
        h ^= h >> 29;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 32;
        ((h & 0xFFFF) as f32 / 65536.0) < share
    }).collect()
}

/// The forecast proper, from the world `w` as it stands. Also returns the baselines it had to run, for the caller
/// to keep if it can (`kept` are those already to hand).
fn by_fork(w: &World, change: &Change, horizon: u32, samples: u32, compared: Option<&[bool]>, kept: &[BaseRun]) -> (Forecast, Vec<BaseRun>) {
    let n = w.persons.len();
    let mut delta = vec![0.0f32; n];
    let mut notes = Vec::new();
    let samples = samples.max(1);
    let until = w.slot + horizon * SLOTS_PER_DAY;
    let mut ran = Vec::new();
    for s in 0..samples {
        let luck = luck_of(w, s);
        // A baseline kept from a comparison of everyone serves a comparison of some; not the other way about.
        let found = kept.iter().find(|b| b.as_of == w.slot && b.horizon == horizon && b.sample == s && (compared.is_some() || !b.outcome.well.iter().any(|x| x.is_nan())));
        let fresh;
        let a = match found { Some(b) => &b.outcome, None => {
            fresh = run(fork_of(w, luck), until, compared);
            // Only a comparison of everyone is worth keeping (and only it is free of gaps, which a save could not hold).
            if compared.is_none() { ran.push(BaseRun { as_of: w.slot, horizon, sample: s, outcome: fresh.clone() }); }
            &fresh
        } };
        let mut alt = fork_of(w, luck);
        apply(&mut alt, change);
        let b = run(alt, until, compared);
        for i in 0..n.min(a.well.len()).min(b.well.len()) { let d = b.well[i] - a.well[i]; delta[i] += if d.is_nan() { f32::NAN } else { d / samples as f32 }; }
        if s == 0 {
            // What changed most, said plainly. Bounded by the number of goods.
            let mut moved: Vec<(f32, usize)> = (0..a.price.len().min(b.price.len())).map(|g| (pct(a.price[g], b.price[g]), g)).filter(|(c, _)| c.abs() >= 4.0).collect();
            moved.sort_by(|x, y| y.0.abs().partial_cmp(&x.0.abs()).unwrap_or(std::cmp::Ordering::Equal));
            for (c, g) in moved.into_iter().take(4) { notes.push(format!("the price of {} {}{:.0}%", w.codex.goods.get(g).map(|d| d.name.as_str()).unwrap_or("?"), if c > 0.0 { "+" } else { "" }, c)); }
            let dw = pct(a.wage, b.wage);
            if dw.abs() >= 3.0 { notes.push(format!("median wage {}{:.0}%", if dw > 0.0 { "+" } else { "" }, dw)); }
            let du = (b.unemployment - a.unemployment) * 100.0;
            if du.abs() >= 2.0 { notes.push(format!("adults without work {}{:.0} points", if du > 0.0 { "+" } else { "" }, du)); }
            let dt = (b.treasury - a.treasury) / horizon.max(1) as f32;
            if dt.abs() >= 0.5 * w.day_wage() { notes.push(format!("treasury {}{:.1} coins a day", if dt > 0.0 { "+" } else { "" }, dt)); }
            let dun = b.unpaid - a.unpaid;
            if dun.abs() >= 0.5 * w.day_wage() { notes.push(format!("the treasury {} {:.1} coins a day of what it owes", if dun > 0.0 { "fails to pay a further" } else { "pays a further" }, dun.abs())); }
            let dp = b.population as i32 - a.population as i32;
            if dp != 0 { notes.push(format!("population {}{}", if dp > 0 { "+" } else { "" }, dp)); }
            let dr = b.rough as i32 - a.rough as i32;
            if dr != 0 { notes.push(format!("households sleeping rough {}{}", if dr > 0 { "+" } else { "" }, dr)); }
            let dof = b.offences - a.offences;
            if dof.abs() >= 1.0 { notes.push(format!("offences {}{:.0} a day", if dof > 0.0 { "+" } else { "" }, dof)); }
            let dpr = (b.protest - a.protest) * 100.0;
            if dpr.abs() >= 3.0 { notes.push(format!("adults out in protest {}{:.0} points", if dpr > 0.0 { "+" } else { "" }, dpr)); }
        }
    }
    (Forecast { delta, summary: ForecastSummary { horizon_days: horizon, notes, ..Default::default() } }, ran)
}

/// Fill in the summary from the per-person changes.
fn finish(w: &World, delta: Vec<f32>, horizon: u32, notes: Vec<String>) -> Forecast {
    let day = w.day();
    let adults: Vec<usize> = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE).map(|p| p.id.ix()).collect();
    let n = adults.len().max(1) as f32;
    let mean = adults.iter().map(|p| delta[*p]).sum::<f32>() / n;
    let better = adults.iter().filter(|p| delta[**p] > 0.01).count() as f32 / n;
    let worse = adults.iter().filter(|p| delta[**p] < -0.01).count() as f32 / n;
    Forecast { delta, summary: ForecastSummary { horizon_days: horizon, mean_delta: mean, share_better: better, share_worse: worse, notes } }
}

/// Forecast a change from `w` as it stands under its `Settings::forecast` mode. Pure: `w` is not changed.
fn forecast_from(w: &World, change: &Change, kept: &[BaseRun]) -> (Forecast, Vec<BaseRun>) {
    let n = w.persons.len();
    let direct = || { let mut d = vec![0.0f32; n]; first_order(w, change, &mut d); d };
    if w.is_fork() { return (finish(w, direct(), 0, Vec::new()), Vec::new()); }
    match w.settings.forecast {
        ForecastMode::Experience => (finish(w, direct(), 0, vec!["judged by direct effects only".into()]), Vec::new()),
        ForecastMode::Fork { horizon_days, samples } => {
            let (f, ran) = by_fork(w, change, horizon_days.clamp(1, 120), samples.clamp(1, 8), None, kept);
            (finish(w, f.delta, f.summary.horizon_days, f.summary.notes), ran)
        }
        ForecastMode::Blend { horizon_days, samples } => {
            // Each person follows the forecast as far as their schooling lets them and leans on the obvious for the rest.
            let (mut f, ran) = by_fork(w, change, horizon_days.clamp(1, 120), samples.clamp(1, 8), None, kept);
            let d = direct();
            for p in w.persons.iter().filter(|p| p.present) {
                let follow = (0.35 + 0.65 * p.education).clamp(0.0, 1.0);
                f.delta[p.id.ix()] = follow * f.delta[p.id.ix()] + (1.0 - follow) * d[p.id.ix()];
            }
            (finish(w, f.delta, f.summary.horizon_days, f.summary.notes), ran)
        }
        ForecastMode::Sampled { horizon_days, samples, share } => {
            // Everyone is simulated; only some households are compared. The rest take the plain first-order
            // reading plus what the compared were found to gain or lose beyond theirs, on average.
            let mask = compared_mask(w, share);
            let (mut f, ran) = by_fork(w, change, horizon_days.clamp(1, 120), samples.clamp(1, 8), Some(&mask), kept);
            let d = direct();
            let (mut beyond, mut k) = (0.0f32, 0u32);
            for p in w.persons.iter().filter(|p| p.present && mask[p.id.ix()]) { let x = f.delta[p.id.ix()]; if !x.is_nan() { beyond += x - d[p.id.ix()]; k += 1; } }
            let beyond = beyond / k.max(1) as f32;
            for i in 0..n { if !mask[i] || f.delta[i].is_nan() { f.delta[i] = if w.persons[i].present { d[i] + beyond } else { 0.0 }; } }
            let mut notes = f.summary.notes;
            notes.push(format!("{k} people compared"));
            (finish(w, f.delta, f.summary.horizon_days, notes), ran)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statute::Action;
    use crate::testkit::*;

    fn quick(w: &mut World) { w.settings.forecast = ForecastMode::Fork { horizon_days: 2, samples: 1 }; }
    fn change() -> Change { Change::Enact(ban(Action::Protest, "is_night", 2.0)) }

    #[test]
    fn a_job_is_requested_now_and_read_when_due() {
        let (mut w, _) = tiny_world();
        quick(&mut w);
        let when = w.slot + 8;
        let id = request(&mut w, change(), when);
        assert_eq!(request(&mut w, change(), when + 5), id); // the same thing asked again is the same job
        assert_eq!(w.forecast.jobs.len(), 1);
        // No host: it was computed at once, but may not be read before it is due.
        assert!(w.forecast.jobs[0].result.is_some());
        assert!(!ready(&w, id) && result(&w, id).is_none() && take(&mut w, id).is_none());
        for _ in 0..8 { engine::step(&mut w); }
        assert_eq!(due(&w), vec![id]);
        assert!(ready(&w, id));
        let f = take(&mut w, id).unwrap();
        assert_eq!(f.delta.len(), w.persons.len());
        assert_eq!(f.summary.horizon_days, 2);
        assert!(w.forecast.jobs.is_empty() && w.forecast.snaps.is_empty());
    }

    #[test]
    fn a_host_may_do_the_work_and_the_answer_is_the_same() {
        // Three towns, the same in everything but who computes: inline at once; a host on a copy; a host that never delivers.
        let towns: Vec<World> = (0..3).map(|_| { let (mut w, _) = tiny_world(); quick(&mut w); w }).collect();
        let mut answers = Vec::new();
        for (k, mut w) in towns.into_iter().enumerate() {
            if k > 0 { set_hosted(&mut w, true); }
            for _ in 0..3 { engine::step(&mut w); }
            let due = w.slot + 6;
            let id = request(&mut w, change(), due);
            if k > 0 {
                assert!(w.forecast.jobs[0].result.is_none(), "a hosted job waits for its host");
                assert_eq!(pending(&w), vec![(id, w.slot)]);
                assert_eq!(w.forecast.snaps.len(), 1);
            }
            if k == 1 {
                let copy = w.clone(); // as a host's worker would have it
                engine::step(&mut w);
                engine::step(&mut w);
                let f = compute(&copy, id).unwrap();
                assert!(deliver(&mut w, id, f.clone()) && !deliver(&mut w, id, f));
                assert!(w.forecast.snaps.is_empty(), "the snapshot is dropped once nothing waits on it");
            }
            while w.slot < due { engine::step(&mut w); }
            engine::step(&mut w); // the undelivered job is computed as this step begins, from its snapshot
            answers.push(take(&mut w, id).expect("ready when due"));
        }
        assert_eq!(answers[0], answers[1]);
        assert_eq!(answers[0], answers[2]);
    }

    #[test]
    fn a_change_that_does_nothing_is_forecast_as_nothing() {
        let (mut w, _) = tiny_world();
        quick(&mut w);
        let f = now(&w, &Change::Many(Vec::new()));
        assert!(f.delta.iter().all(|d| d.abs() < 1e-6), "the two futures share their luck");
        assert!(f.summary.notes.is_empty());
        // The world itself was not touched.
        let before = serde_json::to_string(&w).unwrap();
        let _ = now(&w, &change());
        assert_eq!(before, serde_json::to_string(&w).unwrap());
    }

    #[test]
    fn modes_and_budgets() {
        let (mut w, _) = tiny_world();
        w.settings.forecast = ForecastMode::Experience;
        let f = now(&w, &change());
        assert_eq!(f.summary.horizon_days, 0);
        w.settings.forecast = ForecastMode::Sampled { horizon_days: 1, samples: 1, share: 0.5 };
        let f = now(&w, &change());
        assert!(f.delta.iter().all(|d| !d.is_nan()));
        assert!(f.summary.notes.iter().any(|n| n.contains("compared")));
        w.settings.forecast = ForecastMode::Blend { horizon_days: 1, samples: 1 };
        assert_eq!(now(&w, &change()).delta.len(), w.persons.len());
        // Townspeople share a day's budget; the same question twice is asked once.
        w.settings.forecast = ForecastMode::Fork { horizon_days: 1, samples: 1 };
        let due = w.slot + 4;
        let mut got = 0;
        for i in 0..DAILY_JOB_BUDGET + 3 { if try_request(&mut w, Change::Repeal(StatuteId(1000 + i)), due).is_some() { got += 1; } }
        assert_eq!(got, DAILY_JOB_BUDGET);
        assert!(try_request(&mut w, Change::Repeal(StatuteId(1000)), due).is_some());
        // Inside a fork nothing forks: the answer is the first-order one, at once.
        let mut fork = fork_of(&w, 1);
        let at = fork.slot;
        let id = request(&mut fork, change(), at);
        assert!(ready(&fork, id));
        store(&mut w, StatuteId(5), Forecast::default());
        assert!(stored(&w, StatuteId(5)).is_some() && stored(&w, StatuteId(6)).is_none());
    }
}

/// Diagnostics: two futures alike but for `qty` of good `g` given to house `hh` at the start. Day by day: how many
/// streams of luck drew differently in the two, charged to the house given (its members' and its own), to other
/// houses and their members, and to anything else (by purpose); and how many other houses' holdings, and other
/// people's wants, had come to differ. With every draw keyed to its event, the other houses' streams stay alike
/// until something they meet (a market, a neighbour, a gift) truly differs.
pub fn pair_trace(w: &World, hh: HouseholdId, g: GoodId, qty: f32, days: u32, names: &[&str]) -> Vec<String> {
    use crate::rng::{kind_bits, key, take_trace, trace, Who};
    let luck = w.seed ^ (w.slot as u64).wrapping_mul(0x51_7CC1_B727_220A);
    let (mut a, mut b) = (fork_of(w, luck), fork_of(w, luck));
    let st = &mut b.households[hh.ix()].stock;
    if st.len() <= g.ix() { st.resize(g.ix() + 1, 0.0); }
    st[g.ix()] += qty;
    let (pk, hk) = (kind_bits("PersonId"), kind_bits("HouseholdId"));
    let name = |k: u64| names.iter().find(|n| key(n) == k).map_or(format!("{k:x}"), |n| n.to_string());
    let name = |k: u64, owner: u64| { let n = name(k); if n.contains('/') || n.ends_with(".rs") { format!("{n}:{owner}") } else { n } };
    let mut out = Vec::new();
    let mut first: Vec<(u32, String)> = Vec::new();
    for d in 0..days {
        let (mut own, mut other, mut misc) = (0u32, 0u32, 0u32);
        let mut houses_drawn: std::collections::BTreeSet<u32> = Default::default();
        for _ in 0..SLOTS_PER_DAY {
            trace(true);
            engine::step(&mut a);
            let ta = take_trace();
            engine::step(&mut b);
            let tb = take_trace();
            trace(false);
            let mut keys: Vec<&(u64, u64)> = ta.keys().chain(tb.keys().filter(|k| !ta.contains_key(k))).collect();
            keys.sort();
            for k in keys {
                if ta.get(k) == tb.get(k) { continue; }
                let (purpose, owner) = *k;
                let house = if owner & !0xFFFF_FFFF == pk { a.persons.get((owner & 0xFFFF_FFFF) as usize).map(|p| p.household) } else if owner & !0xFFFF_FFFF == hk { Some(HouseholdId((owner & 0xFFFF_FFFF) as u32)) } else { None };
                match house {
                    Some(h) if h == hh => own += 1,
                    Some(h) => {
                        other += 1;
                        if houses_drawn.insert(h.0) && first.len() < 12 && !first.iter().any(|f| f.0 == h.0) { first.push((h.0, format!("day {d} slot {}: house {} first drew apart in {}", a.slot_of_day(), h.0, name(purpose, owner)))); }
                    }
                    None => {
                        misc += 1;
                        if first.len() < 12 { first.push((u32::MAX, format!("day {d} slot {}: a draw of {} owned by {owner:x} drew apart", a.slot_of_day(), name(purpose, owner)))); }
                    }
                }
            }
        }
        let n = a.households.len().min(b.households.len());
        let held = (0..n).filter(|i| *i != hh.ix() && ((a.households[*i].money - b.households[*i].money).abs() > 1e-3 || a.households[*i].stock.iter().zip(b.households[*i].stock.iter()).any(|(x, y)| (x - y).abs() > 1e-4))).count();
        let mine: Vec<PersonId> = a.households[hh.ix()].members.clone();
        let np = a.persons.len().min(b.persons.len());
        let wants = (0..np).filter(|i| !mine.contains(&PersonId(*i as u32)) && a.persons[*i].present && (a.persons[*i].wants.iter().zip(b.persons[*i].wants.iter()).any(|(x, y)| (x - y).abs() > 1e-3) || a.persons[*i].activity != b.persons[*i].activity)).count();
        let others = n.saturating_sub(1);
        out.push(format!("day {d}: streams apart: own house {own}, other houses {other} (of {} houses drawn apart), other {misc}; other houses with different holdings {held}/{others}, other people with different wants or doings {wants}/{}", houses_drawn.len(), np.saturating_sub(mine.len())));
        let _ = Who::who(&hh);
    }
    out.extend(first.into_iter().map(|f| f.1));
    out
}
