//! The clock: what happens in what order.
//!
//! One slot is fifteen minutes. `step` advances the world by one:
//!
//! ```text
//! as the step begins:
//!     forecast::begin_slot       a forecast due now and still unanswered is computed
//!     the random stream is begun afresh from the world's luck and the slot's number
//! first slot of a day (or the first step of a new world, whatever the hour):
//!     stats::refresh             medians, ranks, head-counts for the day's decisions
//!     enforce::turn_over         the day's tally of offences and punishments begins
//!     demography::start_of_day   deaths, births, marriages, comings and goings
//!     law::start_of_day          books, statuses, transfers, mint, assessments; weekly: audits, levies
//!     enforce::start_of_day      squads' pay extras, searches
//!     public::start_of_day       agencies funded and set about their mandates; hazards; what reaches each place
//!     research::start_of_day     what is studied; held recipes released
//!     economy::start_of_day      firms' plans, gigs posted, traders, loans due; weekly: entry and exit
//!     housing::start_of_day      the roofless look for a roof, evictions, building sites, land values
//!     life::start_of_day         per-person daily resets
//! second slot of a day (`GOV_MORNING_SLOT`; kept apart from the first so that neither is one long step):
//!     gov::start_of_day          (not in forks) terms, selections, salaries, sessions, bills, drafting, challenges
//! every slot:
//!     housing::on_slot           at the rising hour: last night's rooms by the night are given up
//!     those whose activity ends this slot, in id order (the time wheel): life::catch_up, life::next
//!     law::on_slot               scheduled event rules
//!     economy::on_slot
//!     enforce::on_slot           cases pending
//!     gov::on_slot               (not in forks) polls closing, assents due
//! last slot of a day:
//!     research::end_of_day       scholars' hours become progress (before the economy clears the day's labour)
//!     economy::end_of_day        wages, profit, ledgers closed, prices and wages learned, stocks perish
//!     housing::end_of_day        rents, upkeep, decay
//!     public::end_of_day         hazards run their course
//!     law::end_of_day            flout rates, approval
//!     stats::count_day           the day's offences, for `life` to weigh
//!     life::end_of_day           wellbeing, trust, opinions; `Felt` folded and cleared
//!     gov::end_of_day            (not in forks) unrest, risings
//!     stats::end_of_day          incomes folded, the day recorded
//! as the step ends (the slot already advanced):
//!     forecast::end_slot         forecasts requested during the step are settled
//! ```
//!
//! Nothing here, and nothing called per slot, walks all the people: only those the wheel gives up are touched
//! (design principle 9). The morning and the night routines may walk everyone once.
use crate::rng::Rng;
use crate::types::*;
use crate::{demography, economy, enforce, forecast, gov, housing, law, life, public, research, stats};

thread_local! {
    /// A profiler's probe (`set_probe`): called with the name of each part of a step as it ends. None in a game.
    static PROBE: std::cell::Cell<Option<fn(&'static str)>> = const { std::cell::Cell::new(None) };
}

/// Have `f` called with the name of each part of a step as that part ends (`None` to stop): for a headless
/// profiler that keeps the time between calls. Has no effect on the world.
pub fn set_probe(f: Option<fn(&'static str)>) { PROBE.with(|p| p.set(f)); }

#[inline]
pub fn probe(part: &'static str) { PROBE.with(|p| if let Some(f) = p.get() { f(part) }); }

/// The slot of the day in which the town's government does its morning's work (`gov::start_of_day`: elections
/// called, bills moved, drafts weighed and begun): the one after the day's own beginning, so that the two are not
/// one long step. (Nobody is about at a quarter past midnight; polls open and sittings meet hours later.)
pub const GOV_MORNING_SLOT: u32 = 1;

/// Begin the random stream afresh for one phase of the step (see `Rng::keyed`).
#[inline]
fn phase(w: &mut World, key: u64) { w.rng = Rng::keyed(w.luck, w.slot, key).tagged(crate::rng::key("phase"), key); }

/// Keys of the phases of a step, apart from those of the people woken (a person's key is their id, below these).
const PHASE: u64 = 1 << 40;

fn start_of_day(w: &mut World) {
    w.refresh_place_roads();
    stats::refresh(w);
    probe("stats::refresh");
    enforce::turn_over(w);
    phase(w, PHASE + 10);
    demography::start_of_day(w);
    probe("demography::start_of_day");
    phase(w, PHASE + 11);
    law::start_of_day(w);
    probe("law::start_of_day");
    phase(w, PHASE + 12);
    enforce::start_of_day(w);
    probe("enforce::start_of_day");
    phase(w, PHASE + 13);
    public::start_of_day(w);
    probe("public::start_of_day");
    phase(w, PHASE + 14);
    research::start_of_day(w);
    probe("research::start_of_day");
    phase(w, PHASE + 15);
    economy::start_of_day(w);
    probe("economy::start_of_day");
    phase(w, PHASE + 16);
    housing::start_of_day(w);
    probe("housing::start_of_day");
    phase(w, PHASE + 19);
    crate::agree::start_of_day(w);
    probe("agree::start_of_day");
    phase(w, PHASE + 17);
    life::start_of_day(w);
    probe("life::start_of_day");
}

fn end_of_day(w: &mut World) {
    let fork = w.is_fork();
    phase(w, PHASE + 30);
    research::end_of_day(w);
    probe("research::end_of_day");
    phase(w, PHASE + 31);
    economy::end_of_day(w);
    probe("economy::end_of_day");
    phase(w, PHASE + 32);
    housing::end_of_day(w);
    probe("housing::end_of_day");
    phase(w, PHASE + 33);
    public::end_of_day(w);
    probe("public::end_of_day");
    phase(w, PHASE + 34);
    law::end_of_day(w);
    probe("law::end_of_day");
    stats::count_day(w);
    probe("stats::count_day");
    phase(w, PHASE + 35);
    life::end_of_day(w);
    probe("life::end_of_day");
    crate::agree::nightly(w);
    phase(w, PHASE + 36);
    if !fork { gov::end_of_day(w); }
    probe("gov::end_of_day");
    stats::end_of_day(w);
    probe("stats::end_of_day");
}

/// Wake everyone whose activity ends this slot and have each choose what next. Bounded by the number woken.
fn wake(w: &mut World) {
    let slot = w.slot;
    let due = w.wheel.take_due(slot);
    for p in due {
        // A stale entry: they were re-filed for another slot since this one was written. Or they are gone.
        let Some(per) = w.persons.get(p.ix()) else { continue };
        if !per.present || per.until > slot { continue; }
        w.rng = Rng::keyed(w.luck, slot, p.0 as u64).tagged(crate::rng::key("wake"), crate::rng::Who::who(&p));
        life::catch_up(w, p);
        probe("life: catch_up");
        life::next(w, p);
        // Whatever happened, nobody is left with nothing to do and no appointment to do it at.
        let per = &w.persons[p.ix()];
        if per.present && per.until <= slot { w.wake_at(p, slot + 1 + (p.0 & 1)); }
    }
}

/// Advance the world by one slot (15 minutes).
pub fn step(w: &mut World) {
    probe("(between steps)");
    forecast::begin_slot(w);
    probe("forecast::begin_slot");
    crate::npu::on_step(w);
    probe("npu::on_step");
    w.rng = Rng::for_slot(w.luck, w.slot).tagged(crate::rng::key("slot"), 0);
    let day = w.day();
    if w.day_begun != day {
        w.day_begun = day;
        start_of_day(w);
    }
    if w.slot_of_day() == GOV_MORNING_SLOT && !w.is_fork() {
        phase(w, PHASE + 2);
        gov::start_of_day(w);
        probe("gov::start_of_day");
    }
    phase(w, PHASE + 50);
    housing::on_slot(w);
    probe("housing::on_slot");
    economy::labour::board_gigs(w);
    wake(w);
    probe("wake");
    phase(w, PHASE + 51);
    law::on_slot(w);
    probe("law::on_slot");
    phase(w, PHASE + 52);
    economy::on_slot(w);
    probe("economy::on_slot");
    phase(w, PHASE + 53);
    enforce::on_slot(w);
    probe("enforce::on_slot");
    phase(w, PHASE + 54);
    if !w.is_fork() { gov::on_slot(w); }
    probe("gov::on_slot");
    if w.slot_of_day() == SLOTS_PER_DAY - 1 { end_of_day(w); }
    w.slot += 1;
    forecast::end_slot(w);
    probe("forecast::end_slot");
}

/// Advance by whole days, as fast as possible.
pub fn run_days(w: &mut World, days: u32) {
    for _ in 0..days * SLOTS_PER_DAY { step(w); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn the_tiny_town_lives_a_week_without_mishap() {
        let (mut w, _) = tiny_world();
        let coin = w.coin();
        run_days(&mut w, 7);
        assert_eq!(w.day(), 7);
        assert_eq!(w.history.len(), 7, "a day is recorded each night");
        assert!((w.coin() - coin - w.flows.net()).abs() < 1e-2, "coin only moves, except through the doors meant for it");
        let problems = check(&w);
        assert!(problems.is_empty(), "{problems:?}");
        // Everyone present is still on the wheel for some slot to come.
        for p in w.persons.iter().filter(|p| p.present) { assert!(p.until >= w.slot && w.wheel.is_filed(p.id, p.until), "{} has no appointment", p.full_name()); }
    }

    #[test]
    fn the_same_seed_gives_the_same_town() {
        let run = || { let (mut w, _) = tiny_world(); run_days(&mut w, 3); serde_json::to_string(&w).unwrap() };
        assert_eq!(run(), run());
    }

    #[test]
    fn only_those_whose_time_has_come_are_woken() {
        let (mut w, t) = tiny_world();
        step(&mut w);
        // Someone held for a long while is not touched again until then, however many slots pass.
        let until = w.slot + 3 * SLOTS_PER_DAY;
        life::hold(&mut w, t.idle, Activity::Attend, until, "Waiting");
        let at = w.person(t.idle).wants_at;
        for _ in 0..2 * SLOTS_PER_DAY { step(&mut w); }
        assert_eq!(w.person(t.idle).wants_at, at, "nobody brought them up to date in between");
        assert_eq!(w.person(t.idle).activity, Activity::Attend);
        for _ in 0..SLOTS_PER_DAY + 1 { step(&mut w); }
        assert!(w.person(t.idle).wants_at >= until && w.person(t.idle).activity != Activity::Attend);
    }

    #[test]
    fn people_with_engagements_turn_up_for_them() {
        let (mut w, t) = tiny_world();
        // Run to the middle of their first stint (its hours as they stand: a firm may move a counter hand's hours
        // later in the day to keep its counter open for custom after the working day).
        let mut worked = false;
        for _ in 0..SLOTS_PER_DAY {
            step(&mut w);
            let job = w.person(t.tenant).jobs[0];
            let (from, slots) = job.terms.hours();
            if w.slot_of_day() == from as u32 + slots as u32 / 2 && job.terms.works_on(w.day()) {
                worked = matches!(w.person(t.tenant).activity, Activity::Work(_));
                let site = w.firm(job.firm).sites[0];
                assert_eq!(w.person(t.tenant).loc, w.building(site).place);
                assert!(economy::staff_present(&w, job.firm, site) >= 1);
                break;
            }
        }
        assert!(worked, "the tenant was at work in working hours");
        // By the day's end the hours are on the books (and then cleared at the close).
        while w.slot_of_day() != SLOTS_PER_DAY - 2 { step(&mut w); }
        assert!(w.person(t.tenant).work.slots_today.iter().map(|(_, s)| *s as u32).sum::<u32>() > 0);
    }
}
